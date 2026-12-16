import QuickLook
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
/// either opens it here, read from its Mac, in Quick Look: pictures, films, recordings, PDFs and
/// text, to look at or share. A picture that can't be shown is a line too, which says why and
/// tries again on a tap. A picture a reply shows (`MdBlock.picture`) is one of these alone, under
/// it what the reply calls it (`label`) in place of its name.
struct SentFilesView: View {
    let files: [SentFile]
    let caption: String?
    /// What a picture a reply shows is called there, said under it in place of its file's name.
    var label: String?
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac
    /// How each picture went, by its place among the files; none yet for one on its way.
    @State private var pictures: [UInt32: Picture] = [:]
    /// The one open in Quick Look.
    @State private var opened: URL?
    /// What Quick Look goes between with a swipe: the pictures, or a file of another kind alone.
    /// As it was when it opened, since it loses its place when another picture comes.
    @State private var between: [URL] = []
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
            if let caption, !caption.isEmpty {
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
                SentLine(file: file, said: why(file) == next ? nil : why(file)) { url in
                    if file.kind == .picture { await show(file, at: url) }
                    // Not over another you've opened while it came.
                    if opened == nil { present(url) }
                }
            }
        }
        .quickLookPreview($opened, in: between)
        .onChange(of: opened) { store.sentFiles.open = opened }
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
            if tapped == file.index { present(url) }
        } catch {
            pictures[file.index] = .cant(words(error))
        }
    }

    /// Why a picture is a line.
    private func why(_ file: SentFile) -> String? {
        if case .cant(let why) = pictures[file.index] { why } else { nil }
    }

    private func present(_ url: URL) {
        let shown = files.compactMap { file -> URL? in
            if case .here(let url, _) = pictures[file.index], FileManager.default.fileExists(atPath: url.path) { url } else { nil }
        }
        between = shown.contains(url) ? shown : [url]
        opened = url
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
/// read from there first, with how much has come, and why under it when it can't be.
private struct SentLine: View {
    let file: SentFile
    /// What's said under it until it's tapped: why a picture is a line.
    var said: String?
    /// Shows it, once it's on the phone.
    let open: (URL) async -> Void
    @Environment(Store.self) private var store
    @Environment(\.conversationKey) private var key
    @Environment(\.imageMac) private var mac
    @State private var opening = false
    @State private var why: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Button {
                Task { await tapped() }
            } label: {
                HStack(spacing: 8) {
                    Image(systemName: icon)
                        .foregroundStyle(.secondary)
                        .frame(width: 20)
                    VStack(alignment: .leading, spacing: 1) {
                        Text(file.name).font(.caption.weight(.medium)).truncationMode(.middle)
                        Text(file.folder).font(.caption2).foregroundStyle(.tertiary).truncationMode(.head)
                    }
                    .lineLimit(1)
                    Spacer(minLength: 0)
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
            .accessibilityLabel("\(file.name), in \(file.folder)")
            .accessibilityHint("Opens it")
            if let words = why ?? said, !opening {
                Text(words).font(.caption2).foregroundStyle(.secondary)
            }
        }
    }

    private var icon: String {
        switch file.kind {
        case .picture: "photo"
        case .film: "film"
        case .recording: "waveform"
        case .other: "doc"
        }
    }

    private func tapped() async {
        guard let key else { return }
        opening = true
        defer { opening = false }
        do {
            let url = try await store.sentFile(key, file, on: mac, asked: true)
            why = nil
            await open(url)
        } catch {
            why = words(error)
        }
    }
}
