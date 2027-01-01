import ImageIO
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// What the + beside a box picks from, while its picker is up.
enum AttachFrom {
    case library, files
}

/// The + beside a box: photos from your library, one taken now with the camera (`View.camera`), where
/// the phone has one, or files, each from its own picker (`View.attachPickers`).
struct AttachMenu<Mark: View>: View {
    let pick: (AttachFrom) -> Void
    let camera: () -> Void
    @ViewBuilder let mark: Mark

    var body: some View {
        Menu {
            if UIImagePickerController.isSourceTypeAvailable(.camera) {
                Button("Take Photo", systemImage: "camera") {
                    // The keyboard would stay up over the camera, with its buttons behind it.
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                    camera()
                }
            }
            Button("Photo Library", systemImage: "photo.on.rectangle") { pick(.library) }
            Button("Choose Files", systemImage: "folder") { pick(.files) }
        } label: {
            mark
        }
        .buttonStyle(.plain)
    }
}

/// Something picked to go with what you write, before it's read, which can take a while: a file in
/// iCloud Drive that isn't on the phone comes down first.
struct PickedItem: Sendable {
    /// A file's name; none for a photo.
    let name: String?
    let read: @Sendable () async throws -> Picked
}

/// The same as it was read.
enum Picked: Sendable {
    /// A picture, which goes as `ImagePrep` makes it.
    case picture(Data)
    /// Any other file, which goes as it is, under its name.
    case file(String, Data)

    /// A file picked, read away from the screen. Throws why it can't go: a folder, or one too big.
    static func read(_ url: URL) async throws -> Picked {
        try await Task.detached {
            let opened = url.startAccessingSecurityScopedResource()
            defer { if opened { url.stopAccessingSecurityScopedResource() } }
            var unread: NSError?
            var read: Result<Picked, any Error>?
            NSFileCoordinator().coordinate(readingItemAt: url, error: &unread) { at in
                read = Result { try Picked(at, name: url.lastPathComponent) }
            }
            if let unread { throw unread }
            guard let read else { throw CoreError.Failed(message: "“\(url.lastPathComponent)” couldn’t be read.") }
            return try read.get()
        }.value
    }

    private init(_ url: URL, name: String) throws {
        let about = try url.resourceValues(forKeys: [.contentTypeKey, .fileSizeKey, .isDirectoryKey])
        if about.isDirectory == true {
            throw CoreError.Failed(message: "“\(name)” is a folder, and only files go with what you write.")
        }
        // A picture goes as a photo does, however big. What holds several (an animation, a scan of
        // some pages) would keep only its first, so it goes as it is.
        if about.contentType?.conforms(to: .image) == true, let source = CGImageSourceCreateWithURL(url as CFURL, nil), CGImageSourceGetCount(source) == 1 {
            self = .picture(try Data(contentsOf: url))
            return
        }
        if let why = fileTooBig(name: name, bytes: UInt64(about.fileSize ?? 0)) { throw CoreError.Failed(message: why) }
        // As a copy of the phone's own that's read as it goes, rather than held whole in memory: many
        // can be picked, and a start holds them till it goes. Its name can go at once, its bytes with it.
        let copy = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.copyItem(at: url, to: copy)
        defer { try? FileManager.default.removeItem(at: copy) }
        self = .file(name, try Data(contentsOf: copy, options: .alwaysMapped))
    }
}

extension View {
    /// The pickers the + opens (`from`): photos from your library, or files. `took` has what was
    /// picked, in order, still to be read; `failed`, why none could be.
    func attachPickers(_ from: Binding<AttachFrom?>, took: @escaping ([PickedItem]) -> Void, failed: @escaping (String) -> Void) -> some View {
        modifier(AttachPickers(from: from, took: took, failed: failed))
    }

    /// The camera, for one photo, whose file's bytes `took` has. On what stays as the keyboard
    /// goes: a menu in a box that folds then would take the camera with it.
    func camera(_ taking: Binding<Bool>, took: @escaping (Data) -> Void) -> some View {
        fullScreenCover(isPresented: taking) {
            Camera { data in
                taking.wrappedValue = false
                if let data { took(data) }
            }
            .ignoresSafeArea()
        }
    }
}

private struct AttachPickers: ViewModifier {
    @Binding var from: AttachFrom?
    let took: ([PickedItem]) -> Void
    let failed: (String) -> Void
    @State private var photos: [PhotosPickerItem] = []

    func body(content: Content) -> some View {
        content
            .photosPicker(isPresented: up(.library), selection: $photos, maxSelectionCount: 6, matching: .images)
            .onChange(of: photos) { _, items in
                guard !items.isEmpty else { return }
                photos = []
                took(items.map { item in
                    PickedItem(name: nil) {
                        guard let data = try? await item.loadTransferable(type: Data.self) else { throw CoreError.Failed(message: "That photo couldn’t be read from your library.") }
                        return .picture(data)
                    }
                })
            }
            .fileImporter(isPresented: up(.files), allowedContentTypes: [.item], allowsMultipleSelection: true) { chosen in
                switch chosen {
                case .success(let urls): took(urls.map { url in PickedItem(name: url.lastPathComponent) { try await Picked.read(url) } })
                case .failure(let error): failed(words(error))
                }
            }
    }

    private func up(_ picker: AttachFrom) -> Binding<Bool> {
        Binding(get: { from == picker }, set: { if !$0, from == picker { from = nil } })
    }
}

/// iOS's own camera, for one photo; nothing when it's cancelled.
private struct Camera: UIViewControllerRepresentable {
    let done: (Data?) -> Void

    func makeUIViewController(context: Context) -> UIImagePickerController {
        let camera = UIImagePickerController()
        camera.sourceType = .camera
        camera.delegate = context.coordinator
        return camera
    }

    func updateUIViewController(_ camera: UIImagePickerController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(done: done) }

    final class Coordinator: NSObject, UIImagePickerControllerDelegate, UINavigationControllerDelegate {
        let done: (Data?) -> Void

        init(done: @escaping (Data?) -> Void) { self.done = done }

        func imagePickerController(_ picker: UIImagePickerController, didFinishPickingMediaWithInfo info: [UIImagePickerController.InfoKey: Any]) {
            done((info[.originalImage] as? UIImage)?.jpegData(compressionQuality: 0.9))
        }

        func imagePickerControllerDidCancel(_ picker: UIImagePickerController) { done(nil) }
    }
}
