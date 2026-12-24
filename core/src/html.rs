//! Local HTML previews. WebKit reads a movie in hundreds of tiny ranges, often just a few
//! bytes at a time. Keep the most recent parts for as long as this page is open. Never share
//! them with another page, even one that asks for the same relative name.

use std::collections::{HashMap, VecDeque};
use std::ops::Range;
use std::sync::Mutex;

use super::{api, params, Client, Conversation, CoreError, SentFile, SentPart};

#[derive(uniffi::Object)]
pub struct HtmlAssets {
    client: Client,
    device: String,
    key: String,
    page: SentFile,
    cache: Mutex<Cache>,
}

impl HtmlAssets {
    pub(super) fn new(conv: &Conversation, page: SentFile) -> Self {
        Self { client: conv.client.clone(), device: conv.device.clone(), key: conv.key.clone(), page, cache: Mutex::default() }
    }
}

/// Identify the page as it was asked for: by its place in the conversation, or by its path where
/// it's in a folder. An empty asset would ask the Mac for the page itself.
fn asset_request(key: &str, page: &SentFile, name: &str, from: u64) -> Result<params::SentFile, String> {
    if name.is_empty() || name.len() > 2048 {
        return Err("That isn't a local file.".into());
    }
    Ok(params::SentFile { asset: name.into(), from, ..page.request(key) })
}

/// Where a page is served in its preview, one level below the root, so what it names a folder up
/// (`../theme/base.css`) keeps that step: a browser resolves it before it asks (the Mac's
/// filepage.rs, sentfile/html.rs `asset_name`, since 0.61).
#[uniffi::export]
pub fn html_page_path() -> String {
    format!("/{PAGE}index.html")
}

const PAGE: &str = ".page/";

/// What the page names the file its preview asks for at `path`, for its Mac, which says whether the
/// page does name it and may use it: one beside the page or under it by its way there, one a folder
/// up with the step put back. None for a way that would go further up. A Mac from before 0.61
/// refuses one a folder up.
#[uniffi::export]
pub fn html_asset_name(path: String) -> Option<String> {
    let path = path.strip_prefix('/')?;
    let (step, name) = path.strip_prefix(PAGE).map_or(("../", path), |name| ("", name));
    (!name.is_empty() && !name.split('/').any(|part| part == "..")).then(|| format!("{step}{name}"))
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
        let mut cache = self.cache.lock().unwrap_or_else(|e| e.into_inner());
        Ok(cache.read(&name, range.as_deref(), sent, |from| {
            let asked = asset_request(&self.key, &self.page, &name, from)?;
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
        // The Mac may send parts of a different size than this build knows.
        if let Some(i) = self.parts.iter().position(|(path, at, data)| path == name && (*at..*at + data.len() as u64).contains(&offset)) {
            let recent = self.parts.remove(i).unwrap();
            self.parts.push_front(recent);
        } else {
            self.load(name, offset, fetch(offset)?)?;
        }
        let (_, from, data) = &self.parts[0];
        let bytes = data[(offset - from) as usize..(end - from).min(data.len() as u64) as usize].to_vec();
        Ok(HtmlPart { start, end, size, bytes })
    }

    fn load(&mut self, name: &str, from: u64, mut part: SentPart) -> Result<(), String> {
        let stamp = (part.size, part.changed);
        if self.versions.get(name).is_some_and(|v| *v != stamp) {
            return Err("A file on this page changed. Open the page again.".into());
        }
        if from > part.size || part.bytes.len() as u64 > part.size - from || (from < part.size && part.bytes.is_empty()) {
            return Err("The file didn't arrive whole.".into());
        }
        if part.bytes.len() > api::FILE_PART_BYTES {
            part.bytes.truncate(api::FILE_PART_BYTES);
            part.bytes.shrink_to_fit();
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

    const CHUNK: u64 = api::FILE_PART_BYTES as u64;

    #[test]
    fn asset_requests_name_the_page_as_it_was_asked_for() {
        let page = SentFile { cursor: 51, n: 2, index: 3, ..SentFile::of("/tmp/atlas/index.html") };
        let ask = |name| asset_request("atlas", &page, name, 74);
        assert_eq!(ask("clips/a.mp4").unwrap(), params::SentFile {
            key: "atlas".into(), cursor: 51, n: 2, file: 3, asset: "clips/a.mp4".into(), from: 74, ..Default::default()
        });
        // One in a folder it showed you: by the folder's path and the way there.
        let inside = SentFile { cursor: 51, n: 2, entry: "site/index.html".into(), ..SentFile::of("/tmp/atlas") };
        let asked = asset_request("atlas", &inside, "a.css", 0).unwrap();
        assert_eq!((asked.path.as_str(), asked.entry.as_str(), asked.asset.as_str(), asked.file), ("/tmp/atlas", "site/index.html", "a.css", u32::MAX));
        assert!(ask("").is_err());
        assert!(ask(&"a".repeat(2049)).is_err());
    }

    /// What a page names a folder up keeps that step, though the browser resolves it.
    #[test]
    fn an_asset_a_folder_up_is_asked_for_as_the_page_names_it() {
        let name = |path: &str| html_asset_name(path.into());
        assert_eq!(html_page_path(), "/.page/index.html");
        assert_eq!(name("/.page/css/a b.css").as_deref(), Some("css/a b.css"));
        assert_eq!(name("/theme/base.css").as_deref(), Some("../theme/base.css"));
        for path in ["/.page/", "/", "", "/.page/../secret", "/theme/../../x"] {
            assert_eq!(name(path), None, "{path}");
        }
    }

    #[test]
    fn parts_can_be_shorter_or_longer_than_this_build_expects() {
        let mut cache = Cache::default();
        let size = CHUNK + 5;
        let mut read = |sent| cache.read("clip.mp4", None, sent, |from| {
            let count = match from {
                0 => 3,
                3 => CHUNK + 2,
                n if n == CHUNK + 3 => 2,
                _ => panic!("unexpected read from {from}"),
            };
            Ok(SentPart { size, changed: 9, bytes: vec![1; count as usize] })
        }).unwrap();
        assert_eq!(read(0).bytes.len(), 3);
        assert_eq!(read(1).bytes.len(), 2);
        assert_eq!(read(3).bytes.len(), CHUNK as usize);
        assert_eq!(read(CHUNK + 3).bytes.len(), 2);
    }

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
        let crossing = format!("bytes={}-{}", CHUNK - 1, CHUNK + 9);
        let first = read(&crossing, 0);
        assert_eq!((first.start, first.end, first.bytes), (CHUNK - 1, CHUNK + 10, vec![0]));
        assert_eq!(read(&crossing, 1).bytes, [1; 10]);
        assert_eq!(calls, [0, CHUNK * 2 + 7, CHUNK]);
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
