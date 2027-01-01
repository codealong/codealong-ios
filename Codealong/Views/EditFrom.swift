import SwiftUI

/// Edit from here, as the Mac's EditFrom.tsx: a prompt of yours, rewritten, starts a copy of the
/// session that goes on from just before it, on its Mac without a window. The session itself
/// carries on as it was, and the files stay as they are: only the conversation goes back. The
/// images the prompt came with show under its words, and go with the edit unless taken out.
/// From a Mac of 0.58 or later it's Fork from here's, where that asks for the prompt first: at the
/// first message, whose copy starts anew on it (`first`), or one that carries a page's context.
struct EditFromSheet: View {
    let title: String
    /// The Mac its images are kept on.
    let mac: String
    /// "Fork from here", or "Edit from here" for a Mac before 0.58.
    var heading = "Edit from here"
    /// It's the first message: there's nothing before it to copy.
    var first = false
    /// Forks the session from before the prompt, this in its place.
    let fork: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var text: String
    @State private var images: [PromptImage]
    @FocusState private var focused: Bool

    init(title: String, mac: String, prompt: Item, heading: String = "Edit from here", first: Bool = false, fork: @escaping (String) -> Void) {
        self.title = title
        self.mac = mac
        self.heading = heading
        self.first = first
        self.fork = fork
        // Its words as written, the files it came with still in them, and its images apart.
        let edit = promptEdit(text: prompt.text)
        _text = State(initialValue: edit.words)
        _images = State(initialValue: edit.images)
    }

    /// The edit as it goes: the images first, each on a line of its own, as a reply sends them.
    private var full: String {
        ImagePrep.prompt(attached: images.map(\.reference), text: text)
    }

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    TextField("Your message", text: $text, axis: .vertical)
                        .lineLimit(4...14)
                        .focused($focused)
                } header: {
                    Text("Your message")
                } footer: {
                    Text(first ? "This is the first message. Sending starts a new conversation in the same folder and leaves “\(title)” unchanged." : "A copy of “\(title)” goes on from just before this message, with your edit in its place. This session stays as it is, and so do the files: only the conversation goes back.")
                }
                if !images.isEmpty {
                    Section("Images") {
                        ScrollView(.horizontal) {
                            HStack(spacing: 8) {
                                ForEach(images, id: \.reference) { image in
                                    KeptImage(mac: mac, path: image.path, side: 72)
                                        .overlay(alignment: .topTrailing) {
                                            Button {
                                                images.removeAll { $0 == image }
                                            } label: {
                                                Image(systemName: "xmark.circle.fill")
                                                    .symbolRenderingMode(.palette)
                                                    .foregroundStyle(.white, .black.opacity(0.6))
                                            }
                                            .buttonStyle(.plain)
                                            .padding(4)
                                            .accessibilityLabel("Take out \(image.name)")
                                        }
                                }
                            }
                        }
                        .scrollIndicators(.hidden)
                    }
                }
            }
            .navigationTitle(heading)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button("Cancel") { dismiss() }
                }
                ToolbarItem(placement: .confirmationAction) {
                    Button("Fork and send") {
                        fork(full)
                        dismiss()
                    }
                    .disabled(full.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                    .keyboardShortcut(.return, modifiers: .command)
                }
            }
            .onAppear { focused = true }
        }
    }
}

/// Holding a message that can be forked from offers it, as a right-click on one does on the Mac,
/// with Copy beside it: Fork from here (or after its turn) on a reply or a prompt of yours, from a
/// Mac of 0.58 or later (`Item.fork`), or Edit from here on a prompt, from one before. One that
/// can't keeps its text to select.
struct ForkMenu: ViewModifier {
    let item: Item
    /// Fork from here, where the session can be acted on.
    let fork: ((MessageFork) -> Void)?
    /// Edit from here, where it can go back to this prompt on a Mac before 0.58.
    var edit: (() -> Void)?

    func body(content: Content) -> some View {
        if let fork, let at = item.fork {
            content.contextMenu {
                Button(item.kind == .you ? "Copy" : "Copy message", systemImage: "doc.on.doc") { UIPasteboard.general.string = item.text }
                Button(at.label, systemImage: "arrow.triangle.branch") { fork(at) }
                    .disabled(!at.enabled)
            }
        } else if let edit {
            content.contextMenu {
                Button("Copy", systemImage: "doc.on.doc") { UIPasteboard.general.string = item.text }
                Button("Edit from here", systemImage: "arrow.triangle.branch", action: edit)
            }
        } else {
            content
        }
    }
}

/// A message Fork from here asks for the prompt for first (`MessageFork.asks`), shown in its sheet.
struct ForkAsk: Identifiable {
    let item: Item
    let fork: MessageFork
    var id: String { item.id }
    var first: Bool {
        if case .first = fork.at { true } else { false }
    }
}
