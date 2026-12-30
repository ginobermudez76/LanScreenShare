import Foundation
import Security

/// Keychain storage scoped to the shared iOS App Group (`group.com.lanscreenshare`)
/// with `kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly` (ADR-007 § 3.3).
public final class IosAppGroupKeychain {
    public static let defaultAppGroupId = "group.com.lanscreenshare"
    public static let defaultService = "com.lanscreenshare.identity"

    public let appGroupId: String
    public let service: String

    public init(
        appGroupId: String = IosAppGroupKeychain.defaultAppGroupId,
        service: String = IosAppGroupKeychain.defaultService
    ) {
        self.appGroupId = appGroupId
        self.service = service
    }

    public func buildBaseQuery(account: String) -> [String: Any] {
        return [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
            kSecAttrAccessGroup as String: appGroupId,
            kSecAttrAccessible as String: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
    }

    public func saveSecret(_ data: Data, account: String) -> OSStatus {
        var deleteQuery = buildBaseQuery(account: account)
        deleteQuery.removeValue(forKey: kSecAttrAccessible as String)
        SecItemDelete(deleteQuery as CFDictionary)

        var addQuery = buildBaseQuery(account: account)
        addQuery[kSecValueData as String] = data
        return SecItemAdd(addQuery as CFDictionary, nil)
    }

    public func loadSecret(account: String) -> Data? {
        var query = buildBaseQuery(account: account)
        query.removeValue(forKey: kSecAttrAccessible as String)
        query[kSecReturnData as String] = kCFBooleanTrue
        query[kSecMatchLimit as String] = kSecMatchLimitOne

        var result: AnyObject?
        let status = SecItemCopyMatching(query as CFDictionary, &result)
        guard status == errSecSuccess else {
            return nil
        }
        return result as? Data
    }
}
