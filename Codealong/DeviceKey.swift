import Foundation
import Security

/// This phone's device key: the 32 bytes your Macs know it by. It stays in this phone's Keychain
/// and never syncs, so a new phone is a new device you link again.
enum DeviceKey {
    private static let service = "Codealong device key"

    /// The key, made the first time. Every link depends on it staying the same, so when the
    /// Keychain won't keep it (a build without the keychain entitlement, say) it goes in a file in
    /// `dir` instead, and into the Keychain once it takes it.
    ///
    /// iOS can start the app in the background (a Focus coming on) before the phone is first
    /// unlocked, when the Keychain keeps everything to itself: that's no reason to make another,
    /// which would unlink the phone from every Mac.
    static func loadOrCreate(fallback dir: URL) throws -> Data {
        if let key = read() {
            return key
        }
        guard !lockedAway else { throw CoreError.Failed(message: "This phone has to be unlocked once before Codealong can connect.") }
        let file = dir.appending(path: "device-key")
        if let kept = try? Data(contentsOf: file), kept.count == 32 {
            save(kept)
            if read() == kept {
                try? FileManager.default.removeItem(at: file)
            }
            return kept
        }
        var bytes = Data(count: 32)
        let status = bytes.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        precondition(status == errSecSuccess, "The system gave no random bytes for the device key.")
        save(bytes)
        if read() != bytes {
            try? bytes.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        }
        return bytes
    }

    // The share sheet connects as this phone too, so it's handed the key, through the App Group,
    // which only this app and its extensions can read. It's never made there.

    private static let sharedService = "Codealong device key, for the share sheet"

    static func share(_ key: Data) {
        guard let group = AppGroup.id, shared() != key else { return }
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: sharedService,
            kSecAttrAccessGroup as String: group,
        ]
        SecItemDelete(item as CFDictionary)
        SecItemAdd(item.merging([
            kSecValueData as String: key,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 } as CFDictionary, nil)
    }

    static func shared() -> Data? {
        AppGroup.id.flatMap { find(sharedService, in: $0) }
    }

    private static func read() -> Data? { find(service, in: nil) }

    /// The Keychain has it and won't say, or won't say whether it does.
    private static var lockedAway: Bool {
        let query: [String: Any] = [kSecClass as String: kSecClassGenericPassword, kSecAttrService as String: service, kSecReturnData as String: true]
        return SecItemCopyMatching(query as CFDictionary, nil) == errSecInteractionNotAllowed
    }

    private static func find(_ service: String, in group: String?) -> Data? {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        if let group { query[kSecAttrAccessGroup as String] = group }
        var out: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess, let data = out as? Data, data.count == 32 else {
            return nil
        }
        return data
    }

    private static func save(_ key: Data) {
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecValueData as String: key,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        SecItemDelete(item as CFDictionary)
        SecItemAdd(item as CFDictionary, nil)
    }
}
