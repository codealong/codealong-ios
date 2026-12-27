import CryptoKit
import Foundation

/// What a Mac tells this phone in one notification (codealong-peer's `api::Notice`), sealed so that
/// Apple's push service, which carries it, can't read it: JSON under ChaCha20-Poly1305, with the key
/// this phone made for that Mac (`NoticeKeys`). Read here and not by the core, which would add some
/// 20 MB to the extension that opens it.
struct PushNotice: Decodable {
    let title: String
    let body: String
    /// What a tap opens (`Store.open`).
    let link: String
    /// The project of the sessions it's about, for a Focus that narrows Queue to some; none when they're in
    /// several.
    let project: String?

    static func open(_ sealed: String, with key: Data) -> PushNotice? {
        guard let data = Data(base64Encoded: sealed), let box = try? ChaChaPoly.SealedBox(combined: data),
              let text = try? ChaChaPoly.open(box, using: SymmetricKey(data: key)) else { return nil }
        return try? JSONDecoder().decode(PushNotice.self, from: text)
    }
}
