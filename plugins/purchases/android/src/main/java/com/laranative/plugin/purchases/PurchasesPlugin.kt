package com.laranative.plugin.purchases

import com.android.billingclient.api.AcknowledgePurchaseParams
import com.android.billingclient.api.BillingClient
import com.android.billingclient.api.BillingClientStateListener
import com.android.billingclient.api.BillingFlowParams
import com.android.billingclient.api.BillingResult
import com.android.billingclient.api.ConsumeParams
import com.android.billingclient.api.PendingPurchasesParams
import com.android.billingclient.api.ProductDetails
import com.android.billingclient.api.Purchase
import com.android.billingclient.api.PurchasesUpdatedListener
import com.android.billingclient.api.QueryProductDetailsParams
import com.android.billingclient.api.QueryPurchasesParams
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.Reply
import com.laranative.bridge.answerLater
import org.json.JSONArray
import org.json.JSONObject

/**
 * `Purchases.*`: in-app purchases and subscriptions, through Google Play Billing, which is asked on
 * the main thread and answers there. A purchase's token is for the app's server to check with
 * Google Play; then the app finishes it (acknowledged, or consumed), or Play refunds it after three
 * days.
 */
class PurchasesPlugin :
    NativePlugin,
    PurchasesUpdatedListener {
    private lateinit var plugin: PluginContext

    /** The purchase under way, whose answer comes to [onPurchasesUpdated]. */
    @Volatile
    private var buying: Reply? = null

    /** Play Billing, once the app first asks the store something. */
    private val client: BillingClient by lazy {
        BillingClient.newBuilder(plugin.context)
            .setListener(this)
            .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
            .build()
    }

    override fun register(plugin: PluginContext) {
        this.plugin = plugin
        plugin.function("Purchases.Products") { parameters ->
            val list = parameters.optJSONArray("ids")
            val ids = (0 until (list?.length() ?: 0)).map { list!!.optString(it) }
            answerLater { reply -> plugin.onMain { products(reply, ids) } }
        }
        plugin.function("Purchases.Buy") { parameters ->
            answerLater { reply -> plugin.onMain { buy(reply, parameters.optString("id")) } }
        }
        plugin.function("Purchases.Owned") { answerLater { reply -> plugin.onMain { owned(reply) } } }
        plugin.function("Purchases.Finish") { parameters ->
            answerLater { reply ->
                plugin.onMain { finish(reply, parameters.optString("token"), parameters.optBoolean("consumable")) }
            }
        }
    }

    /** Run `then` once the store's connected, or say why it can't be. */
    private fun connected(reply: Reply, then: () -> Unit) {
        if (client.isReady) return then()
        client.startConnection(object : BillingClientStateListener {
            override fun onBillingSetupFinished(result: BillingResult) {
                if (result.responseCode == BillingClient.BillingResponseCode.OK) {
                    then()
                } else {
                    reply.fail("UNAVAILABLE", "Google Play's store isn't available: ${result.debugMessage}")
                }
            }

            override fun onBillingServiceDisconnected() {}
        })
    }

    /** The products with these IDs, one-off and subscriptions alike. */
    private fun details(ids: List<String>, done: (List<ProductDetails>) -> Unit) {
        fun query(type: String, next: (List<ProductDetails>) -> Unit) {
            val products = ids.map {
                QueryProductDetailsParams.Product.newBuilder().setProductId(it).setProductType(type).build()
            }
            client.queryProductDetailsAsync(QueryProductDetailsParams.newBuilder().setProductList(products).build()) {
                    _,
                    found,
                ->
                next(found)
            }
        }
        query(BillingClient.ProductType.INAPP) { once ->
            query(BillingClient.ProductType.SUBS) { subscriptions -> done(once + subscriptions) }
        }
    }

    private fun products(reply: Reply, ids: List<String>) = connected(reply) {
        details(ids) { found ->
            val products = JSONArray()
            found.forEach { product ->
                // A one-off price, or a subscription's first...
                val subscription = product.subscriptionOfferDetails?.firstOrNull()?.pricingPhases?.pricingPhaseList
                val price =
                    product.oneTimePurchaseOfferDetails?.formattedPrice ?: subscription?.firstOrNull()?.formattedPrice
                products.put(
                    JSONObject().put("id", product.productId).put("title", product.name)
                        .put("description", product.description).put("price", price.orEmpty()),
                )
            }
            reply.answer(JSONObject().put("products", products))
        }
    }

    private fun buy(reply: Reply, id: String) = connected(reply) {
        details(listOf(id)) { found ->
            val product =
                found.firstOrNull() ?: return@details reply.fail("NOT_FOUND", "The store has no product `$id`")
            val offered = BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(product)
            product.subscriptionOfferDetails?.firstOrNull()?.offerToken?.let { offered.setOfferToken(it) }
            val flow = BillingFlowParams.newBuilder().setProductDetailsParamsList(listOf(offered.build())).build()
            val activity = plugin.activity
            activity.runOnUiThread {
                buying?.answer(JSONObject().put("purchase", JSONObject.NULL))
                buying = reply
                val launched = client.launchBillingFlow(activity, flow)
                if (launched.responseCode != BillingClient.BillingResponseCode.OK) {
                    buying = null
                    reply.fail("PURCHASE_FAILED", "The store didn't open: ${launched.debugMessage}")
                }
            }
        }
    }

    override fun onPurchasesUpdated(result: BillingResult, purchases: MutableList<Purchase>?) {
        val reply = buying ?: return
        buying = null
        when (result.responseCode) {
            BillingClient.BillingResponseCode.OK ->
                reply.answer(JSONObject().put("purchase", purchases?.firstOrNull()?.let(::json) ?: JSONObject.NULL))

            BillingClient.BillingResponseCode.USER_CANCELED -> reply.answer(
                JSONObject().put("purchase", JSONObject.NULL),
            )

            BillingClient.BillingResponseCode.ITEM_ALREADY_OWNED -> reply.fail("ALREADY_OWNED", "It's bought already")

            else -> reply.fail("PURCHASE_FAILED", "The purchase failed: ${result.debugMessage}")
        }
    }

    private fun owned(reply: Reply) = connected(reply) {
        fun query(type: String, next: (List<Purchase>) -> Unit) {
            client.queryPurchasesAsync(QueryPurchasesParams.newBuilder().setProductType(type).build()) { _, found ->
                next(found)
            }
        }
        query(BillingClient.ProductType.INAPP) { once ->
            query(BillingClient.ProductType.SUBS) { subscriptions ->
                reply.answer(JSONObject().put("purchases", JSONArray((once + subscriptions).map(::json))))
            }
        }
    }

    private fun finish(reply: Reply, token: String, consumable: Boolean) = connected(reply) {
        val done = { result: BillingResult ->
            if (result.responseCode == BillingClient.BillingResponseCode.OK) {
                reply.answer()
            } else {
                reply.fail("PURCHASE_FAILED", "The store didn't take it: ${result.debugMessage}")
            }
        }
        if (consumable) {
            client.consumeAsync(ConsumeParams.newBuilder().setPurchaseToken(token).build()) { result, _ ->
                done(result)
            }
        } else {
            client.acknowledgePurchase(AcknowledgePurchaseParams.newBuilder().setPurchaseToken(token).build()) {
                done(it)
            }
        }
    }

    private fun json(purchase: Purchase) = JSONObject()
        .put("product", purchase.products.firstOrNull().orEmpty())
        .put("id", purchase.orderId.orEmpty())
        .put("token", purchase.purchaseToken)
        .put("state", if (purchase.purchaseState == Purchase.PurchaseState.PURCHASED) "purchased" else "pending")
}
