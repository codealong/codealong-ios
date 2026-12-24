import SwiftUI

/// The files a session showed you, for its page: all of them as its Mac lists them (from 0.60), what
/// its Mac says each is, and the sheet that lists them. A Mac from before says none of it, and its
/// conversations show their files as they always did.
@MainActor
@Observable
final class ShownFiles {
    /// All it showed you; nil until its Mac has said, and where it can't.
    private(set) var all: SessionFiles?
    /// The sheet that lists them, when it's up.
    var open: FilesOpen?
    @ObservationIgnored private var looks: [String: FileLook] = [:]

    /// Asks its Mac for them again. An answer that comes once another read has begun is that one's
    /// to give: it could be from before what the session has shown since.
    func read(_ conversation: Conversation) async {
        guard let said = try? await Task.detached(operation: { try conversation.sessionFiles() }).value, !Task.isCancelled, said != all else { return }
        looks = Dictionary(said.bundles.flatMap(\.files).map { (Self.place($0.file), $0) }, uniquingKeysWith: { _, last in last })
        all = said
    }

    /// What its Mac has said a file the conversation shows is; nil until then.
    func look(_ file: SentFile) -> FileLook? {
        // Read here so what shows it is drawn again once its Mac has said.
        all == nil || file.shown || !file.entry.isEmpty ? nil : looks[Self.place(file)]
    }

    /// The same, asked of its Mac where it hasn't said: a tap goes by what's there now.
    func looked(_ file: SentFile, _ conversation: Conversation?) async -> FileLook? {
        if let look = look(file) { return look }
        guard let conversation else { return nil }
        return try? await Task.detached { try conversation.look(file: file) }.value
    }

    /// By the item that names it and its place among that item's files, as its Mac counts them.
    private static func place(_ file: SentFile) -> String {
        "\(file.cursor) \(file.n) \(file.index)"
    }
}

/// The files sheet, opened on its list, or on a folder, or with a file of the list opened in it.
struct FilesOpen: Identifiable {
    let id = UUID()
    var folder: SentFile?
    /// The name of one to open once it's up, for a test (`PRESS=files:<name>`).
    var pressed: String?
    /// What to type in the filter of the folder it opens on, for a test (`PRESS=files:<folder>?<words>`).
    var filter = ""
}

/// A file macOS protects, waiting for you to say to show it (`FileLook.protected`).
struct AsksToShow: Identifiable {
    let file: SentFile
    let why: String
    /// Shows it, told that you said to (`SentFile.asked`).
    let show: (SentFile) -> Void
    var id: SentFile { file }
}

extension View {
    /// Says what showing a file macOS protects may bring up on its Mac before it's shown.
    func asksToShow(_ asks: Binding<AsksToShow?>) -> some View {
        alert("macOS protects this file", isPresented: Binding(get: { asks.wrappedValue != nil }, set: { if !$0 { asks.wrappedValue = nil } }), presenting: asks.wrappedValue) { it in
            Button("Show file") {
                var file = it.file
                file.asked = true
                it.show(file)
            }
            Button("Cancel", role: .cancel) {}
        } message: {
            Text($0.why)
        }
    }
}

/// The files a session showed you, on its page: read from its Mac, listed in the sheet, and asked
/// about where macOS protects one.
struct FilesShown: ViewModifier {
    @Bindable var files: ShownFiles
    @Binding var asks: AsksToShow?
    let key: String
    let mac: String?
    /// The conversation to read them of; nil while its Mac can't be asked.
    let reads: Conversation?
    /// When it last did anything.
    let moved: Int64

    func body(content: Content) -> some View {
        content
            .environment(files)
            .asksToShow($asks)
            .sheet(item: $files.open) { FilesSheet(key: key, mac: mac, files: files, start: $0) }
            // As its page opens, and again a moment after it last did anything: a turn moves it often.
            .task(id: "\(key) \(reads != nil) \(moved)") {
                guard let reads else { return }
                if files.all != nil { try? await Task.sleep(for: .seconds(1.5)) }
                if !Task.isCancelled { await files.read(reads) }
            }
    }
}

/// All a session showed you, the latest first, together as it showed them, under what it said of
/// them and when: the list beside the Mac's file preview (PreviewSide.tsx). A file opens as one in
/// the conversation does, and a folder to what's in it.
struct FilesSheet: View {
    let key: String
    let mac: String?
    let files: ShownFiles
    let start: FilesOpen
    @State private var path: [SentFile] = []
    @State private var preview = FilePreview()
    @State private var pressed: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack(path: $path) {
            List {
                ForEach(files.all?.bundles ?? [], id: \.id) { bundle in
                    Section {
                        ForEach(bundle.files, id: \.file) { look in
                            FileRow(look: look, pressed: pressed == look.file.name) { path.append($0) }
                        }
                    } header: {
                        HStack(alignment: .firstTextBaseline) {
                            Text(bundle.title).lineLimit(3)
                            Spacer(minLength: 12)
                            if bundle.at > 0 { Text(Self.when(Date(ms: bundle.at))).fontWeight(.regular) }
                        }
                        .textCase(nil)
                    }
                }
            }
            .overlay {
                if files.all?.bundles.isEmpty != false {
                    ContentUnavailableView("No files", systemImage: "paperclip", description: Text("It hasn’t shown you any."))
                }
            }
            .navigationTitle("Files")
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } }
            }
            .navigationDestination(for: SentFile.self) { folder in
                FolderPage(folder: folder, pressed: pressed, filter: folder == start.folder ? start.filter : "") { path.append($0) }
            }
        }
        .environment(\.conversationKey, key)
        .environment(\.imageMac, mac)
        .environment(preview)
        .filePreview(preview)
        .onAppear {
            if let folder = start.folder, path.isEmpty { path = [folder] }
        }
        .task {
            // Once the sheet is up, as a tap would find it.
            guard let name = start.pressed else { return }
            try? await Task.sleep(for: .seconds(1))
            pressed = name
        }
    }

    /// The time today, the day before that, as the Mac's list has it.
    private static func when(_ at: Date) -> String {
        Calendar.current.isDateInToday(at) ? at.formatted(date: .omitted, time: .shortened) : at.formatted(.dateTime.month(.abbreviated).day())
    }
}

/// What's in a folder a session showed you, or in one under it: its pictures side by side, then a
/// line each for the rest, under a filter that goes through what's in its folders too, as the Mac's
/// preview has had one since 0.61 (FolderView.tsx; the core's `filter_folder`). One macOS protects
/// says so first, and shows once you say to.
private struct FolderPage: View {
    let pressed: String?
    let into: (SentFile) -> Void
    @State private var folder: SentFile
    @State private var look: FolderLook?
    @State private var why: String?
    @State private var tries = 0
    /// Its pictures that are on the phone, to swipe between.
    @State private var here: [SentFile: URL] = [:]
    @State private var filter: String
    /// All that's under it, asked for once a word is typed, or why its Mac couldn't say.
    @State private var tree: FolderTree?
    @State private var noTree: String?
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac

    init(folder: SentFile, pressed: String?, filter: String = "", into: @escaping (SentFile) -> Void) {
        _folder = State(initialValue: folder)
        _filter = State(initialValue: filter)
        self.pressed = pressed
        self.into = into
    }

    private var online: Bool { store.devices.contains { $0.key == mac && $0.online } }

    var body: some View {
        Group {
            if let look, let protected = look.folder.protected {
                ContentUnavailableView {
                    Label("macOS protects this folder", systemImage: "lock")
                } description: {
                    Text(protected)
                } actions: {
                    Button("Show folder") {
                        self.look = nil
                        folder.asked = true
                    }
                    .buttonStyle(.borderedProminent)
                }
            } else if let look, look.filters {
                listed(look, found: filter.allSatisfy(\.isWhitespace) ? nil : filterFolder(look: look, tree: tree, why: noTree, text: filter))
                    .searchable(text: $filter, placement: .navigationBarDrawer(displayMode: .always), prompt: "Filter this folder")
                    .autocorrectionDisabled()
                    .textInputAutocapitalization(.never)
                    // Once a word is typed, and again once its Mac connects, where it hadn't.
                    .task(id: "\(looksFurther(look: look, text: filter)) \(online)") { await readTree(look) }
            } else if let look {
                listed(look, found: nil)
            } else if let why {
                ContentUnavailableView {
                    Label("Couldn’t show it", systemImage: "exclamationmark.triangle")
                } description: {
                    Text(why)
                } actions: {
                    Button("Try again") { tries += 1 }
                }
            } else {
                ProgressView()
            }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .navigationTitle(folder.name)
        .navigationBarTitleDisplayMode(.inline)
        // Again once its Mac connects, where it hadn't.
        .task(id: "\(folder.asked) \(tries) \(online)") { await read() }
    }

    /// What's in it, or what its filter `found`.
    private func listed(_ look: FolderLook, found: FolderFound?) -> some View {
        let entries = found?.here ?? look.entries
        let pictures = entries.filter { $0.file.kind == .picture && $0.protected == nil }
        let lines = entries.filter { $0.file.kind != .picture || $0.protected != nil }
        return ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                if let nothing = found?.nothing {
                    Text(nothing).font(.subheadline).foregroundStyle(.secondary)
                } else if found == nil {
                    Text(look.folder.what).font(.footnote).foregroundStyle(.secondary)
                }
                if !pictures.isEmpty {
                    LazyVGrid(columns: [GridItem(.adaptive(minimum: 104), spacing: 10, alignment: .top)], alignment: .leading, spacing: 12) {
                        ForEach(pictures, id: \.file) { picture in
                            FileTile(look: picture, pressed: pressed == picture.file.name, marked: found?.words ?? [], between: pictures.compactMap { here[$0.file] }) { here[picture.file] = $0 }
                        }
                    }
                }
                if !lines.isEmpty {
                    LazyVStack(spacing: 0) {
                        ForEach(lines, id: \.file) { line in
                            FileRow(look: line, pressed: pressed == line.file.name, marked: found?.words ?? [], into: into)
                                .padding(.vertical, 8)
                            if line.file != lines.last?.file { Divider().padding(.leading, 52) }
                        }
                    }
                }
                if let further = found?.further, !further.isEmpty {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("In its folders").font(.footnote.weight(.semibold)).foregroundStyle(.secondary).accessibilityAddTraits(.isHeader)
                        LazyVStack(spacing: 0) {
                            ForEach(further, id: \.look.file) { one in
                                FileRow(look: one.look, pressed: pressed == one.look.file.name, marked: found?.words ?? [], way: one.way, into: into)
                                    .padding(.vertical, 8)
                                if one.look.file != further.last?.look.file { Divider().padding(.leading, 52) }
                            }
                        }
                    }
                }
                ForEach(found?.notes ?? [], id: \.self) { note in
                    Text(note).font(.footnote).foregroundStyle(.secondary)
                }
                if look.more, found == nil {
                    Text("It holds more than its Mac lists.").font(.footnote).foregroundStyle(.secondary)
                }
            }
            .padding()
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    /// All that's under it, for its filter, once it goes that far.
    private func readTree(_ look: FolderLook) async {
        guard tree == nil, looksFurther(look: look, text: filter), let key, let conversation = store.conversation(key) else { return }
        noTree = nil
        let folder = folder
        do {
            let said = try await Task.detached { try conversation.folderTree(file: folder) }.value
            if !Task.isCancelled { tree = said }
        } catch {
            if !Task.isCancelled { noTree = words(error) }
        }
    }

    private func read() async {
        guard look == nil, let key, let conversation = store.conversation(key) else { return }
        let folder = folder
        do {
            let said = try await Task.detached { try conversation.folder(file: folder) }.value
            if Task.isCancelled { return }
            look = said
            why = nil
        } catch {
            if !Task.isCancelled { why = words(error) }
        }
    }
}

/// A file or folder on a line of its own: a picture small, or its kind's icon, its name, and what it
/// is. A tap opens it, read from its Mac first, or goes into a folder.
private struct FileRow: View {
    let look: FileLook
    /// A test pressed it (`FilesOpen.pressed`).
    var pressed = false
    /// The words a filter found it by, marked in its name.
    var marked: [String] = []
    /// The folders it's in, for one a filter found further in: only its name is known there, so its
    /// Mac says what it is as it's opened.
    var way: String?
    let into: (SentFile) -> Void
    @State private var opens = FileOpens()
    @State private var looking = false
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button(action: tapped) {
                HStack(spacing: 12) {
                    FileThumb(look: look, known: way == nil).frame(width: 40, height: 40)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(Marked.text(look.file.name, words: marked)).font(.subheadline).lineLimit(1).truncationMode(.middle)
                        Text(way.map { "\($0) · \(look.what)" } ?? look.what).font(.caption).foregroundStyle(.secondary).lineLimit(1).truncationMode(.middle)
                    }
                    Spacer(minLength: 0)
                    FileComing(opens: opens, file: look.file)
                    if look.file.kind == .folder {
                        Image(systemName: "chevron.right").font(.caption.weight(.semibold)).foregroundStyle(.tertiary)
                    }
                }
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(opens.opening || looking)
            .opacity(look.gone ? 0.6 : 1)
            .accessibilityElement(children: .combine)
            .accessibilityHint(look.file.kind == .folder ? "Shows what’s in it" : "Opens it")
            if let why = opens.why {
                Text(why).font(.caption).foregroundStyle(.secondary)
            }
        }
        .opensFile(opens, look: look)
        .onChange(of: pressed) { _, now in if now { tapped() } }
    }

    private func tapped() {
        if look.file.kind == .folder { return into(look.file) }
        guard way != nil else { return opens.tapped(look) }
        looking = true
        opens.why = nil
        Task {
            defer { looking = false }
            guard let conversation = key.flatMap({ store.conversation($0) }) else { return }
            let file = look.file
            do {
                if let now = try await Task.detached(operation: { try conversation.look(file: file) }).value, !now.gone {
                    opens.tapped(now)
                } else {
                    opens.why = "It isn’t there any more."
                }
            } catch {
                opens.why = words(error)
            }
        }
    }
}

/// A picture of a folder's, over its name and size.
private struct FileTile: View {
    let look: FileLook
    var pressed = false
    /// The words a filter found it by, marked in its name.
    var marked: [String] = []
    /// The folder's pictures on the phone, for a swipe from this one to go through.
    let between: [URL]
    /// It's on the phone.
    let came: (URL) -> Void
    @State private var opens = FileOpens()

    var body: some View {
        Button { opens.tapped(look) } label: {
            VStack(alignment: .leading, spacing: 4) {
                FileThumb(look: look, came: came)
                    .frame(maxWidth: .infinity)
                    .frame(height: 104)
                Text(Marked.text(look.file.name, words: marked)).font(.caption2).lineLimit(1).truncationMode(.middle)
                Text(opens.why ?? look.what).font(.caption2).foregroundStyle(.secondary).lineLimit(opens.why == nil ? 1 : 4)
            }
            .contentShape(.rect)
            .overlay(alignment: .top) { FileComing(opens: opens, file: look.file).padding(.top, 40) }
        }
        .buttonStyle(.plain)
        .disabled(opens.opening)
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(.isImage)
        .accessibilityHint("Shows it whole")
        .opensFile(opens, look: look, between: between)
        .onChange(of: pressed) { _, now in if now { opens.tapped(look) } }
    }
}

/// How much of a file on its way has come.
private struct FileComing: View {
    let opens: FileOpens
    let file: SentFile
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key

    var body: some View {
        if opens.opening {
            HStack(spacing: 6) {
                if let come = key.flatMap({ store.sentFiles.come[SentFiles.place(file, of: $0)] }) {
                    Text(come, format: .percent.precision(.fractionLength(0)))
                        .font(.caption2.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                ProgressView().controlSize(.small)
            }
        }
    }
}

/// One file being opened from the sheet: asked about first where macOS protects it, then read.
@MainActor
@Observable
private final class FileOpens {
    var asks: AsksToShow?
    var reading: SentFile?
    var why: String?
    var opening: Bool { reading != nil }

    func tapped(_ look: FileLook) {
        why = nil
        if let protected = look.protected {
            asks = AsksToShow(file: look.file, why: protected) { self.reading = $0 }
        } else {
            reading = look.file
        }
    }
}

private struct OpensFile: ViewModifier {
    @Bindable var opens: FileOpens
    let look: FileLook
    let between: [URL]
    @Environment(Store.self) private var store
    @Environment(FilePreview.self) private var preview
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac

    func body(content: Content) -> some View {
        content
            .asksToShow($opens.asks)
            .task(id: opens.reading) {
                guard let file = opens.reading, let key else { return }
                do {
                    let url = try await store.sentFile(key, file, on: mac, asked: true)
                    guard !Task.isCancelled else { return }
                    preview.open(url, file: file, key: key, store: store, pictures: between)
                } catch {
                    if Task.isCancelled { return }
                    opens.why = words(error)
                }
                opens.reading = nil
            }
    }
}

private extension View {
    /// Opens a file as `opens` is asked to, over the sheet.
    func opensFile(_ opens: FileOpens, look: FileLook, between: [URL] = []) -> some View {
        modifier(OpensFile(opens: opens, look: look, between: between))
    }
}

/// A picture small, or its kind's icon where it isn't one or can't show: one macOS protects (a lock)
/// until you open it, one that's gone, or one too big to read only for this.
struct FileThumb: View {
    let look: FileLook
    /// Its Mac has said when it last changed. One a filter found further in is only a name so far:
    /// its picture could be from before the last change, so it's its icon until it's opened.
    var known = true
    var came: (URL) -> Void = { _ in }
    @State private var image: UIImage?
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac

    /// The biggest picture read only for its thumbnail, as the Mac's.
    private static let most: UInt64 = 12_000_000

    private var shows: Bool { known && look.file.kind == .picture && !look.gone && look.protected == nil && look.size <= Self.most }

    var body: some View {
        let edge = RoundedRectangle(cornerRadius: 8)
        // The picture fills whatever room it's given, without asking for more.
        edge.fill(.quaternary.opacity(0.5))
            .overlay {
                if let image {
                    Image(uiImage: image).resizable().scaledToFill()
                } else {
                    Image(systemName: look.protected == nil ? look.file.kind.symbol : "lock").foregroundStyle(.secondary)
                }
            }
            .clipShape(edge)
            .overlay { if image != nil { edge.strokeBorder(.quaternary) } }
            .accessibilityHidden(true)
            .task(id: look.file) {
                guard shows, let key else { return }
                guard let url = try? await store.sentFile(key, look.file, on: mac, asked: false), !Task.isCancelled else { return }
                image = await store.sentFiles.picture(url, side: SentFiles.small)
                if image != nil { came(url) }
            }
    }
}

extension FileKind {
    var symbol: String {
        switch self {
        case .picture: "photo"
        case .film: "film"
        case .recording: "waveform"
        case .html: "globe"
        case .folder: "folder"
        case .other: "doc"
        }
    }
}
