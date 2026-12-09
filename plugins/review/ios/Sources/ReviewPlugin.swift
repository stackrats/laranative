import Foundation
import LaraNative
import StoreKit
import UIKit

/// `Review.Request`: the App Store's request for a rating, which shows if iOS thinks it's a good
/// time (a few times a year), and doesn't say.
final class ReviewPlugin: NativePlugin {
    func register(_ plugin: PluginContext) {
        plugin.function("Review.Request") { call in
            DispatchQueue.main.async {
                let scene = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
                    .first { $0.activationState == .foregroundActive }
                if let scene = scene { AppStore.requestReview(in: scene) }
                call.answer()
            }
        }
    }
}

@_cdecl("laranative_plugin_review")
public func laranativeReviewPlugin() -> UnsafeMutableRawPointer {
    exportPlugin(ReviewPlugin())
}
