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
    static func find(_ mac: String) -> Data? { read(mac).key }

    /// And whether the Keychain says there's none, which it doesn't while it's locked.
    private static func read(_ mac: String) -> (key: Data?, none: Bool) {
        guard var query = item(mac) else { return (nil, false) }
        query[kSecReturnData as String] = true
        var out: CFTypeRef?
        switch SecItemCopyMatching(query as CFDictionary, &out) {
        case errSecSuccess: return ((out as? Data).flatMap { $0.count == 32 ? $0 : nil }, false)
        case errSecItemNotFound: return (nil, true)
        default: return (nil, false)
        }
    }

    /// The key for a Mac, made the first time, and only where there surely is none: another in its
    /// place would leave unread what that Mac sends until it next connects. None when the Keychain
    /// doesn't say, or won't keep it.
    static func findOrMake(_ mac: String) -> Data? {
        let there = read(mac)
        if let key = there.key { return key }
        guard there.none, let item = item(mac) else { return nil }
        let key = SymmetricBytes.random(32)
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
