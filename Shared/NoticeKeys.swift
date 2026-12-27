import Foundation
import Security

/// The keys this phone's Macs seal their notifications with (`PushNotice`), one made for each Mac, by
/// its short id. They're in the Keychain, in an App Group with only the app and the extension that
/// opens notifications, and never leave this phone but for the Mac each is for.
enum NoticeKeys {
    private static let service = "Codealong notifications"

    private static func item(_ mac: String) -> [String: Any]? {
        guard let group = AppGroup.notices.id else { return nil }
        return [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: mac,
            kSecAttrAccessGroup as String: group,
        ]
    }

    /// The key made for a Mac, if one was.
    static func find(_ mac: String) -> Data? {
        guard var query = item(mac) else { return nil }
        query[kSecReturnData as String] = true
        var out: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &out) == errSecSuccess, let key = out as? Data, key.count == 32 else { return nil }
        return key
    }

    /// The key for a Mac, made the first time: none when the Keychain won't keep it.
    static func findOrMake(_ mac: String) -> Data? {
        if let key = find(mac) { return key }
        guard let item = item(mac) else { return nil }
        let key = SymmetricBytes.random(32)
        // One there that doesn't read as a key is of no use to anyone. A locked Keychain, which has
        // nothing to say of what's there, takes nothing away either.
        SecItemDelete(item as CFDictionary)
        // Read behind a locked screen, where notifications come.
        SecItemAdd(item.merging([
            kSecValueData as String: key,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]) { $1 } as CFDictionary, nil)
        return find(mac)
    }

    /// A Mac isn't linked any more: what it still sends says nothing of its sessions.
    static func forget(_ mac: String) {
        if let item = item(mac) { SecItemDelete(item as CFDictionary) }
    }
}

private enum SymmetricBytes {
    static func random(_ count: Int) -> Data {
        var bytes = Data(count: count)
        let status = bytes.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, count, $0.baseAddress!) }
        precondition(status == errSecSuccess, "The system gave no random bytes for a key.")
        return bytes
    }
}
