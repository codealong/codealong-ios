import SwiftUI

/// Opens the files a page's words link to (`codealong://sent/…`): those an agent handed over or
/// linked, and those it only names, as code or from its folder, once its Mac has said they're there
/// (the core's `find_named`). One at a time, a tap on another in place of the one still coming. A
/// session's page and a bot's each have one.
@MainActor
@Observable
final class FileLinks {
    /// One being read from its Mac to open, by the tap that asked for it, so a second tap or a
    /// cancel never races with an earlier one's end.
    private(set) var opening: (id: UUID, file: SentFile, line: UInt32?)?
    /// One macOS protects, asked about before it's read.
    var asks: AsksToShow?
    let preview = FilePreview()
    /// The files its session showed you, and the sheet that lists them.
    let shown = ShownFiles()
    @ObservationIgnored private var task: Task<Void, Never>?

    /// Reads `file` of the conversation `key` from its Mac, `mac`, and opens it, a text at `line`.
    func open(_ file: SentFile, at line: UInt32? = nil, of key: String, on mac: String?, store: Store) {
        if let opening, opening.file.isSame(file), opening.line == line { return }
        task?.cancel()
        let attempt = UUID()
        opening = (attempt, file, line)
        task = Task {
            defer {
                if opening?.id == attempt { opening = nil }
            }
            var file = file
            // A Mac that can say what it is does first: a folder opens to what's in it, and one macOS
            // protects waits for you to say to show it.
            if !file.asked, let look = await shown.looked(file, store.conversation(key)) {
                guard !Task.isCancelled, opening?.id == attempt else { return }
                // One it only names is written again as the work goes on, so its link opens it as it is
                // now (`SentFile.changed`), a picture it shows too, which stays in its place as it
                // was; one it handed over stays as it was first read.
                if file.shown {
                    file = look.file
                    opening = (attempt, file, line)
                }
                if look.file.kind == .folder {
                    shown.open = FilesOpen(folder: look.file)
                    return
                }
                if let protected = look.protected {
                    asks = AsksToShow(file: file, why: protected) { self.open($0, at: line, of: key, on: mac, store: store) }
                    return
                }
            }
            do {
                let url = try await store.sentFile(key, file, on: mac, asked: true)
                guard !Task.isCancelled, opening?.id == attempt else { return }
                preview.open(url, file: file, at: line, key: key, store: store)
            } catch is CancellationError {
            } catch {
                if !Task.isCancelled && opening?.id == attempt { store.notice = words(error) }
            }
        }
    }

    func cancel() {
        task?.cancel()
        opening = nil
    }
}

/// What `FileLinks` brings up on a page: a file's preview, a folder's sheet, and the question about
/// one macOS protects. What's still coming stops as the page goes.
struct OpensFiles: ViewModifier {
    @Bindable var links: FileLinks
    /// The conversation its files are asked of: its session's key, or its bot's address.
    let key: String
    let mac: String?
    /// The conversation to read what its session showed you of; nil while its Mac can't be asked,
    /// and for a bot's.
    var reads: Conversation?
    /// When it last did anything.
    var moved: Int64 = 0

    func body(content: Content) -> some View {
        content
            .modifier(FilesShown(files: links.shown, asks: $links.asks, key: key, mac: mac, reads: reads, moved: moved))
            .filePreview(links.preview)
            .onDisappear { links.cancel() }
    }
}

/// Shown while a linked file is being read from its Mac to open in Quick Look, with live progress
/// and a button to cancel. Reads `store.sentFiles.come` inside its own body so each 1 MB chunk
/// redraws only the pill rather than the whole conversation.
struct FileDownloadPill: View {
    let file: SentFile
    let key: String
    let cancel: () -> Void
    @Environment(Store.self) private var store

    var body: some View {
        let progress = store.sentFiles.come[SentFiles.place(file, of: key)]
        HStack(spacing: 8) {
            ProgressView().controlSize(.mini)
            Text(file.name)
                .font(.caption.weight(.medium))
                .lineLimit(1)
                .truncationMode(.middle)
            if let progress {
                Text(progress, format: .percent.precision(.fractionLength(0)))
                    .font(.caption2.monospacedDigit())
                    .foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            Button(action: cancel) {
                Image(systemName: "xmark.circle.fill")
                    .foregroundStyle(.secondary)
            }
            .buttonStyle(.plain)
            .accessibilityLabel("Cancel download")
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
        .glassEffect(.regular.interactive(), in: .capsule)
    }
}

private extension SentFile {
    /// Whether it's the same file its words name, whichever version of it.
    func isSame(_ other: SentFile) -> Bool {
        cursor == other.cursor && n == other.n && index == other.index && entry == other.entry && asked == other.asked
    }
}

extension SentLink {
    /// Whether it's `file` that it names.
    func names(_ file: SentFile) -> Bool {
        file.cursor == cursor && file.n == n && file.index == index
    }
}
