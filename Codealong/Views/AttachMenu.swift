import SwiftUI
import UIKit

/// The + beside a box: photos from your library, or one taken now with the camera (`View.camera`),
/// where the phone has one. Without a camera it opens the library at once.
struct AttachMenu<Mark: View>: View {
    let library: () -> Void
    let camera: () -> Void
    @ViewBuilder let mark: Mark

    var body: some View {
        if UIImagePickerController.isSourceTypeAvailable(.camera) {
            Menu {
                Button("Take Photo", systemImage: "camera") {
                    // The keyboard would stay up over the camera, with its buttons behind it.
                    UIApplication.shared.sendAction(#selector(UIResponder.resignFirstResponder), to: nil, from: nil, for: nil)
                    camera()
                }
                Button("Photo Library", systemImage: "photo.on.rectangle", action: library)
            } label: {
                mark
            }
            .buttonStyle(.plain)
        } else {
            Button(action: library) { mark }.buttonStyle(.plain)
        }
    }
}

extension View {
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
