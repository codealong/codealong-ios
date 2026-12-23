import SwiftUI

extension EnvironmentValues {
    /// The session whose conversation this is: its Mac has the files it handed you, and the whole
    /// of an output it cut for the page.
    @Entry var conversationKey: String?
    /// The item whose output `PRESS=output` shows whole (scripts/run.sh), with what it's folded in.
    @Entry var pressedOutput: String?
}

/// The files a call handed you (Claude Code's SendUserFile), under its line, with what the agent
/// said of them, as the Mac's conversation shows them (SentFiles.tsx): a picture in place over its
/// name, two to a row when there are several, and any other file by its name and folder. A tap on
/// either opens it here, read from its Mac: HTML pages, pictures, films, recordings, PDFs and
/// text, to look at or share. A picture that can't be shown is a line too, which says why and
/// tries again on a tap. A picture a reply shows (`MdBlock.picture`) is one of these alone, under
/// it what the reply calls it (`label`) in place of its name.
///
/// Where its Mac says what its sessions' files are (from 0.60), a folder says what it holds and opens
/// to it (`FilesSheet`), and a file macOS protects opens once you say to show it.
struct SentFilesView: View {
    let files: [SentFile]
    let caption: String?
    /// They stand in the place of the call's own line (`Item.presents`), headed by what was said of
    /// them, or how many there are.
    var headed = false
    /// What a picture a reply shows is called there, said under it in place of its file's name.
    var label: String?
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac
    @Environment(ShownFiles.self) private var shownFiles: ShownFiles?
    /// How each picture went, by its place among the files; none yet for one on its way.
    @State private var pictures: [UInt32: Picture] = [:]
    @State private var preview = FilePreview()
    /// The picture tapped last, whose file can have to be read again before it opens.
    @State private var tapped: UInt32?

    private enum Picture {
        case here(URL, UIImage)
        case cant(String)
    }

    private var online: Bool { store.devices.contains { $0.key == mac && $0.online } }

    var body: some View {
        let shown = files.filter { $0.kind == .picture && why($0) == nil }
        let lines = files.filter { $0.kind != .picture || why($0) != nil }
        VStack(alignment: .leading, spacing: 8) {
            if headed {
                HStack(alignment: .firstTextBaseline, spacing: 6) {
                    Image(systemName: "paperclip").foregroundStyle(.secondary)
                    Text(caption.flatMap { $0.isEmpty ? nil : $0 } ?? (files.count == 1 ? "1 file" : "\(files.count) files"))
                        .frame(maxWidth: .infinity, alignment: .leading)
                    // All it showed you, this among them.
                    if files.count > 1, let shownFiles, shownFiles.all != nil {
                        Button("All files") { shownFiles.open = FilesOpen() }
                    }
                }
                .font(.caption)
            } else if let caption, !caption.isEmpty {
                Text(caption).font(.caption)
            }
            if shown.count == 1, let file = shown.first {
                picture(file, alone: true)
            } else if !shown.isEmpty {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 130), spacing: 8, alignment: .top)], alignment: .leading, spacing: 8) {
                    ForEach(shown, id: \.index) { picture($0, alone: false) }
                }
            }
            ForEach(Array(lines.enumerated()), id: \.element.index) { i, file in
                // Said once for several that can't be for one reason: a Mac that's away, say.
                let next = lines.indices.contains(i + 1) ? why(lines[i + 1]) : nil
                SentLine(file: file, said: why(file) == next ? nil : why(file)) { url, file in
                    if file.kind == .picture { await show(file, at: url) }
                    // Not over another you've opened while it came.
                    present(url, file)
                }
            }
        }
        .filePreview(preview)
        // Again once its Mac connects: until then only what was read before shows.
        .task(id: "\(key ?? "") \(files.first.map { "\($0.cursor) \($0.n)" } ?? "") \(files.map { String($0.index) }.joined(separator: ",")) \(online)") { await load() }
    }

    private func picture(_ file: SentFile, alone: Bool) -> some View {
        var image: UIImage?
        if case .here(_, let drawn) = pictures[file.index] { image = drawn }
        return SentPicture(name: label ?? file.name, image: image, alone: alone) {
            Task { await open(file) }
        }
    }

    /// Opens a picture that's shown, read again first if its file has been let go of since.
    private func open(_ file: SentFile) async {
        guard let key else { return }
        tapped = file.index
        do {
            let url = try await store.sentFile(key, file, on: mac, asked: true)
            await show(file, at: url)
            if tapped == file.index { present(url, file) }
        } catch {
            pictures[file.index] = .cant(words(error))
        }
    }

    /// Why a picture is a line.
    private func why(_ file: SentFile) -> String? {
        if case .cant(let why) = pictures[file.index] { why } else { nil }
    }

    private func present(_ url: URL, _ file: SentFile) {
        guard let key else { return }
        let shown = files.compactMap { file -> URL? in
            if case .here(let url, _) = pictures[file.index], FileManager.default.fileExists(atPath: url.path) { url } else { nil }
        }
        preview.open(url, file: file, key: key, store: store, pictures: shown)
    }

    private func load() async {
        guard let key else { return }
        for file in files where file.kind == .picture {
            if Task.isCancelled { return }
            if case .here = pictures[file.index] { continue }
            do {
                await show(file, at: try await store.sentFile(key, file, on: mac, asked: false))
            } catch let big as SentFiles.TooBig {
                pictures[file.index] = .cant("\(ByteCountFormatStyle(style: .file).format(Int64(clamping: big.size))): tap to show it.")
            } catch {
                // Left, or begun again: that's no word on the picture.
                if Task.isCancelled { return }
                pictures[file.index] = .cant(words(error))
            }
        }
    }

    private func show(_ file: SentFile, at url: URL) async {
        let alone = files.count { $0.kind == .picture } == 1
        // Quick Look may have a way to show what can't be drawn in place.
        pictures[file.index] = if let image = await store.sentFiles.picture(url, side: alone ? ImageCache.shown : SentFiles.small) { .here(url, image) } else { .cant("It can’t be shown here: tap to open it.") }
    }
}

/// A picture an agent handed you, over its name, once it's read.
private struct SentPicture: View {
    let name: String
    let image: UIImage?
    /// The only one: as wide as the conversation where it's that big, rather than half of it.
    let alone: Bool
    let open: () -> Void
    @Environment(\.displayScale) private var scale

    var body: some View {
        Button(action: open) {
            VStack(alignment: .leading, spacing: 4) {
                picture
                Text(name)
                    .font(.caption2)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
                    .truncationMode(.middle)
            }
            .contentShape(.rect)
        }
        .buttonStyle(.plain)
        .disabled(image == nil)
        .accessibilityLabel(image == nil ? "\(name), loading" : name)
        .accessibilityAddTraits(.isImage)
        .accessibilityHint("Shows it whole")
    }

    @ViewBuilder
    private var picture: some View {
        let edge = RoundedRectangle(cornerRadius: 10)
        if let image {
            let drawn = Image(uiImage: image).resizable().scaledToFit()
            if alone {
                // No bigger than it's drawn at on a Mac's screen, so a small one isn't blown up.
                drawn
                    .clipShape(edge)
                    .overlay { edge.strokeBorder(.quaternary) }
                    .frame(maxWidth: max(44, image.size.width / min(scale, 2)), maxHeight: 360, alignment: .leading)
            } else {
                drawn
                    .frame(maxWidth: .infinity)
                    .frame(height: 140)
                    .background(.background.secondary)
                    .clipShape(edge)
                    .overlay { edge.strokeBorder(.quaternary) }
            }
        } else {
            edge
                .fill(.background.secondary)
                .frame(maxWidth: .infinity)
                .frame(height: alone ? 200 : 140)
                .overlay { ProgressView() }
        }
    }
}

/// A file an agent handed you as a line, its name and the folder it's in on its Mac, that opens it:
/// read from there first, with how much has come, and why under it when it can't be. A folder says
/// what it holds and opens to it.
private struct SentLine: View {
    let file: SentFile
    /// What's said under it until it's tapped: why a picture is a line.
    var said: String?
    /// Shows it, once it's on the phone: the file as it was asked for, which a page's own files are
    /// asked for by too (`SentFile.asked`).
    let open: (URL, SentFile) async -> Void
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac
    @Environment(ShownFiles.self) private var shownFiles: ShownFiles?
    @State private var opening = false
    @State private var why: String?
    /// It's asked about first: macOS protects it on its Mac.
    @State private var asks: AsksToShow?

    /// What its Mac says it is, once it has.
    private var look: FileLook? { shownFiles?.look(file) }
    private var kind: FileKind { look?.file.kind ?? file.kind }

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                Task { await tapped() }
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: look?.protected == nil ? kind.symbol : "lock")
                        .foregroundStyle(.secondary)
                        .frame(width: 20)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(file.name).font(.caption.weight(.medium)).truncationMode(.middle)
                        // What a folder holds says more than where it is.
                        if kind == .folder, let look {
                            Text(look.what).font(.caption2).foregroundStyle(.secondary)
                        } else {
                            Text(file.folder).font(.caption2).foregroundStyle(.tertiary).truncationMode(.head)
                        }
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
                    if kind == .folder, let look {
                        ForEach(look.peek, id: \.self) { picture in
                            // Its size isn't said until it's listed, so it's read as any picture is.
                            FileThumb(look: FileLook(file: picture, what: "", size: 0, gone: false, protected: nil, peek: []))
                                .frame(width: 28, height: 28)
                        }
                        Image(systemName: "chevron.right").font(.caption2.weight(.semibold)).foregroundStyle(.tertiary)
                    }
                    if opening {
                        if let come = key.flatMap({ store.sentFiles.come[SentFiles.place(file, of: $0)] }) {
                            Text(come, format: .percent.precision(.fractionLength(0)))
                                .font(.caption2.monospacedDigit())
                                .foregroundStyle(.secondary)
                        }
                        ProgressView().controlSize(.mini)
                    }
                }
                .padding(.horizontal, 10)
                .padding(.vertical, 8)
                .background(.background.secondary, in: .rect(cornerRadius: 10))
                .contentShape(.rect)
            }
            .buttonStyle(.plain)
            .disabled(opening || key == nil)
            .accessibilityLabel(kind == .folder ? "\(file.name), folder\(look.map { ", " + $0.what } ?? "")" : "\(file.name), in \(file.folder)")
            .accessibilityHint(kind == .folder ? "Shows what’s in it" : "Opens it")
            // Its Mac's own word for one macOS protects is that it opens only there; a folder's line
            // says it already.
            if let words = why ?? (look?.protected == nil ? said : kind == .folder ? nil : "macOS protects it: tap to show it."), !opening {
                Text(words).font(.caption2).foregroundStyle(.secondary)
            }
        }
        .asksToShow($asks)
    }

    private func tapped() async {
        guard let key else { return }
        opening = true
        defer { opening = false }
        // Asked of its Mac where it hasn't said yet, so a folder never reads as a file that failed.
        let look = await shownFiles?.looked(file, store.conversation(key))
        if look?.file.kind == .folder {
            shownFiles?.open = FilesOpen(folder: look?.file)
            return
        }
        if let protected = look?.protected {
            asks = AsksToShow(file: file, why: protected) { file in Task { await read(file) } }
            return
        }
        await read(file)
    }

    private func read(_ file: SentFile) async {
        guard let key else { return }
        opening = true
        defer { opening = false }
        do {
            let url = try await store.sentFile(key, file, on: mac, asked: true)
            why = nil
            await open(url, file)
        } catch {
            why = words(error)
        }
    }
}
