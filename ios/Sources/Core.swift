import Foundation
import Security

// The part in Rust: everything is asked in JSON, as crates/core/src/api.rs says.

typealias Json = [String: Any]

/// The answer to something: its name and what it carries.
struct Answer {
    let kind: String
    let value: Any?

    var problem: String? { kind == "problem" ? value as? String ?? "unknown" : nil }

    static func parse(_ text: String?) -> Answer {
        let data = Data((text ?? "\"problem\"").utf8)
        let json = try? JSONSerialization.jsonObject(with: data, options: .fragmentsAllowed)
        if let word = json as? String { return Answer(kind: word, value: nil) }
        guard let (kind, value) = (json as? Json)?.first else { return Answer(kind: "problem", value: nil) }
        return Answer(kind: kind, value: value)
    }
}

enum Core {
    private static let waiting = DispatchQueue(label: "camgrove.ask", attributes: .concurrent)

    static func taken(_ text: UnsafeMutablePointer<CChar>?) -> String? {
        guard let text else { return nil }
        defer { camgrove_free(text) }
        return String(cString: text)
    }

    /// Gives an error, or nothing.
    static func start() -> String? {
        // The core looks at the hours of the guards and of the recordings.
        setenv("TZ", TimeZone.current.identifier, 1)
        let folder = FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        guard let key = key() else { return "the key of the settings" }
        return key.withUnsafeBytes { bytes in
            taken(camgrove_start(folder.path, bytes.bindMemory(to: UInt8.self).baseAddress))
        }
    }

    /// Something to ask: only its name, or with what it needs.
    static func ask(_ name: String, _ with: Any...) async -> Answer {
        let request: Any = with.isEmpty ? name : [name: with.count == 1 ? with[0] : with]
        guard let data = try? JSONSerialization.data(withJSONObject: request, options: .fragmentsAllowed) else {
            return Answer(kind: "problem", value: nil)
        }
        let text = String(decoding: data, as: UTF8.self)
        return await run { Answer.parse(taken(camgrove_ask(text))) }
    }

    /// Does something that waits, away from the screen.
    static func run<T>(_ what: @escaping () -> T) async -> T {
        await withCheckedContinuation { done in waiting.async { done.resume(returning: what()) } }
    }

    /// The key that encrypts the settings, which only this phone has.
    private static func key() -> Data? {
        let mine: [CFString: Any] = [
            kSecClass: kSecClassGenericPassword, kSecAttrService: "camgrove", kSecAttrAccount: "settings",
        ]
        var found: CFTypeRef?
        if SecItemCopyMatching(mine.merging([kSecReturnData: true]) { a, _ in a } as CFDictionary, &found) == errSecSuccess {
            return (found as? Data).flatMap { $0.count == 32 ? $0 : nil }
        }
        var key = Data(count: 32)
        let made = key.withUnsafeMutableBytes { SecRandomCopyBytes(kSecRandomDefault, 32, $0.baseAddress!) }
        let new: [CFString: Any] = [
            kSecValueData: key, kSecAttrAccessible: kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly,
        ]
        guard made == errSecSuccess,
              SecItemAdd(mine.merging(new) { a, _ in a } as CFDictionary, nil) == errSecSuccess else { return nil }
        return key
    }
}

// The words, which are those of the Android app (ios/texts.py).

func t(_ name: String) -> String { NSLocalizedString(name, comment: "") }

func t(_ name: String, _ with: String...) -> String {
    with.enumerated().reduce(t(name)) { text, w in
        text.replacingOccurrences(of: "%\(w.offset + 1)$s", with: w.element)
            .replacingOccurrences(of: "%\(w.offset + 1)$d", with: w.element)
    }
}

/// The name in the files of a word of the core.
func word(_ kind: String, _ name: String) -> String {
    let others = [
        "seen_dog_cat": "animal", "kind_dog_cat": "animal", "problem_account_device": "account", "choice_blackAndWhite": "black",
        "choice_keepOff": "close", "choice_lownoise": "low_noise", "choice_anti-smearing": "no_blur",
    ]
    let key = "\(kind)_\(others["\(kind)_\(name)"] ?? name)"
    let text = t(key)
    return text == key ? name : text
}
