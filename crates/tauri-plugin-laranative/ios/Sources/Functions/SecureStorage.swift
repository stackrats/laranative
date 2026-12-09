import Foundation
import Security

extension Functions {
    /// Strings the app keeps secret, such as tokens. Each is a Keychain generic password, under
    /// the service "<bundle id>.laranative" with the key as its account. Android encrypts them with
    /// a Keystore key.
    enum SecureStorage {
        /// `SecureStorage.Set`: key, value (strings). Answers success: true.
        static func set(_ call: FunctionCall) throws {
            let key = try call.required("key")
            guard let value = call.string("value") else { throw FunctionError.invalid("value is required") }

            let data = Data(value.utf8)
            let query = item(key)
            var status = SecItemUpdate(query as CFDictionary, [kSecValueData as String: data] as CFDictionary)
            if status == errSecItemNotFound {
                var added = query
                added[kSecValueData as String] = data
                // Readable once the phone has been unlocked after a restart, so the app can use
                // it in the background, and never moved to another phone by a backup, as on Android.
                added[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
                status = SecItemAdd(added as CFDictionary, nil)
            }
            guard status == errSecSuccess else {
                throw FunctionError("KEYCHAIN_FAILED", "The Keychain couldn't save the value (\(status))")
            }
            call.answer(["success": true])
        }

        /// `SecureStorage.Get`: key. Answers value: the string, or null when there's none.
        static func get(_ call: FunctionCall) throws {
            var query = item(try call.required("key"))
            query[kSecReturnData as String] = true
            query[kSecMatchLimit as String] = kSecMatchLimitOne

            var found: CFTypeRef?
            let status = SecItemCopyMatching(query as CFDictionary, &found)
            if status == errSecItemNotFound {
                call.answer(["value": nil])
                return
            }
            guard status == errSecSuccess, let data = found as? Data else {
                throw FunctionError("KEYCHAIN_FAILED", "The Keychain couldn't read the value (\(status))")
            }
            call.answer(["value": String(decoding: data, as: UTF8.self)])
        }

        /// `SecureStorage.Delete`: key. Answers success: true, whether or not there was a value.
        static func delete(_ call: FunctionCall) throws {
            let status = SecItemDelete(item(try call.required("key")) as CFDictionary)
            guard status == errSecSuccess || status == errSecItemNotFound else {
                throw FunctionError("KEYCHAIN_FAILED", "The Keychain couldn't delete the value (\(status))")
            }
            call.answer(["success": true])
        }

        private static func item(_ key: String) -> [String: Any] {
            [
                kSecClass as String: kSecClassGenericPassword,
                kSecAttrService as String: (Bundle.main.bundleIdentifier ?? "app") + ".laranative",
                kSecAttrAccount as String: key,
            ]
        }
    }
}
