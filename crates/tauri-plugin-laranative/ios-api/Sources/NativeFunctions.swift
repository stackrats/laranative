import Foundation

/// A native function, such as `Dialog.Toast`: what the app calls by name, LaraNative's own and
/// plugins' alike. It answers its call once, now or later, from any thread. One that throws a
/// `FunctionError` answers with it.
public typealias NativeFunction = (FunctionCall) throws -> Void

/// The native functions the app has, by name: LaraNative's own, and its plugins'.
///
/// A name is its first owner's: LaraNative's own come first, then each plugin's, in order of the
/// plugins' names, as on Android. Another owner's registration of a name that's taken is left out,
/// and logged with both, so which one runs never depends on how plugins happened to load.
public enum NativeFunctions {
    /// Who registers LaraNative's own functions: plugins register theirs under their own names.
    public static let laraNative = "LaraNative"

    private static let lock = NSLock()
    private static var functions: [String: (owner: String, function: NativeFunction)] = [:]

    /// Register `function` as `name`, for `owner`: LaraNative, or a plugin, by its name. Whether
    /// it's kept: the owner may register its own name again, but no other may take it.
    @discardableResult
    public static func register(_ name: String, owner: String, _ function: @escaping NativeFunction) -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if let existing = functions[name], existing.owner != owner {
            NSLog(
                "LaraNative: the function %@ is %@'s, so %@'s is left out: they can't both have it", name,
                existing.owner, owner)
            return false
        }
        functions[name] = (owner, function)
        return true
    }

    /// The function `name`, if the app has it.
    public static func named(_ name: String) -> NativeFunction? {
        lock.lock()
        defer { lock.unlock() }
        return functions[name]?.function
    }
}

/// A call to one of the functions: its parameters, as JSONSerialization reads them (numbers are
/// NSNumber, and null is NSNull), and the answer the app waits for, which goes back once.
public final class FunctionCall {
    public let parameters: [String: Any]
    private let resolve: (Any) -> Void
    private let reject: (FunctionError) -> Void
    private let lock = NSLock()
    private var answered = false

    /// A call: the bridge makes them, with where its answer goes, an object or an array.
    public init(parameters: [String: Any], resolve: @escaping (Any) -> Void, reject: @escaping (FunctionError) -> Void) {
        self.parameters = parameters
        self.resolve = resolve
        self.reject = reject
    }

    /// A string parameter: nil when it's missing, null, or not a string.
    public func string(_ key: String) -> String? {
        parameters[key] as? String
    }

    /// A string parameter the function can't do without: missing or empty, the call fails.
    public func required(_ key: String) throws -> String {
        guard let value = string(key), !value.isEmpty else { throw FunctionError.invalid("\(key) is required") }
        return value
    }

    public func bool(_ key: String) -> Bool? {
        parameters[key] as? Bool
    }

    public func number(_ key: String) -> Double? {
        (parameters[key] as? NSNumber)?.doubleValue
    }

    /// Answer with `result`, whose nils go as null.
    public func answer(_ result: [String: Any?] = [:]) {
        guard first() else { return }
        resolve(result.mapValues { $0 ?? NSNull() })
    }

    /// Answer with a list, such as the notifications waiting to show.
    public func answer(list: [Any]) {
        guard first() else { return }
        resolve(list)
    }

    public func fail(_ error: FunctionError) {
        guard first() else { return }
        reject(error)
    }

    /// Whether this is the call's first answer: any after it are dropped.
    private func first() -> Bool {
        lock.lock()
        defer { lock.unlock() }
        if answered { return false }
        answered = true
        return true
    }
}

/// Why a call failed: a code the app can tell apart, such as `UNAVAILABLE`, and what went wrong,
/// which `laranative::Error::Native` carries.
public struct FunctionError: Error {
    public let code: String
    public let message: String

    public init(_ code: String, _ message: String) {
        self.code = code
        self.message = message
    }

    public static func invalid(_ message: String) -> FunctionError {
        FunctionError("INVALID_PARAMETERS", message)
    }

    /// A feature whose Info.plist usage description the app hasn't got, which iOS would end the
    /// app for asking without: `laranative plugin add <plugin>` adds it.
    public static func notInstalled(_ what: String, plugin: String) -> FunctionError {
        FunctionError("NOT_INSTALLED", "\(what) needs the \(plugin) plugin: laranative plugin add \(plugin)")
    }
}

/// Where native events go: the channel Rust listens on, once it does.
public enum EventSink {
    private static let lock = NSLock()
    private static var deliver: ((String, [String: Any]) -> Void)?

    /// Whether Rust listens yet.
    public static var isListening: Bool {
        lock.lock()
        defer { lock.unlock() }
        return deliver != nil
    }

    /// Where events go from now: the bridge's channel to Rust.
    public static func listen(_ deliver: @escaping (String, [String: Any]) -> Void) {
        lock.lock()
        defer { lock.unlock() }
        self.deliver = deliver
    }

    /// Send `event` with `payload`, whose nils go as null, and which goes empty if it isn't JSON.
    public static func send(_ event: String, _ payload: [String: Any?]) {
        lock.lock()
        let deliver = self.deliver
        lock.unlock()
        guard let deliver = deliver else {
            NSLog("LaraNative: no listener for the event %@", event)
            return
        }
        var json: [String: Any] = payload.mapValues { value -> Any in value ?? NSNull() }
        if !JSONSerialization.isValidJSONObject(json) {
            NSLog("LaraNative: the payload of %@ isn't JSON, so it's sent empty", event)
            json = [:]
        }
        deliver(event, json)
    }
}
