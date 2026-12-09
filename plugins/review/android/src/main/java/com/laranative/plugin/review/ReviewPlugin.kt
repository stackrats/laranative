package com.laranative.plugin.review

import com.google.android.play.core.review.ReviewManagerFactory
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.answerLater

/** `Review.Request`: Google Play's in-app review, which shows if Play thinks it's a good time, and doesn't say. */
class ReviewPlugin : NativePlugin {
    override fun register(plugin: PluginContext) {
        plugin.function("Review.Request") {
            answerLater { reply ->
                plugin.onMain {
                    val activity = plugin.activity
                    val manager = ReviewManagerFactory.create(activity)
                    manager.requestReviewFlow().addOnCompleteListener { asked ->
                        if (asked.isSuccessful) {
                            manager.launchReviewFlow(activity, asked.result).addOnCompleteListener { reply.answer() }
                        } else {
                            reply.answer()
                        }
                    }
                }
            }
        }
    }
}
