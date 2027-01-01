import UIKit

/// An image as it goes with a prompt, from the app or the share sheet.
enum ImagePrep {
    /// The longest side an image is sent at: what Claude reads images at, and plenty for a
    /// screenshot's text. Smaller ones go as they are.
    static let longest: CGFloat = 1568

    /// An image as it's sent: JPEG, no bigger than `longest` on its longer side, on white where it
    /// was clear. Nil for bytes that aren't an image.
    static func jpeg(_ data: Data) -> (data: Data, image: UIImage)? {
        guard let image = UIImage(data: data) else { return nil }
        let size = image.size
        let scale = min(1, longest / max(size.width, size.height, 1))
        let target = CGSize(width: (size.width * scale).rounded(), height: (size.height * scale).rounded())
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = true
        let drawn = UIGraphicsImageRenderer(size: target, format: format).image { context in
            UIColor.white.setFill()
            context.fill(CGRect(origin: .zero, size: target))
            image.draw(in: CGRect(origin: .zero, size: target))
        }
        guard let jpeg = drawn.jpegData(compressionQuality: 0.8) else { return nil }
        return (jpeg, drawn)
    }

    /// What shows an attached image over the box it goes with.
    static func thumb(_ image: UIImage) -> UIImage {
        image.preparingThumbnail(of: CGSize(width: 168, height: 168)) ?? image
    }

    /// A prompt with images and files: each on a line of its own before what's written, as the Mac's
    /// box writes them.
    static func prompt(attached: [String], text: String) -> String {
        (attached + [text]).filter { !$0.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty }.joined(separator: "\n")
    }

    /// Where a reference says its Mac keeps the image: `images/<hash>.<ext>`.
    static func path(of reference: String) -> String? {
        guard let open = reference.range(of: "](images/"), reference.hasSuffix(")") else { return nil }
        return String(reference[reference.index(open.lowerBound, offsetBy: 2)..<reference.index(before: reference.endIndex)])
    }
}
