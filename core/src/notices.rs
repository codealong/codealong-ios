//! This phone told by your Macs what asks you something there, by itself and with the app closed
//! (the main repo's phonepush.rs): each Mac sends through Apple's push service, and the app's
//! notification extension opens what it says (Shared/PushNotice.swift). Here is only where each Mac
//! is to send, which it's told as it connects.

use codealong_peer::api::params;
use codealong_peer::client::{Client, Device};

use crate::Core;

/// Where one Mac's notifications reach this phone.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct NoticesAt {
    /// This app's token with Apple's push service; empty when it takes no notifications (any more).
    pub token: Vec<u8>,
    /// The app's ID, and the team that signed it.
    pub app: String,
    pub team: String,
    /// The app is signed for development, so its token is for Apple's sandbox servers.
    pub sandbox: bool,
    /// 32 random bytes made for this Mac alone, which what it says is sealed with.
    pub seal: Vec<u8>,
}

/// What Swift implements to say where a Mac's notifications reach this phone, by the Mac's key:
/// asked as each connects, on some thread. None while there's nothing to say, notifications never
/// having been turned on.
#[uniffi::export(callback_interface)]
pub trait Notices: Send + Sync {
    fn at(&self, mac: String) -> Option<NoticesAt>;
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl From<NoticesAt> for params::NotifyMe {
    fn from(at: NoticesAt) -> Self {
        params::NotifyMe { token: hex(&at.token), app: at.app, team: at.team, sandbox: at.sandbox, seal: hex(&at.seal) }
    }
}

#[uniffi::export]
impl Core {
    /// Has the Macs tell this phone what asks you something there, before it connects.
    pub fn notices_at(&self, notices: Box<dyn Notices>) {
        self.client.notices_at(move |mac| notices.at(mac.to_string()).map(Into::into));
    }

    /// Tells the Macs connected now again, `Notices::at` having changed.
    pub fn notices_changed(&self) {
        self.client.notices_changed();
    }
}

/// Why `mac` tells this phone nothing, for its line where notifications are turned on: what it said,
/// or that it's from before it could. None when it does, and while it hasn't said.
pub(crate) fn why_none(client: &Client, mac: &Device) -> Option<String> {
    if !mac.online || !mac.linked_back {
        return None;
    }
    if !client.gives_notices(&mac.key) {
        return Some("Its Codealong is from before it could. Update it there.".into());
    }
    client.notices(&mac.key)?.why
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_is_told_in_hex() {
        let at = NoticesAt { token: vec![0xc0, 0xff, 0x0e], app: "dev.example.app".into(), team: "ATLAS12345".into(), sandbox: true, seal: vec![7; 32] };
        let told: params::NotifyMe = at.clone().into();
        assert_eq!((told.token.as_str(), told.seal.as_str(), told.sandbox), ("c0ff0e", "07".repeat(32).as_str(), true));
        assert_eq!(params::NotifyMe::from(NoticesAt { token: Vec::new(), ..at }).token, "", "it takes none");
    }
}
