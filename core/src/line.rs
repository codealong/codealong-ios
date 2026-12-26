//! The sound of a call (calls.rs): a WebRTC line between this phone and the voice's provider, which
//! the phone's Mac only hands the offer and the answer of. It carries 20 ms packets of Opus both ways,
//! which Swift makes from the microphone and plays (`CallSound`); nothing of it goes through a Mac.
//!
//! WebRTC is str0m's, which does no waiting or sending of its own: what moves it on here is each
//! packet said, each one that comes, and a tick between them. The provider's end is at an address
//! anyone reaches (`ice-lite`), so this phone offers only its own addresses, with no server to learn
//! others from. When its way there is lost it tries again from the addresses it has then
//! (`look_around`), so a call goes on from one network to the next.

use std::net::{SocketAddr, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, MutexGuard, Weak};
use std::time::{Duration, Instant};

use str0m::change::{SdpAnswer, SdpPendingOffer};
use str0m::media::{Direction, Frequency, MediaKind, MediaTime, Mid};
use str0m::net::{Protocol, Receive};
use str0m::{Candidate, Event, IceConnectionState, Input, Output, Rtc};

use crate::CoreError;

/// 20 ms at 48 kHz, which is what a packet holds.
const FRAMES: u64 = 960;
/// How often it's moved on while nothing is said or comes.
const TICK: Duration = Duration::from_millis(20);
/// How often it tries again from the addresses the phone has, while the line is lost.
const LOOK: Duration = Duration::from_secs(3);
/// How its way there is checked: each second, and lost after some six with no answer. str0m's own
/// waits, three seconds and nine tries, take most of a minute to notice.
const CHECKED: Duration = Duration::from_secs(1);
const TRIES: usize = 6;
/// How far the clock may get ahead of the packets before what's said next is said to come later: the
/// microphone was away.
const BEHIND: u64 = FRAMES * 5;

/// How a call's line stands.
#[derive(uniffi::Enum, Clone, Copy, Debug, PartialEq, Eq)]
pub enum LineState {
    Connecting,
    Up,
    /// Nothing gets through for now: it's up again by itself if the network comes back.
    Lost,
    /// The provider has closed it, and it won't be up again.
    Over,
}

/// What Swift implements to hear a call's line. Called on one thread of the core's own, in the order
/// things came.
#[uniffi::export(callback_interface)]
pub trait Hearer: Send + Sync {
    /// The next 20 ms of the voice, as Opus, and how many before it never came.
    fn voice(&self, packet: Vec<u8>, missed: u32);
    fn stands(&self, state: LineState);
}

/// The sound of one call, from its offer to `hang_up`.
#[derive(uniffi::Object)]
pub struct VoiceLine(Arc<Inner>);

/// The addresses it can send from, as they are when it's asked.
type Addresses = fn() -> Vec<SocketAddr>;

struct Inner {
    addresses: Addresses,
    line: Mutex<Line>,
    over: AtomicBool,
}

/// An address it sends from, with a socket there.
struct Way {
    at: SocketAddr,
    sock: Arc<UdpSocket>,
    candidate: Candidate,
    /// It has been given up on, which its listener goes by.
    gone: Arc<AtomicBool>,
}

struct Line {
    rtc: Rtc,
    offer: String,
    pending: Option<SdpPendingOffer>,
    mid: Mid,
    /// Where it can send from: this phone's addresses.
    ways: Vec<Way>,
    state: LineState,
    since: Instant,
    /// Where the next packet said starts, in frames.
    next: u64,
    /// The last packet that came, as the provider numbers them.
    last: Option<u64>,
    looked: Instant,
    /// What comes of it, in order: written with the line held, and told by a thread of its own, since
    /// packets are said, come and are waited for on several.
    tell: Option<Sender<Told>>,
}

/// What came of moving the line on.
enum Told {
    Voice(Vec<u8>, u32),
    Stands(LineState),
}

fn failed(what: &str, e: impl std::fmt::Display) -> CoreError {
    CoreError::Failed(format!("{what} {e}"))
}

/// This phone's own addresses, by which it would reach the internet now: nothing is sent to find them.
fn addresses() -> Vec<SocketAddr> {
    let by = |from: &str, to: &str| {
        let sock = UdpSocket::bind(from).ok()?;
        sock.connect(to).ok()?;
        sock.local_addr().ok()
    };
    [by("0.0.0.0:0", "1.1.1.1:443"), by("[::]:0", "[2606:4700:4700::1111]:443")].into_iter().flatten().filter(|a| !a.ip().is_unspecified()).map(|a| SocketAddr::new(a.ip(), 0)).collect()
}

#[uniffi::export]
impl VoiceLine {
    /// A line with an offer of it to make (`offer`), telling `on` what comes of it.
    #[uniffi::constructor]
    pub fn new(on: Box<dyn Hearer>) -> Result<Arc<Self>, CoreError> {
        Self::through(addresses, on)
    }

    /// The offer the voice's provider is handed, through this phone's Mac.
    pub fn offer(&self) -> String {
        self.0.lock().offer.clone()
    }

    /// Takes the provider's `answer` to the offer, and connects.
    pub fn answered(&self, answer: String) -> Result<(), CoreError> {
        let mut line = self.0.lock();
        let Some(pending) = line.pending.take() else { return Ok(()) };
        let answer = SdpAnswer::from_sdp_string(&answer).map_err(|e| failed("The voice's answer doesn't read:", e))?;
        line.rtc.sdp_api().accept_answer(pending, answer).map_err(|e| failed("The voice's answer can't be taken:", e))?;
        line.go_on();
        Ok(())
    }

    /// Says the next 20 ms, as Opus. Before the line is up there's nobody to say it to.
    pub fn say(&self, packet: Vec<u8>) {
        let mut line = self.0.lock();
        if line.state == LineState::Up {
            line.say(packet);
        }
        line.go_on();
    }

    /// Ends it, at once: nothing more is said, heard or told.
    pub fn hang_up(&self) {
        self.0.over.store(true, Ordering::SeqCst);
        let mut line = self.0.lock();
        line.tell = None;
        // The provider is told, as far as it can be.
        let _ = line.rtc.close();
        line.go_on();
        line.ways.drain(..).for_each(|way| way.gone.store(true, Ordering::SeqCst));
    }
}

impl Drop for VoiceLine {
    fn drop(&mut self) {
        self.0.over.store(true, Ordering::SeqCst);
    }
}

impl VoiceLine {
    fn through(addresses: Addresses, on: Box<dyn Hearer>) -> Result<Arc<Self>, CoreError> {
        let now = Instant::now();
        let mut how = Rtc::builder();
        how.set_max_stun_rto(CHECKED);
        how.set_max_stun_retransmits(TRIES);
        let mut rtc = how.set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags())).clear_codecs().enable_opus(true, false).build(now);
        let ways: Vec<Way> = addresses().into_iter().filter_map(|a| open(&mut rtc, a)).collect();
        if ways.is_empty() {
            return Err(CoreError::Failed("This phone isn't on a network.".into()));
        }
        let mut changes = rtc.sdp_api();
        let mid = changes.add_media(MediaKind::Audio, Direction::SendRecv, None, None, None);
        // The provider's events have a channel, which its answer counts on.
        changes.add_channel("oai-events".into());
        let (offer, pending) = changes.apply().ok_or_else(|| CoreError::Failed("There's nothing to offer.".into()))?;
        let (tell, told) = channel();
        let line = Line { rtc, offer: offer.to_sdp_string(), pending: Some(pending), mid, ways, state: LineState::Connecting, since: now, next: 0, last: None, looked: now, tell: Some(tell) };
        let inner = Arc::new(Inner { addresses, line: Mutex::new(line), over: AtomicBool::new(false) });
        // One with none to move it on, or to say what comes of it, is no line.
        let going = tells(&inner, told, on).and_then(|()| ticks(&inner)).and_then(|()| inner.lock().ways.iter().try_for_each(|way| listens(&inner, way)));
        going.map_err(|e| {
            inner.over.store(true, Ordering::SeqCst);
            failed("This phone is too busy for a call:", e)
        })?;
        Ok(Arc::new(VoiceLine(inner)))
    }
}

/// Offers `address` to send from, with a socket at a port of its own there.
fn open(rtc: &mut Rtc, address: SocketAddr) -> Option<Way> {
    let sock = UdpSocket::bind(address).ok()?;
    let at = sock.local_addr().ok()?;
    // So that it notices the call is over with nothing coming.
    sock.set_read_timeout(Some(Duration::from_millis(500))).ok()?;
    let candidate = rtc.add_local_candidate(Candidate::host(at, "udp").ok()?)?.clone();
    Some(Way { at, sock: Arc::new(sock), candidate, gone: Arc::default() })
}

/// Sends and hears by `way` no more.
fn give_up(rtc: &mut Rtc, way: &Way) {
    way.gone.store(true, Ordering::SeqCst);
    rtc.direct_api().invalidate_candidate(&way.candidate);
}

/// Takes what comes by `way`, until it's given up on or the call is over.
fn listens(inner: &Arc<Inner>, way: &Way) -> std::io::Result<()> {
    let (inner, at, sock, gone) = (Arc::downgrade(inner), way.at, way.sock.clone(), way.gone.clone());
    let started = std::thread::Builder::new().name("call-hears".into()).spawn(move || {
        let mut buf = vec![0u8; 2000];
        while !gone.load(Ordering::SeqCst) {
            let Some(inner) = on(&inner) else { return };
            let (n, source) = match sock.recv_from(&mut buf) {
                Ok(got) => got,
                Err(e) if matches!(e.kind(), std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut | std::io::ErrorKind::Interrupted) => continue,
                // Its network is gone, and has nothing more.
                Err(_) => return,
            };
            let mut line = inner.lock();
            if let Ok(contents) = buf[..n].try_into() {
                let _ = line.rtc.handle_input(Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: at, contents }));
            }
            line.go_on();
        }
    });
    started.map(|_| ())
}

/// Moves the line on between what's said and what comes, until the call is over.
fn ticks(inner: &Arc<Inner>) -> std::io::Result<()> {
    let inner = Arc::downgrade(inner);
    let started = std::thread::Builder::new().name("call-ticks".into()).spawn(move || {
        while let Some(inner) = on(&inner) {
            std::thread::sleep(TICK);
            let mut line = inner.lock();
            inner.look_around(&mut line);
            line.go_on();
        }
    });
    started.map(|_| ())
}

/// Tells `hearer` what comes of the line, one thing at a time and in order, until the call is over.
fn tells(inner: &Arc<Inner>, told: Receiver<Told>, hearer: Box<dyn Hearer>) -> std::io::Result<()> {
    let inner = Arc::downgrade(inner);
    let started = std::thread::Builder::new().name("call-tells".into()).spawn(move || {
        while let Ok(told) = told.recv() {
            if on(&inner).is_none() {
                return;
            }
            match told {
                Told::Voice(packet, missed) => hearer.voice(packet, missed),
                Told::Stands(state) => hearer.stands(state),
            }
        }
    });
    started.map(|_| ())
}

/// The call, while it's on.
fn on(inner: &Weak<Inner>) -> Option<Arc<Inner>> {
    inner.upgrade().filter(|i| !i.over.load(Ordering::SeqCst))
}

impl Inner {
    fn lock(&self) -> MutexGuard<'_, Line> {
        self.line.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// While the line is lost, goes by the addresses this phone has now, each with a socket of its own:
    /// it can have changed networks, and a way that failed isn't tried again. The ways it had are given
    /// up, so that a call that's lost often is no worse off for it.
    fn look_around(self: &Arc<Self>, line: &mut Line) {
        if line.state != LineState::Lost || line.looked.elapsed() < LOOK {
            return;
        }
        line.looked = Instant::now();
        for way in std::mem::take(&mut line.ways) {
            give_up(&mut line.rtc, &way);
        }
        for address in (self.addresses)() {
            let Some(way) = open(&mut line.rtc, address) else { continue };
            // One with nobody to listen by it is no way: the next look tries again.
            match listens(self, &way) {
                Ok(()) => line.ways.push(way),
                Err(_) => give_up(&mut line.rtc, &way),
            }
        }
    }
}

impl Line {
    fn say(&mut self, packet: Vec<u8>) {
        let clock = self.since.elapsed().as_micros() as u64 * 48 / 1000;
        if clock > self.next + BEHIND {
            self.next = clock - clock % FRAMES;
        }
        let Some(writer) = self.rtc.writer(self.mid) else { return };
        let Some(pt) = writer.payload_params().next().map(|p| p.pt()) else { return };
        // One that can't go is one the listener misses, as on any call.
        let _ = writer.write(pt, Instant::now(), MediaTime::new(self.next, Frequency::FORTY_EIGHT_KHZ), packet);
        self.next += FRAMES;
    }

    /// Brings it to now: what it has to send is sent, and what came of it told.
    fn go_on(&mut self) {
        let _ = self.rtc.handle_input(Input::Timeout(Instant::now()));
        while let Ok(out) = self.rtc.poll_output() {
            match out {
                Output::Timeout(_) => break,
                Output::Transmit(t) => {
                    if let Some(way) = self.ways.iter().find(|way| way.at == t.source) {
                        let _ = way.sock.send_to(&t.contents, t.destination);
                    }
                }
                Output::Event(Event::MediaData(data)) => {
                    let (first, last) = (**data.seq_range.start(), **data.seq_range.end());
                    let missed = self.last.map_or(0, |was| first.saturating_sub(was + 1));
                    self.last = Some(last);
                    self.tell(Told::Voice(data.data.to_vec(), missed.min(u32::MAX.into()) as u32));
                }
                Output::Event(Event::Connected) => self.stands(LineState::Up),
                // It's `Connected` that says it's up the first time, once what's said is kept private.
                Output::Event(Event::IceConnectionStateChange(IceConnectionState::Connected | IceConnectionState::Completed)) if self.state == LineState::Lost => self.stands(LineState::Up),
                Output::Event(Event::IceConnectionStateChange(IceConnectionState::Disconnected)) => self.stands(LineState::Lost),
                // Closed at the other end.
                Output::Event(Event::Closed) => self.stands(LineState::Over),
                Output::Event(_) => {}
            }
        }
        // Broken, there's no going on with it either.
        if !self.rtc.is_alive() {
            self.stands(LineState::Over);
        }
    }

    fn stands(&mut self, state: LineState) {
        if self.state != state && self.state != LineState::Over {
            self.state = state;
            self.tell(Told::Stands(state));
        }
    }

    fn tell(&self, told: Told) {
        if let Some(tell) = &self.tell {
            let _ = tell.send(told);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use str0m::change::SdpOffer;

    const HERE: &str = "127.0.0.1:0";

    fn here() -> Vec<SocketAddr> {
        vec![HERE.parse().unwrap()]
    }

    /// What a line told, in order.
    #[derive(Debug, PartialEq)]
    enum Heard {
        Voice(Vec<u8>, u32),
        Stands(LineState),
    }

    struct Tells(Mutex<Sender<Heard>>);

    impl Hearer for Tells {
        fn voice(&self, packet: Vec<u8>, missed: u32) {
            let _ = self.0.lock().unwrap().send(Heard::Voice(packet, missed));
        }
        fn stands(&self, state: LineState) {
            let _ = self.0.lock().unwrap().send(Heard::Stands(state));
        }
    }

    /// The provider's end of a call, as its answer says it is (`ice-lite`, one address): it keeps what
    /// it's said, and says each packet back but the ones `drops` names.
    struct Provider {
        said: Receiver<Vec<u8>>,
        over: Arc<AtomicBool>,
        /// Hangs up, as a provider does.
        leaves: Arc<AtomicBool>,
    }

    impl Drop for Provider {
        fn drop(&mut self) {
            self.over.store(true, Ordering::SeqCst);
        }
    }

    fn provider(offer: &str, drops: &'static [u8]) -> (String, Provider) {
        let sock = UdpSocket::bind(HERE).unwrap();
        let me = sock.local_addr().unwrap();
        let mut rtc = Rtc::builder().set_crypto_provider(Arc::new(str0m::crypto::from_feature_flags())).set_ice_lite(true).clear_codecs().enable_opus(true, false).build(Instant::now());
        rtc.add_local_candidate(Candidate::host(me, "udp").unwrap());
        let answer = rtc.sdp_api().accept_offer(SdpOffer::from_sdp_string(offer).unwrap()).unwrap().to_sdp_string();
        let (tell, said) = channel();
        let (over, leaves) = (Arc::new(AtomicBool::new(false)), Arc::new(AtomicBool::new(false)));
        let (done, leaving) = (over.clone(), leaves.clone());
        std::thread::spawn(move || {
            let (mut buf, mut at, mut open) = (vec![0u8; 2000], 0u64, false);
            sock.set_read_timeout(Some(Duration::from_millis(5))).unwrap();
            while !done.load(Ordering::SeqCst) {
                if let Ok((n, source)) = sock.recv_from(&mut buf) {
                    if let Ok(contents) = buf[..n].try_into() {
                        let _ = rtc.handle_input(Input::Receive(Instant::now(), Receive { proto: Protocol::Udp, source, destination: me, contents }));
                    }
                }
                let _ = rtc.handle_input(Input::Timeout(Instant::now()));
                // One that leaves before its channel is open says nothing of it (str0m 0.26).
                if open && leaving.swap(false, Ordering::SeqCst) {
                    let _ = rtc.close();
                }
                loop {
                    match rtc.poll_output() {
                        Ok(Output::Transmit(t)) => drop(sock.send_to(&t.contents, t.destination)),
                        Ok(Output::Event(Event::MediaData(data))) => {
                            let packet = data.data.to_vec();
                            let _ = tell.send(packet.clone());
                            at += FRAMES;
                            if !drops.contains(&packet[0]) {
                                let writer = rtc.writer(data.mid).unwrap();
                                let pt = writer.payload_params().next().unwrap().pt();
                                writer.write(pt, Instant::now(), MediaTime::new(at, Frequency::FORTY_EIGHT_KHZ), packet).unwrap();
                            }
                        }
                        Ok(Output::Event(Event::ChannelOpen(..))) => open = true,
                        Ok(Output::Event(_)) => {}
                        Ok(Output::Timeout(_)) | Err(_) => break,
                    }
                }
            }
        });
        (answer, Provider { said, over, leaves })
    }

    fn call(drops: &'static [u8]) -> (Arc<VoiceLine>, Receiver<Heard>, Provider) {
        let (tell, heard) = channel();
        let line = VoiceLine::through(here, Box::new(Tells(Mutex::new(tell)))).unwrap();
        let (answer, provider) = provider(&line.offer(), drops);
        line.answered(answer).unwrap();
        assert_eq!(heard.recv_timeout(Duration::from_secs(20)), Ok(Heard::Stands(LineState::Up)));
        (line, heard, provider)
    }

    fn next(heard: &Receiver<Heard>) -> Heard {
        heard.recv_timeout(Duration::from_secs(20)).unwrap()
    }

    #[test]
    fn a_call_carries_what_each_side_says_and_ends_as_its_hung_up() {
        let (line, heard, provider) = call(&[]);
        for n in 1..=5u8 {
            line.say(vec![n, 7]);
            assert_eq!(provider.said.recv_timeout(Duration::from_secs(20)), Ok(vec![n, 7]));
            assert_eq!(next(&heard), Heard::Voice(vec![n, 7], 0));
        }
        line.hang_up();
        while heard.try_recv().is_ok() {}
        line.say(vec![9, 9]);
        assert!(provider.said.recv_timeout(Duration::from_millis(200)).is_err(), "nothing is said once it's over");
    }

    #[test]
    fn what_comes_is_told_in_the_order_it_came() {
        let (line, heard, _provider) = call(&[]);
        for n in 0..200u8 {
            line.say(vec![n, 1]);
        }
        let voice: Vec<u8> = (0..200).map(|_| match next(&heard) { Heard::Voice(packet, 0) => packet[0], other => panic!("{other:?}") }).collect();
        assert_eq!(voice, (0..200).collect::<Vec<u8>>());
    }

    #[test]
    fn a_line_the_provider_closes_is_over() {
        let (line, heard, provider) = call(&[]);
        provider.leaves.store(true, Ordering::SeqCst);
        assert_eq!(next(&heard), Heard::Stands(LineState::Over));
        // It says so once, and doesn't come back.
        line.say(vec![1, 1]);
        assert!(heard.recv_timeout(Duration::from_millis(200)).is_err());
    }

    #[test]
    fn its_offer_is_one_a_provider_takes() {
        let (tell, _heard) = channel();
        let line = VoiceLine::through(here, Box::new(Tells(Mutex::new(tell)))).unwrap();
        let offer = line.offer();
        for has in ["m=audio", "opus/48000/2", "webrtc-datachannel", "a=sendrecv", "127.0.0.1"] {
            assert!(offer.contains(has), "no {has} in {offer}");
        }
        assert!(line.answered("hello".into()).is_err());
        // With no network there's no line to offer.
        let (tell, _heard) = channel();
        assert!(VoiceLine::through(Vec::new, Box::new(Tells(Mutex::new(tell)))).is_err());
    }

    #[test]
    fn a_phone_that_changes_networks_goes_on_with_its_call() {
        let (line, heard, provider) = call(&[]);
        // What it had sends nowhere any more, which it notices, and tries again from what it has.
        let had = {
            let mut held = line.0.lock();
            let had = Arc::downgrade(&held.ways[0].sock);
            held.ways[0].at = "127.0.0.1:9".parse().unwrap();
            had
        };
        while next(&heard) != Heard::Stands(LineState::Lost) {}
        while next(&heard) != Heard::Stands(LineState::Up) {}
        while provider.said.try_recv().is_ok() {}
        line.say(vec![3, 3]);
        assert_eq!(provider.said.recv_timeout(Duration::from_secs(20)), Ok(vec![3, 3]));
        // The way that failed is given up: its socket closes, and its listener ends.
        let until = Instant::now() + Duration::from_secs(20);
        while had.upgrade().is_some() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(had.upgrade().is_none());
        assert_eq!(line.0.lock().ways.len(), 1);
    }
}
