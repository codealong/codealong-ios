//! Local HTML previews. WebKit reads a movie in hundreds of tiny ranges, often just a few
//! bytes at a time. Keep the most recent parts for as long as this page is open. Never share
//! them with another page, even one that asks for the same relative name.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Mutex;

use super::{api, params, Client, Conversation, CoreError, SentFile, SentPart};

const CHUNK: u64 = api::FILE_PART_BYTES as u64;

#[derive(uniffi::Object)]
pub struct HtmlAssets {
    client: Client,
    device: String,
    page: params::SentFile,
    cache: Mutex<Cache>,
}

impl HtmlAssets {
    pub(super) fn new(conv: &Conversation, file: SentFile) -> Self {
        let page = params::SentFile { key: conv.key.clone(), cursor: file.cursor, n: file.n, file: file.index, ..Default::default() };
        Self { client: conv.client.clone(), device: conv.device.clone(), page, cache: Mutex::default() }
    }
}

/// One piece of the requested range. Its response headers describe the whole range,
/// even when more reads will follow. Both ends are byte offsets, the end exclusive.
#[derive(uniffi::Record, Debug)]
pub struct HtmlPart {
    pub start: u64,
    pub end: u64,
    pub size: u64,
    pub bytes: Vec<u8>,
}

#[uniffi::export]
impl HtmlAssets {
    /// One request at a time to this page's Mac. The peer client checks for HTML_ASSETS
    /// on the connection it will send on, so an old Mac can't answer with the page itself.
    pub fn read(&self, name: String, range: Option<String>, sent: u64) -> Result<HtmlPart, CoreError> {
        if name.is_empty() || name.len() > 2048 {
            return Err("That isn't a local file.".to_string().into());
        }
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        Ok(cache.read(&name, range.as_deref(), sent, |from| {
            let asked = params::SentFile { asset: name.clone(), from, ..self.page.clone() };
            let (bytes, part) = self.client.sent_file(&self.device, &asked)?;
            Ok(SentPart { bytes, size: part.size, changed: part.changed })
        })?)
    }
}

#[derive(Default)]
struct Cache {
    versions: HashMap<String, (u64, i64)>,
    parts: VecDeque<(String, u64, Vec<u8>)>,
}

impl Cache {
    fn read(&mut self, name: &str, range: Option<&str>, sent: u64, mut fetch: impl FnMut(u64) -> Result<SentPart, String>) -> Result<HtmlPart, String> {
        let size = match self.versions.get(name) {
            Some(&(size, _)) => size,
            None => {
                self.load(name, 0, fetch(0)?)?;
                self.versions[name].0
            }
        };
        let Range { start, end } = bounds(range, size).ok_or("That part of the file isn't there.")?;
        let offset = start.checked_add(sent).filter(|&n| n <= end).ok_or("That part of the file isn't there.")?;
        if offset == end {
            return Ok(HtmlPart { start, end, size, bytes: Vec::new() });
        }
        let from = offset / CHUNK * CHUNK;
        if let Some(i) = self.parts.iter().position(|(path, at, _)| path == name && *at == from) {
            let recent = self.parts.remove(i).unwrap();
            self.parts.push_front(recent);
        } else {
            self.load(name, from, fetch(from)?)?;
        }
        let data = &self.parts[0].2;
        let bytes = data[(offset - from) as usize..(end - from).min(data.len() as u64) as usize].to_vec();
        Ok(HtmlPart { start, end, size, bytes })
    }

    fn load(&mut self, name: &str, from: u64, part: SentPart) -> Result<(), String> {
        let stamp = (part.size, part.changed);
        if part.bytes.len() as u64 != part.size.saturating_sub(from).min(CHUNK) || self.versions.get(name).is_some_and(|v| *v != stamp) {
            return Err("A file on this page changed. Open the page again.".into());
        }
        self.versions.insert(name.into(), stamp);
        self.parts.push_front((name.into(), from, part.bytes));
        self.parts.truncate(24);
        Ok(())
    }
}

/// The single byte ranges a player asks for, including an open end and a suffix.
fn bounds(range: Option<&str>, size: u64) -> Option<Range<u64>> {
    let Some(range) = range else { return Some(0..size) };
    let (left, right) = range.strip_prefix("bytes=")?.split_once('-')?;
    let (start, end) = if left.is_empty() {
        (size.saturating_sub(right.parse().ok()?), size)
    } else {
        let end = if right.is_empty() { size } else { right.parse::<u64>().ok()?.saturating_add(1).min(size) };
        (left.parse().ok()?, end)
    };
    (start < end).then_some(start..end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn movie_probes_and_seeks_use_the_same_parts() {
        let mut cache = Cache::default();
        let mut calls = Vec::new();
        let mut read = |range: &str, sent| cache.read("clips/a.mp4", Some(range), sent, |from| {
            calls.push(from);
            let size = CHUNK * 2 + 10;
            Ok(SentPart { size, changed: 42, bytes: vec![(from / CHUNK) as u8; (size - from).min(CHUNK) as usize] })
        }).unwrap();
        assert_eq!(read("bytes=0-1", 0).bytes, [0, 0]);
        assert_eq!(read("bytes=40-47", 0).bytes, [0; 8]);
        assert_eq!(read("bytes=-3", 0).bytes, [2; 3]);
        let crossing = format!("bytes={}-", CHUNK * 2 - 1);
        let first = read(&crossing, 0);
        assert_eq!((first.start, first.end, first.bytes), (CHUNK * 2 - 1, CHUNK * 2 + 10, vec![1]));
        assert_eq!(read(&crossing, 1).bytes, [2; 10]);
        assert_eq!(calls, [0, CHUNK * 2, CHUNK]);
    }

    #[test]
    fn a_page_keeps_recent_files_and_checks_the_version_when_reading_an_evicted_one() {
        let mut cache = Cache::default();
        for index in 0..25 {
            let part = cache.read(&format!("{index}.png"), None, 0, |_| Ok(SentPart { size: 1, changed: 4, bytes: vec![index] })).unwrap();
            assert_eq!(part.bytes, [index]);
        }
        assert_eq!(cache.parts.len(), 24);
        assert_eq!(cache.read("24.png", None, 0, |_| panic!("already here")).unwrap().bytes, [24]);
        assert!(cache.read("0.png", None, 0, |_| Ok(SentPart { size: 1, changed: 5, bytes: vec![1] })).is_err());
    }

    #[test]
    fn whole_resources_and_invalid_ranges() {
        assert_eq!(bounds(None, 0), Some(0..0));
        assert_eq!(bounds(None, 45), Some(0..45));
        assert_eq!(bounds(Some("bytes=1-99"), 4), Some(1..4));
        for range in ["bytes=-", "bytes=4-", "bytes=3-0", "bytes=-0", "bytes=0-1,3-4", "bad"] {
            assert_eq!(bounds(Some(range), 4), None);
        }
        let mut cache = Cache::default();
        let sample = |changed| Ok(SentPart { size: CHUNK + 1, changed, bytes: vec![0; CHUNK as usize] });
        assert_eq!(cache.read("a", None, 0, |_| sample(1)).unwrap().bytes.len(), CHUNK as usize);
        assert!(cache.read("a", None, CHUNK, |_| Ok(SentPart { size: CHUNK + 1, changed: 2, bytes: vec![1] })).is_err());
        assert!(cache.read("b", None, 0, |_| Ok(SentPart { size: CHUNK, changed: 1, bytes: vec![] })).is_err());
    }
}
