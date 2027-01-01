//! The files and folders a session's agent put in front of you (`codealong present`, in every
//! harness, or its harness's own way), as the Mac's file cards and preview have them (the main
//! repo's 2c5cebdbd; SentFiles.tsx, SessionFiles.tsx, filePreview.ts): all a session showed you, by
//! when and with what it said of them, what each is on its Mac, and what's in a folder. Their bytes
//! come as any file a session handed you does (`Conversation::sent_file`).
//!
//! A Mac says what's in its sessions' files from 0.60 (`proto::SESSION_FILES`); one before is asked
//! nothing here, and its conversations show the files as they always did.

use codealong_peer::api::{self, params, FileAt, FolderHolds};

use crate::{builds_since, named, older_mac, Conversation, CoreError, FileKind, SentFile, ACT_WAIT};

/// The first build that lists what its sessions presented and what's in a folder
/// (`proto::SESSION_FILES`).
const SESSION_FILES_SINCE: (u32, u32, u32) = (0, 60, 0);

/// What its Mac says of a file or folder a session named.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct FileLook {
    /// The file, as it's asked for; `kind` says a folder is one.
    pub file: SentFile,
    /// What it is, at its line's end: "PNG · 214 KB", or what a folder holds, "6 images, 1 file".
    pub what: String,
    /// How big a file is; 0 for a folder.
    pub size: u64,
    /// It isn't there any more.
    pub gone: bool,
    /// macOS asks before Codealong reads it, on its Mac's screen, so it's read only once you say
    /// to show it (`SentFile::asked`): what's said of that before you do. None once you have, and
    /// for the rest.
    pub protected: Option<String>,
    /// A folder's first few pictures, for its card to show.
    pub peek: Vec<SentFile>,
}

/// What a session showed you together: a call's files and folders, with what it said of them.
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct FileBundle {
    pub id: String,
    /// When it did; 0 where its record doesn't say.
    pub at: i64,
    /// What it said of them, else "A file" or "Files".
    pub title: String,
    pub files: Vec<FileLook>,
}

/// All a session showed you (`Conversation::session_files`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct SessionFiles {
    /// The latest first: it's what you'd look for.
    pub bundles: Vec<FileBundle>,
    /// How many files and folders it named, however much its folders hold: "4 files, 2 folders".
    /// None where it showed you none.
    pub words: Option<String>,
}

/// What's in a folder (`Conversation::folder`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct FolderLook {
    pub folder: FileLook,
    /// What's right in it, its files first, by name; none in one macOS protects until you say to
    /// show it.
    pub entries: Vec<FileLook>,
    /// It holds more than its Mac listed.
    pub more: bool,
    /// It has a filter: there's more than one thing in it, or a folder to look in.
    pub filters: bool,
}

/// All that's in a folder and in the folders in it, by name, as its Mac went through them
/// (`Conversation::folder_tree`), for its filter to go through as you type: up to 20,000 files and
/// folders, so it's kept here rather than handed to Swift.
#[derive(uniffi::Object)]
pub struct FolderTree {
    tree: api::FolderTree,
}

/// What a folder's filter leaves (`filter_folder`).
#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct FolderFound {
    /// Of what's right in it, in its order.
    pub here: Vec<FileLook>,
    /// What's further in, the nearest first, each with the way to it from the folder. Only its name
    /// and size are known: it's asked about as it's opened (`Conversation::look`).
    pub further: Vec<FoundFurther>,
    /// How far it looked, where that isn't all of it, and what else there is to say, a line each.
    pub notes: Vec<String>,
    /// What to say in place of what it found, where it found nothing.
    pub nothing: Option<String>,
    /// The words typed to find, to mark in what's found.
    pub words: Vec<String>,
}

#[derive(uniffi::Record, Clone, Debug, PartialEq)]
pub struct FoundFurther {
    pub look: FileLook,
    /// The folders it's in, from the one filtered: `src/ui/`.
    pub way: String,
}

/// The most the filter's finds in a folder's own folders show: past it another word is quicker than
/// reading on (FolderView.tsx `UNDER_MOST`).
const FURTHER_MOST: usize = 200;

/// What's typed in a filter, as words to find and words that leave a name out (`-word`), in lower
/// case (the Mac's prFiles.ts `fileQuery`). A `-` alone is a word like any other.
struct FileQuery {
    want: Vec<String>,
    skip: Vec<String>,
}

impl FileQuery {
    fn of(text: &str) -> FileQuery {
        let (skip, want) = text.split_whitespace().map(str::to_lowercase).partition::<Vec<String>, _>(|w| w.len() > 1 && w.starts_with('-'));
        FileQuery { want, skip: skip.into_iter().map(|w| w[1..].to_string()).collect() }
    }

    /// Whether it leaves what's called `name` in `way` (filePreview.ts `hitOf`): the whole way to it
    /// holds every word typed, and none that comes after a `-`. One of the words is in its own name,
    /// at least in part, or a folder's name would bring up all that's in it.
    fn leaves(&self, way: &str, name: &str) -> bool {
        let dir = way.to_lowercase();
        let whole = format!("{dir}{}", name.to_lowercase());
        self.want.iter().all(|w| whole.contains(w)) && !self.skip.iter().any(|w| whole.contains(w)) && (way.is_empty() || self.want.iter().any(|w| whole.match_indices(w.as_str()).any(|(at, _)| at + w.len() > dir.len())))
    }
}

/// What the filter `text` leaves of the folder `look`: of what's right in it, and, once its Mac has
/// said what's under it (`tree`), of all that, but for what its own list has (filePreview.ts
/// `filterEntries`, `filterTree`; FolderView.tsx). Nothing further in until there's a word to find:
/// all that's under it isn't an answer. `why`: its Mac couldn't say, and why.
#[uniffi::export]
pub fn filter_folder(look: FolderLook, tree: Option<std::sync::Arc<FolderTree>>, why: Option<String>, text: String) -> FolderFound {
    let query = FileQuery::of(&text);
    let named = |f: &FileLook| if f.file.kind == FileKind::Folder { format!("{}/", f.file.name) } else { f.file.name.clone() };
    let here: Vec<FileLook> = look.entries.iter().filter(|f| query.leaves("", &named(f))).cloned().collect();
    let inner = look.entries.iter().any(|f| f.file.kind == FileKind::Folder);
    let deep = looks_further(look.clone(), text);
    let tree = tree.filter(|_| deep);
    let listed: std::collections::HashSet<&str> = look.entries.iter().map(|f| f.file.name.as_str()).collect();
    let mut further = Vec::new();
    let mut found = 0;
    let mut find = |way: &str, name: &str, folder: bool, size: u64| {
        let shown = if folder { format!("{name}/") } else { name.to_string() };
        if (way.is_empty() && listed.contains(name)) || !query.leaves(way, &shown) {
            return;
        }
        found += 1;
        if further.len() < FURTHER_MOST {
            further.push(FoundFurther { look: found_look(&look.folder.file, way, name, folder, size), way: way.to_string() });
        }
    };
    for f in tree.iter().flat_map(|t| &t.tree.folders) {
        if !f.way.is_empty() {
            let (way, name) = f.way.split_at(f.way.rfind('/').map_or(0, |at| at + 1));
            find(way, name, true, 0);
        }
        let way = if f.way.is_empty() { String::new() } else { format!("{}/", f.way) };
        for file in &f.files {
            find(&way, &file.name, false, file.size);
        }
    }
    let mut notes = Vec::new();
    match (&tree, why) {
        _ if !deep => {}
        (Some(t), _) => {
            if found > FURTHER_MOST {
                notes.push(format!("These are the first {FURTHER_MOST} of {} in its folders. Another word narrows them.", grouped(found as u64)));
            }
            if t.tree.more {
                notes.push("It holds too much to look through all of it.".into());
            }
            let mut shut: Vec<&str> = Vec::new();
            for name in t.tree.folders.iter().filter(|f| f.shut).map(|f| f.way.rsplit('/').next().unwrap_or(&f.way)) {
                if !shut.contains(&name) {
                    shut.push(name);
                }
            }
            if !shut.is_empty() {
                notes.push(format!("Not looked in: {}/. Open one to filter what\u{2019}s in it.", shut.join("/, ")));
            }
        }
        (None, Some(why)) => notes.push(format!("Its folders weren\u{2019}t looked in. {why}")),
        (None, None) => notes.push("Looking in its folders\u{2026}".into()),
    }
    let looking = deep && tree.is_none() && notes.last().is_some_and(|n| n.starts_with("Looking"));
    let nothing = (here.is_empty() && further.is_empty() && !looking).then(|| format!("Nothing in this folder{} has that in its name.", if tree.is_some() && inner { " or the folders in it" } else { "" }));
    FolderFound { here, further, notes, nothing, words: query.want }
}

/// Whether the filter `text` goes further than what's right in the folder: it has folders in it, or
/// more than its Mac listed, and there's a word to find (words that only leave names out find
/// nothing further in). Its Mac is asked for what's under it then, once.
#[uniffi::export]
pub fn looks_further(look: FolderLook, text: String) -> bool {
    (look.more || look.entries.iter().any(|f| f.file.kind == FileKind::Folder)) && !FileQuery::of(&text).want.is_empty()
}

/// `name`, in `way` from the folder `at`, as far as its Mac has said: by its name and size.
fn found_look(at: &SentFile, way: &str, name: &str, folder: bool, size: u64) -> FileLook {
    let mut file = inside(at, &format!("{way}{name}"), 0);
    file.name = name.to_string();
    if let Some(dir) = way.strip_suffix('/') {
        file.folder = format!("{}/{dir}", file.folder);
    }
    file.kind = if folder { FileKind::Folder } else { FileKind::of(name) };
    FileLook { what: if folder { "Folder".into() } else { format!("{} \u{b7} {}", type_word(name), size_words(size)) }, size, gone: false, protected: None, peek: Vec::new(), file }
}

fn count(n: u64, one: &str) -> String {
    format!("{} {one}{}", grouped(n), if n == 1 { "" } else { "s" })
}

/// `1,204`, as the Mac writes a count.
fn grouped(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// A file's size as the Finder says it (filePreview.ts `sizeWords`): "812 bytes", "2.1 KB",
/// "214 KB", "1.8 MB".
#[uniffi::export]
pub fn size_words(bytes: u64) -> String {
    if bytes < 1000 {
        return count(bytes, "byte");
    }
    let units = ["KB", "MB", "GB", "TB"];
    let mut n = bytes as f64 / 1000.0;
    let mut unit = 0;
    while n >= 999.5 && unit < units.len() - 1 {
        n /= 1000.0;
        unit += 1;
    }
    if n < 10.0 || (unit > 0 && n < 100.0) { format!("{n:.1} {}", units[unit]) } else { format!("{n:.0} {}", units[unit]) }
}

/// What kind of file it is (filePreview.ts `typeWord`), without the Mac's word in brackets, as its
/// lines leave that out: "PNG", "Markdown", "3D model".
fn type_word(name: &str) -> String {
    let ext = name.rsplit_once('.').filter(|(stem, _)| !stem.is_empty()).map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
    let named = match ext.as_str() {
        "glb" | "stl" | "usdz" => "3D model",
        "blend" => "Blender file",
        "zip" => "ZIP archive",
        "gz" | "tgz" => "Gzip archive",
        "tar" => "Tar archive",
        "dmg" => "Disk image",
        "docx" => "Word document",
        "xlsx" => "Excel workbook",
        "pptx" => "PowerPoint deck",
        "key" => "Keynote deck",
        "numbers" => "Numbers spreadsheet",
        "pages" => "Pages document",
        "psd" => "Photoshop file",
        "sketch" => "Sketch file",
        "fig" => "Figma file",
        "tiff" | "tif" => "TIFF",
        "sqlite" => "SQLite database",
        "db" => "Database",
        "woff" => "WOFF font",
        "woff2" => "WOFF2 font",
        "ttf" => "TrueType font",
        "otf" => "OpenType font",
        "wasm" => "WebAssembly",
        "md" | "markdown" => "Markdown",
        "htm" => "HTML",
        "jpg" => "JPEG",
        "webp" => "WebP",
        "ts" | "tsx" => "TypeScript",
        "js" | "jsx" | "mjs" => "JavaScript",
        "py" => "Python",
        "rs" => "Rust",
        "go" => "Go",
        "rb" => "Ruby",
        "swift" => "Swift",
        "sh" => "Shell script",
        "yml" => "YAML",
        "txt" => "Text",
        "log" => "Log",
        "webm" => "WebM",
        "" => "File",
        _ if ext.chars().count() > 6 => "File",
        _ => return ext.to_uppercase(),
    };
    named.to_string()
}

/// What a folder holds (filePreview.ts `holdsWords`): "6 images, 1 file".
fn holds_words(h: &FolderHolds) -> String {
    let parts: Vec<String> = [(h.images, "image"), (h.others, "file")].into_iter().filter(|(n, _)| *n > 0).map(|(n, one)| count(n.into(), one)).collect();
    match (parts.is_empty(), h.more) {
        (true, true) => "Many folders".into(),
        (true, false) => "Empty".into(),
        (false, more) => format!("{}{}", parts.join(", "), if more { " and more" } else { "" }),
    }
}

/// The place macOS protects that a path is in, as a person knows it (FileStage.tsx
/// `protectedPlace`).
fn protected_place(shown: &str) -> String {
    let mut parts = shown.split('/');
    match (parts.next(), parts.next(), parts.next()) {
        (Some("~"), Some("Library"), Some("Mobile Documents")) => "iCloud Drive".into(),
        (Some("~"), Some("Library"), Some("CloudStorage")) => "a cloud folder".into(),
        (Some("~"), Some("Library"), _) => "another app\u{2019}s folder".into(),
        (Some("~"), Some(first), _) => first.into(),
        (_, Some("Volumes"), Some(volume)) => volume.into(),
        _ => "a folder".into(),
    }
}

/// `entry`, named in `file`'s place, as the phone shows it: `file` with what its Mac says it is.
fn look(file: SentFile, entry: &api::FileEntry, mac: &str) -> FileLook {
    let folder = entry.kind == api::FileKind::Folder;
    let gone = entry.kind == api::FileKind::Gone;
    let protected = entry.protected && !file.asked;
    let name = if entry.name.is_empty() { file.name.clone() } else { entry.name.clone() };
    let file = SentFile {
        folder: entry.shown.rsplit_once('/').map(|(f, _)| f.to_string()).filter(|f| !f.is_empty()).unwrap_or(file.folder),
        kind: if folder { FileKind::Folder } else { FileKind::of(&name) },
        // A folder's time isn't its files' own, which each listing says.
        changed: if folder { 0 } else { entry.changed },
        name,
        ..file
    };
    let what = match (&entry.holds, gone, folder) {
        (_, true, _) => "Not there any more".into(),
        (_, _, true) if protected => "macOS protects it".into(),
        (Some(h), _, true) => holds_words(h),
        (None, _, true) => "Folder".into(),
        _ => format!("{} \u{b7} {}", type_word(&file.name), size_words(entry.size)),
    };
    // Their own times aren't said until it's listed: the folder's stands for them.
    let peek = entry.holds.iter().flat_map(|h| &h.peek).map(|name| SentFile { changed: entry.changed, ..inside(&file, name, 0) }).collect();
    FileLook {
        what,
        size: entry.size,
        gone,
        protected: protected.then(|| format!("It\u{2019}s in {} on {mac}. Showing it may bring up a question from macOS on that Mac\u{2019}s screen, not on this phone.", protected_place(&entry.shown))),
        peek,
        file,
    }
}

/// `name`, right in the folder `at` (filePreview.ts `inside`): asked for by the way there from the
/// folder its session named, and shown where that one was said to be.
fn inside(at: &SentFile, name: &str, index: u32) -> SentFile {
    let entry = if at.entry.is_empty() { name.to_string() } else { format!("{}/{name}", at.entry.trim_end_matches('/')) };
    let folder = if at.folder.is_empty() { at.name.clone() } else { format!("{}/{}", at.folder, at.name) };
    SentFile { name: name.to_string(), folder, kind: FileKind::of(name), index, shown: false, entry, changed: 0, ..at.clone() }
}

/// How its Mac is asked about a file: by the item that names it, and its path as that says it.
fn at(file: &SentFile) -> FileAt {
    FileAt { cursor: file.cursor, n: file.n, path: file.named().to_string(), entry: file.entry.clone(), asset: String::new() }
}

/// A bundle's files as the phone asks for them, each by its place among them, as its Mac counts
/// them too.
fn bundle(b: &api::FileBundle, mac: &str) -> FileBundle {
    let files: Vec<FileLook> = b.files.iter().zip(0..).map(|(f, index)| look(SentFile { cursor: b.cursor, n: b.n, index, ..SentFile::of(&f.path) }, f, mac)).collect();
    let said = b.caption.as_deref().map(str::trim).filter(|c| !c.is_empty());
    FileBundle { id: format!("{}:{}", b.cursor, b.n), at: b.at, title: said.unwrap_or(if files.len() == 1 { "A file" } else { "Files" }).to_string(), files }
}

/// What a session named, by how many files and folders (filePreview.ts `presentedWords`): one
/// shown again counts once.
fn presented_words(bundles: &[api::FileBundle]) -> Option<String> {
    let named: std::collections::HashMap<&str, bool> = bundles.iter().flat_map(|b| &b.files).map(|f| (f.path.as_str(), f.kind == api::FileKind::Folder)).collect();
    let folders = named.values().filter(|f| **f).count() as u64;
    let files = named.len() as u64 - folders;
    let said: Vec<String> = [(files, "file"), (folders, "folder")].into_iter().filter(|(n, _)| *n > 0).map(|(n, one)| count(n, one)).collect();
    (!said.is_empty()).then(|| said.join(", "))
}

fn session_files(said: &api::SessionFiles, mac: &str) -> SessionFiles {
    SessionFiles { bundles: said.bundles.iter().rev().filter(|b| !b.files.is_empty()).map(|b| bundle(b, mac)).collect(), words: presented_words(&said.bundles) }
}

fn folder_look(file: SentFile, said: &api::FolderList, mac: &str) -> FolderLook {
    let folder = look(file, &said.folder, mac);
    let entries: Vec<FileLook> = said.entries.iter().zip(0..).map(|(e, index)| look(inside(&folder.file, &e.name, index), e, mac)).collect();
    let filters = entries.len() > 1 || entries.iter().any(|f| f.file.kind == FileKind::Folder);
    FolderLook { folder, entries, more: said.more, filters }
}

impl Conversation {
    /// Its Mac, as a sentence names it, where it can say what its sessions' files are.
    fn files_mac(&self) -> Option<String> {
        self.client.devices().into_iter().find(|d| (d.short == self.device || d.key == self.device) && builds_since(&d.app, SESSION_FILES_SINCE)).map(|d| d.name)
    }

    fn ask_files<T: serde::de::DeserializeOwned>(&self, method: &'static str, params: impl serde::Serialize) -> Result<T, CoreError> {
        let params = serde_json::to_value(params).map_err(|e| CoreError::Failed(e.to_string()))?;
        let said = self.client.ask(&self.device, method, params, ACT_WAIT).map_err(|e| older_mac(e, &self.client, &self.device, "look through its sessions\u{2019} files here"))?;
        serde_json::from_value(said).map_err(|e| CoreError::Failed(format!("The other device's answer didn't read: {e}")))
    }
}

#[uniffi::export]
impl Conversation {
    /// All its agent showed you, as its Mac lists it now; None from a Mac before 0.60, which isn't
    /// asked.
    pub fn session_files(&self) -> Result<Option<SessionFiles>, CoreError> {
        let Some(mac) = self.files_mac() else { return Ok(None) };
        let said: api::SessionFiles = self.ask_files(api::SESSION_FILES, serde_json::json!({ "key": self.key }))?;
        Ok(Some(session_files(&said, &mac)))
    }

    /// What a file or folder it named is on its Mac now, for one tapped before that's known. None
    /// where its Mac finds none, and from a Mac before 0.60, which isn't asked.
    pub fn look(&self, file: SentFile) -> Result<Option<FileLook>, CoreError> {
        let Some(mac) = self.files_mac() else { return Ok(None) };
        let said: Vec<Option<api::FileEntry>> = self.ask_files(api::SESSION_FILE_STAT, params::FileStat { key: self.key.clone(), files: vec![at(&file)] })?;
        Ok(said.into_iter().next().flatten().map(|e| look(file, &e, &mac)))
    }

    /// Asks its Mac which of the files its replies name are there (named.rs), the newest named first,
    /// and says whether more of them are than were: what's read of it (`kept`) links to them then.
    /// Each is asked about once, and one that wasn't there again a while later. A Mac before 0.60,
    /// which can't say, isn't asked.
    pub fn find_named(&self) -> bool {
        if self.files_mac().is_none() {
            return false;
        }
        named::look_up(
            &self.looks,
            || {
                // In the order `shown` takes them.
                let st = self.st.lock().unwrap_or_else(|e| e.into_inner());
                let mut looks = self.looks.lock().unwrap_or_else(|e| e.into_inner());
                let replies = || st.items.iter().rev().filter(|i| i.kind == "agent");
                for i in replies() {
                    looks.read((i.cursor, i.n), i.text.len(), || named::names_in(&i.text));
                }
                looks.due(replies().map(|i| (i.cursor, i.n)), std::time::Instant::now())
            },
            |files| self.ask_files(api::SESSION_FILE_STAT, params::FileStat { key: self.key.clone(), files }).ok(),
        )
    }

    /// What's in a folder it showed you, or in one under it (`file`). One macOS protects says only
    /// that (`FileLook::protected`) until it's asked for with `SentFile::asked`.
    pub fn folder(&self, file: SentFile) -> Result<FolderLook, CoreError> {
        let mac = self.files_mac().ok_or_else(|| CoreError::Failed(format!("Update Codealong on {} to look through its sessions\u{2019} files here.", crate::mac_name(&self.client, &self.device))))?;
        let said: api::FolderList = self.ask_files(api::SESSION_FOLDER_LIST, params::FolderList { key: self.key.clone(), at: at(&file), asked: file.asked })?;
        Ok(folder_look(file, &said, &mac))
    }

    /// All that's in a folder it showed you (`file`), or in one under it, and in the folders in it,
    /// for its filter. A Mac from before 0.61 isn't asked (`proto::FOLDER_TREE`, which the client
    /// goes by): the error says to update it.
    pub fn folder_tree(&self, file: SentFile) -> Result<std::sync::Arc<FolderTree>, CoreError> {
        let tree: api::FolderTree = self.ask_files(api::SESSION_FOLDER_TREE, params::FolderList { key: self.key.clone(), at: at(&file), asked: file.asked })?;
        Ok(std::sync::Arc::new(FolderTree { tree }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use codealong_peer::api::FileEntry;

    fn file(path: &str, size: u64) -> FileEntry {
        let name = path.rsplit('/').next().unwrap().to_string();
        FileEntry { path: path.into(), shown: crate::home_as_tilde(path), name, kind: api::FileKind::File, size, changed: 7, ..Default::default() }
    }

    fn folder(path: &str, holds: Option<FolderHolds>) -> FileEntry {
        FileEntry { kind: api::FileKind::Folder, size: 0, holds, ..file(path, 0) }
    }

    /// As filePreview.test.ts has them.
    #[test]
    fn sizes_kinds_and_folders_read_as_on_the_mac() {
        let sizes = [(0, "0 bytes"), (1, "1 byte"), (812, "812 bytes"), (2_100, "2.1 KB"), (214_000, "214 KB"), (999_600, "1.0 MB"), (1_840_000, "1.8 MB"), (128_000_000, "128 MB")];
        for (bytes, said) in sizes {
            assert_eq!(size_words(bytes), said);
        }
        for (name, said) in [("a.png", "PNG"), ("plan.md", "Markdown"), ("tour.glb", "3D model"), ("Makefile", "File"), (".env", "File"), ("a.jpg", "JPEG"), ("x.verylongone", "File"), ("cameras.json", "JSON")] {
            assert_eq!(type_word(name), said, "{name}");
        }
        let holds = |images, others, more| holds_words(&FolderHolds { images, others, more, ..Default::default() });
        assert_eq!((holds(6, 1, false).as_str(), holds(0, 0, false).as_str(), holds(0, 0, true).as_str(), holds(1204, 0, true).as_str()), ("6 images, 1 file", "Empty", "Many folders", "1,204 images and more"));
    }

    #[test]
    fn a_sessions_files_come_latest_first_and_are_asked_for_by_their_place() {
        let renders = folder("/Users/me/atlas/renders", Some(FolderHolds { images: 6, others: 1, peek: vec!["01-entry.jpg".into()], ..Default::default() }));
        let said = api::SessionFiles {
            bundles: vec![
                api::FileBundle { cursor: 40, n: 1, at: 9, caption: Some(" The tour ".into()), files: vec![file("/Users/me/atlas/tour.mp4", 26_327), renders.clone()] },
                api::FileBundle { cursor: 90, n: 0, at: 12, caption: None, files: vec![] },
                // A script's, which no call in the conversation has: named by its time.
                api::FileBundle { cursor: 95_000, n: api::NOTED, at: 95_000, caption: None, files: vec![FileEntry { kind: api::FileKind::Gone, ..file("/tmp/out.png", 0) }, renders] },
            ],
        };
        let got = session_files(&said, "Mini");
        assert_eq!(got.words.as_deref(), Some("2 files, 1 folder"), "one shown again counts once");
        assert_eq!(got.bundles.iter().map(|b| (b.title.as_str(), b.at)).collect::<Vec<_>>(), [("Files", 95_000), ("The tour", 9)]);
        let tour = &got.bundles[1].files[0];
        assert_eq!((tour.file.cursor, tour.file.n, tour.file.index, tour.file.kind, tour.what.as_str()), (40, 1, 0, FileKind::Film, "MP4 \u{b7} 26 KB"));
        let folder = &got.bundles[1].files[1];
        assert_eq!((folder.file.kind, folder.file.index, folder.file.folder.as_str(), folder.what.as_str()), (FileKind::Folder, 1, "~/atlas", "6 images, 1 file"));
        assert_eq!((folder.peek[0].path.as_str(), folder.peek[0].entry.as_str(), folder.peek[0].kind, folder.peek[0].changed), ("/Users/me/atlas/renders", "01-entry.jpg", FileKind::Picture, 7));
        let gone = &got.bundles[0].files[0];
        assert_eq!((gone.gone, gone.what.as_str()), (true, "Not there any more"));
        assert_eq!(session_files(&api::SessionFiles::default(), "Mini").words, None);
    }

    #[test]
    fn whats_in_a_folder_is_asked_for_by_the_way_there() {
        let top = SentFile { cursor: 40, n: 1, ..SentFile::of("/Users/me/atlas/renders/") };
        let said = api::FolderList { folder: folder("/Users/me/atlas/renders", None), entries: vec![file("/Users/me/atlas/renders/a.png", 10), folder("/Users/me/atlas/renders/eye level", None)], more: true };
        let got = folder_look(top, &said, "Mini");
        assert_eq!((got.folder.file.name.as_str(), got.more), ("renders", true));
        assert_eq!(at(&got.entries[0].file), FileAt { cursor: 40, n: 1, path: "/Users/me/atlas/renders/".into(), entry: "a.png".into(), asset: String::new() });
        assert_eq!(got.entries[0].file.changed, 7);
        let deeper = api::FolderList { folder: folder("/Users/me/atlas/renders/eye level", None), entries: vec![file("/Users/me/atlas/renders/eye level/b.png", 10)], more: false };
        let got = folder_look(got.entries[1].file.clone(), &deeper, "Mini");
        assert_eq!((got.entries[0].file.entry.as_str(), got.entries[0].file.folder.as_str()), ("eye level/b.png", "~/atlas/renders/eye level"));
        assert!(!got.filters, "one file has nothing to filter");
    }

    /// As filePreview.test.ts has it: the words can be anywhere on the way, one of them in the name.
    #[test]
    fn a_folders_filter_finds_whats_in_its_folders_too() {
        let top = SentFile { cursor: 40, n: 1, ..SentFile::of("/Users/me/atlas") };
        let said = api::FolderList { folder: folder("/Users/me/atlas", None), entries: vec![file("/Users/me/atlas/README.md", 10), file("/Users/me/atlas/map.png", 10), folder("/Users/me/atlas/src", None)], more: false };
        let look = folder_look(top, &said, "Mini");
        assert!(look.filters);
        let files = |names: &[&str]| names.iter().map(|n| api::TreeFile { name: (*n).into(), size: 2_100 }).collect::<Vec<_>>();
        let tree = std::sync::Arc::new(FolderTree {
            tree: api::FolderTree {
                folders: vec![
                    api::TreeFolder { way: String::new(), files: files(&["README.md", "map.png"]), shut: false },
                    api::TreeFolder { way: "src".into(), files: files(&["map.ts"]), shut: false },
                    api::TreeFolder { way: "node_modules".into(), files: vec![], shut: true },
                    api::TreeFolder { way: "src/map".into(), files: files(&["tiles.ts", "map-pins.ts"]), shut: false },
                ],
                more: false,
            },
        });
        let find = |tree: Option<&std::sync::Arc<FolderTree>>, why: Option<&str>, text: &str| filter_folder(look.clone(), tree.cloned(), why.map(String::from), text.into());
        let names = |f: &FolderFound| (f.here.iter().map(|l| l.file.name.clone()).collect::<Vec<_>>(), f.further.iter().map(|l| format!("{}{}", l.way, l.look.file.name)).collect::<Vec<_>>());
        let map = find(Some(&tree), None, "MAP");
        assert_eq!(names(&map), (vec!["map.png".into()], vec!["src/map.ts".into(), "src/map".into(), "src/map/map-pins.ts".into()]), "a folder's name doesn't bring up all that's in it");
        assert_eq!((map.notes, map.words), (vec!["Not looked in: node_modules/. Open one to filter what\u{2019}s in it.".to_string()], vec!["map".to_string()]));
        // Asked for by the way there from the folder its session named.
        let pins = &map.further[2].look;
        assert_eq!((pins.file.entry.as_str(), pins.file.folder.as_str(), pins.what.as_str(), pins.file.path.as_str()), ("src/map/map-pins.ts", "~/atlas/src/map", "TypeScript \u{b7} 2.1 KB", "/Users/me/atlas"));
        assert_eq!(map.further[1].look.file.kind, FileKind::Folder);
        // Words on the way and in the name, in any order; one after a `-` leaves out what holds it.
        assert_eq!(names(&find(Some(&tree), None, "ts src")).1, ["src/map.ts", "src/map/tiles.ts", "src/map/map-pins.ts"]);
        assert_eq!(names(&find(Some(&tree), None, "map -pins -png")), (vec![], vec!["src/map.ts".into(), "src/map".into()]));
        // Words that only leave names out look no further in.
        let without = find(Some(&tree), None, "-map");
        assert_eq!((names(&without), without.notes), ((vec!["README.md".into(), "src".into()], vec![]), vec![]));
        assert!(!looks_further(look.clone(), "-map".into()) && looks_further(look.clone(), "a".into()));
        // While it's looking, nothing isn't said yet; what its Mac can't say, it says why.
        let looking = find(None, None, "tiles");
        assert_eq!((looking.nothing, looking.notes), (None, vec!["Looking in its folders\u{2026}".to_string()]));
        let old = find(None, Some("Update Codealong on Mini."), "tiles");
        assert_eq!((old.nothing.as_deref(), old.notes), (Some("Nothing in this folder has that in its name."), vec!["Its folders weren\u{2019}t looked in. Update Codealong on Mini.".to_string()]));
        assert_eq!(find(Some(&tree), None, "zebra").nothing.as_deref(), Some("Nothing in this folder or the folders in it has that in its name."));
    }

    /// One macOS protects says so until you say to show it, and then all that's in it shows.
    #[test]
    fn a_protected_folder_waits_for_you() {
        let held = FileEntry { protected: true, ..folder("/Users/me/Downloads/shots", None) };
        let shots = SentFile { cursor: 40, n: 1, ..SentFile::of("/Users/me/Downloads/shots") };
        let before = folder_look(shots.clone(), &api::FolderList { folder: held.clone(), ..Default::default() }, "Mini");
        assert_eq!(before.folder.what, "macOS protects it");
        assert_eq!(before.folder.protected.as_deref(), Some("It\u{2019}s in Downloads on Mini. Showing it may bring up a question from macOS on that Mac\u{2019}s screen, not on this phone."));
        let entry = FileEntry { protected: true, ..file("/Users/me/Downloads/shots/a.png", 10) };
        let after = folder_look(SentFile { asked: true, ..shots }, &api::FolderList { folder: FileEntry { holds: Some(FolderHolds { images: 1, ..Default::default() }), ..held }, entries: vec![entry], more: false }, "Mini");
        assert_eq!((after.folder.protected, after.folder.what.as_str()), (None, "1 image"));
        assert!(after.entries[0].protected.is_none() && after.entries[0].file.asked);
        for (shown, place) in [("~/Library/Mobile Documents/com~apple~CloudDocs/a.png", "iCloud Drive"), ("/Volumes/Archive/a.png", "Archive"), ("~/Library/Containers/x/a.png", "another app\u{2019}s folder"), ("/private/x", "a folder")] {
            assert_eq!(protected_place(shown), place);
        }
    }
}
