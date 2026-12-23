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
    /// It's made only where there surely is none. iOS can start the app in the background (a Focus
    /// coming on) before the phone is first unlocked, when the Keychain keeps everything to
    /// itself: another key made then would unlink the phone from every Mac.
    static func loadOrCreate(fallback dir: URL) throws -> Data {
        let unread = CoreError.Failed(message: "This phone isn't giving Codealong its device key. Unlock it, then open Codealong again.")
        let file = dir.appending(path: "device-key")
        switch find(service, in: nil) {
        case .key(let key):
            // One kept in the file before is in the Keychain now, and nowhere else.
            try? FileManager.default.removeItem(at: file)
            return key
        case .unknown: throw unread
        case .none: break
        }
        do {
            let kept = try Data(contentsOf: file)
            guard kept.count == 32 else { throw unread }
            save(kept)
            if case .key(kept) = find(service, in: nil) { try? FileManager.default.removeItem(at: file) } else { try? keepOutOfBackups(file) }
            return kept
        } catch CocoaError.fileReadNoSuchFile {
            // There's none there either. Any other error doesn't say so.
        }
        var bytes = Data(count: 32)
        let status = bytes.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        precondition(status == errSecSuccess, "The system gave no random bytes for the device key.")
        save(bytes)
        switch find(service, in: nil) {
        case .key(let kept): return kept
        case .unknown: throw unread
        case .none: break
        }
        // No Keychain here. One kept nowhere would link the phone only until the app next starts,
        // and one in a backup could end up on another phone.
        try bytes.write(to: file, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        do {
            try keepOutOfBackups(file)
        } catch {
            try? FileManager.default.removeItem(at: file)
            throw error
        }
        return bytes
    }

    private static func keepOutOfBackups(_ file: URL) throws {
        var file = file
        var here = URLResourceValues()
        here.isExcludedFromBackup = true
        try file.setResourceValues(here)
    }

    // The share sheet connects as this phone too, so it's handed the key, through the group only
    // it shares with the app (`AppGroup.share`). It's never made there.

    private static let sharedService = "Codealong device key, for the share sheet"

    static func share(_ key: Data) {
        guard let group = AppGroup.share.id, shared() != key else { return }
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
        guard let group = AppGroup.share.id, case .key(let key) = find(sharedService, in: group) else { return nil }
        return key
    }

    private enum Found {
        case key(Data)
        /// There's none, or no Keychain here to have one.
        case none
        /// The Keychain didn't say: it's locked, or something went wrong.
        case unknown
    }

    private static func find(_ service: String, in group: String?) -> Found {
        var query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        if let group { query[kSecAttrAccessGroup as String] = group }
        var out: CFTypeRef?
        switch SecItemCopyMatching(query as CFDictionary, &out) {
        case errSecSuccess:
            guard let data = out as? Data, data.count == 32 else { return .unknown }
            return .key(data)
        case errSecItemNotFound, errSecMissingEntitlement: return .none
        default: return .unknown
        }
    }

    private static func save(_ key: Data) {
        let item: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecValueData as String: key,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        SecItemAdd(item as CFDictionary, nil)
    }
}
