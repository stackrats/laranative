import Foundation
import LaraNative
import StoreKit

/// `Purchases.*`: in-app purchases and subscriptions, with StoreKit 2. A purchase's token is its
/// signed transaction (a JWS), for the app's server to check with the App Store; then the app
/// finishes it.
final class PurchasesPlugin: NativePlugin {
    private static let purchasesUpdated = "LaraNative\\Purchases\\Updated"

    /// Observes out-of-band StoreKit 2 transaction updates (Ask to Buy approvals, renewals,
    /// interrupted purchases, promo offers) for the lifetime of the plugin.
    private var updates: Task<Void, Never>?

    deinit {
        updates?.cancel()
    }

    func register(_ plugin: PluginContext) {
        updates?.cancel()
        updates = Task.detached(priority: .background) {
            for await update in Transaction.updates {
                guard case .verified(let transaction) = update else {
                    NSLog("LaraNative: ignoring unverified StoreKit transaction update")
                    continue
                }
                EventSink.send(
                    Self.purchasesUpdated,
                    ["purchases": [Self.json(transaction, token: update.jwsRepresentation)]])
            }
        }

        plugin.function("Purchases.Products") { call in
            let ids = (call.parameters["ids"] as? [String] ?? [])
                .map { $0.trimmingCharacters(in: .whitespacesAndNewlines) }
                .filter { !$0.isEmpty }
            if ids.isEmpty {
                call.answer(["products": [Any]()])
                return
            }
            self.store(call) {
                let products = try await Product.products(for: ids)
                call.answer(["products": products.map(Self.json)])
            }
        }
        plugin.function("Purchases.Buy") { call in
            let id = (call.string("id") ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            guard !id.isEmpty else {
                call.fail(FunctionError.invalid("id is required"))
                return
            }
            self.store(call) { try await self.buy(call, id) }
        }
        plugin.function("Purchases.Owned") { call in
            self.store(call) {
                var owned: [[String: Any]] = []
                for await entitlement in Transaction.currentEntitlements {
                    if case .verified(let transaction) = entitlement {
                        owned.append(Self.json(transaction, token: entitlement.jwsRepresentation))
                    }
                }
                call.answer(["purchases": owned])
            }
        }
        plugin.function("Purchases.Finish") { call in
            let id = (call.string("id") ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            guard !id.isEmpty else {
                call.fail(FunctionError.invalid("id is required"))
                return
            }
            self.store(call) {
                var matched = false
                var unverified = false
                for await unfinished in Transaction.unfinished {
                    switch unfinished {
                    case .verified(let transaction):
                        if String(transaction.id) == id {
                            await transaction.finish()
                            matched = true
                        }
                    case .unverified(let transaction, _):
                        if String(transaction.id) == id {
                            unverified = true
                        }
                    }
                }
                if matched {
                    call.answer()
                } else if unverified {
                    call.fail(FunctionError("PURCHASE_FAILED", "The App Store couldn't verify transaction `\(id)`"))
                } else {
                    call.fail(FunctionError("NOT_FOUND", "There's no unfinished transaction `\(id)`"))
                }
            }
        }
    }

    /// Ask the App Store, in a task of its own: what fails answers `PURCHASE_FAILED`.
    private func store(_ call: FunctionCall, _ work: @escaping () async throws -> Void) {
        Task {
            do {
                try await work()
            } catch {
                call.fail(FunctionError("PURCHASE_FAILED", "The App Store failed: \(error.localizedDescription)"))
            }
        }
    }

    private func buy(_ call: FunctionCall, _ id: String) async throws {
        guard let product = try await Product.products(for: [id]).first else {
            call.fail(FunctionError("NOT_FOUND", "The store has no product `\(id)`"))
            return
        }
        switch try await product.purchase() {
        case .success(let verification):
            guard case .verified(let transaction) = verification else {
                call.fail(FunctionError("PURCHASE_FAILED", "The App Store couldn't verify the purchase"))
                return
            }
            call.answer(["purchase": Self.json(transaction, token: verification.jwsRepresentation)])
        case .pending:
            // Waiting on the owner, such as Ask to Buy: it comes with what's owned once it's done...
            call.answer(["purchase": ["product": id, "id": "", "token": "", "state": "pending"]])
        case .userCancelled:
            call.answer(["purchase": NSNull()])
        @unknown default:
            call.answer(["purchase": NSNull()])
        }
    }

    private static func json(_ product: Product) -> [String: Any] {
        ["id": product.id, "title": product.displayName, "description": product.description, "price": product.displayPrice]
    }

    private static func json(_ transaction: Transaction, token: String) -> [String: Any] {
        ["product": transaction.productID, "id": String(transaction.id), "token": token, "state": "purchased"]
    }
}

@_cdecl("laranative_plugin_purchases")
public func laranativePurchasesPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(PurchasesPlugin())
}
