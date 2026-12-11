package com.laranative.plugin.purchases

import android.os.Handler
import android.os.Looper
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
import com.laranative.bridge.EventSink
import com.laranative.bridge.NativeError
import com.laranative.bridge.NativePlugin
import com.laranative.bridge.PluginContext
import com.laranative.bridge.Reply
import com.laranative.bridge.answerLater
import org.json.JSONArray
import org.json.JSONObject

private const val PURCHASES_UPDATED = "LaraNative\\Purchases\\Updated"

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
    private val main = Handler(Looper.getMainLooper())

    /** The purchase under way, whose answer comes to [onPurchasesUpdated]. Main thread only. */
    private var buying: Reply? = null

    /** Play Billing, created lazily and ended when the activity goes. Main thread only. */
    private var billingClient: BillingClient? = null
    private var connecting = false
    private val waiters = mutableListOf<Pair<Reply, (BillingClient) -> Unit>>()

    private fun billing(): BillingClient = billingClient ?: BillingClient.newBuilder(plugin.context)
        .setListener(this)
        .enablePendingPurchases(PendingPurchasesParams.newBuilder().enableOneTimeProducts().build())
        .enableAutoServiceReconnection()
        .build()
        .also { billingClient = it }

    override fun register(plugin: PluginContext) {
        this.plugin = plugin
        plugin.function("Purchases.Products") { parameters ->
            val list = parameters.optJSONArray("ids")
            val ids = (0 until (list?.length() ?: 0))
                .map { list!!.optString(it).trim() }
                .filter { it.isNotEmpty() }
                .distinct()
            if (ids.isEmpty()) return@function JSONObject().put("products", JSONArray())
            answerLater { reply -> plugin.onMain { products(reply, ids) } }
        }
        plugin.function("Purchases.Buy") { parameters ->
            val id = parameters.optString("id").trim()
            if (id.isEmpty()) throw NativeError.invalid("id is required")
            answerLater { reply -> plugin.onMain { buy(reply, id) } }
        }
        plugin.function("Purchases.Owned") { answerLater { reply -> plugin.onMain { owned(reply) } } }
        plugin.function("Purchases.Finish") { parameters ->
            val token = parameters.optString("token").trim()
            if (token.isEmpty()) throw NativeError.invalid("token is required")
            val consumable = parameters.optBoolean("consumable")
            answerLater { reply -> plugin.onMain { finish(reply, token, consumable) } }
        }
    }

    override fun onActivityEnded() {
        main.post {
            buying?.answer(JSONObject().put("purchase", JSONObject.NULL))
            buying = null
            val pending = waiters.toList()
            waiters.clear()
            connecting = false
            pending.forEach { (waiter, _) -> waiter.fail("UNAVAILABLE", "The store closed with the screen") }
            billingClient?.endConnection()
            billingClient = null
        }
    }

    /** Run `then` once the store's connected, queueing concurrent callers until setup finishes. */
    private fun connected(reply: Reply, then: (BillingClient) -> Unit) {
        val client = billing()
        if (client.isReady) {
            then(client)
            return
        }
        waiters.add(reply to then)
        if (connecting) return
        connecting = true
        try {
            client.startConnection(object : BillingClientStateListener {
                override fun onBillingSetupFinished(result: BillingResult) {
                    main.post {
                        if (billingClient !== client) return@post
                        connecting = false
                        val pending = waiters.toList()
                        waiters.clear()
                        if (result.responseCode == BillingClient.BillingResponseCode.OK) {
                            pending.forEach { (_, action) -> action(client) }
                        } else {
                            val message = "Google Play's store isn't available: ${result.debugMessage}"
                            pending.forEach { (waiter, _) -> waiter.fail("UNAVAILABLE", message) }
                        }
                    }
                }

                override fun onBillingServiceDisconnected() {
                    main.post {
                        if (billingClient !== client) return@post
                        connecting = false
                    }
                }
            })
        } catch (error: Exception) {
            connecting = false
            val pending = waiters.toList()
            waiters.clear()
            pending.forEach { (waiter, _) ->
                waiter.fail("UNAVAILABLE", "Google Play's store isn't available: ${error.message}")
            }
        }
    }

    /** The products with these IDs, one-off and subscriptions alike. */
    private fun details(client: BillingClient, reply: Reply, ids: List<String>, done: (List<ProductDetails>) -> Unit) {
        fun query(type: String, next: (List<ProductDetails>) -> Unit) {
            val products = ids.map {
                QueryProductDetailsParams.Product.newBuilder().setProductId(it).setProductType(type).build()
            }
            client.queryProductDetailsAsync(QueryProductDetailsParams.newBuilder().setProductList(products).build()) {
                    result,
                    found,
                ->
                if (result.responseCode != BillingClient.BillingResponseCode.OK) {
                    reply.fail("UNAVAILABLE", "Google Play couldn't load products: ${result.debugMessage}")
                } else {
                    next(found.productDetailsList)
                }
            }
        }
        query(BillingClient.ProductType.INAPP) { once ->
            query(BillingClient.ProductType.SUBS) { subscriptions -> done(once + subscriptions) }
        }
    }

    private fun products(reply: Reply, ids: List<String>) = connected(reply) { client ->
        details(client, reply, ids) { found ->
            val products = JSONArray()
            found.forEach { product ->
                // A one-off price, or a subscription's first...
                val subscription = product.subscriptionOfferDetails?.firstOrNull()?.pricingPhases?.pricingPhaseList
                val price = product.oneTimePurchaseOfferDetails?.formattedPrice
                    ?: product.oneTimePurchaseOfferDetailsList?.firstOrNull()?.formattedPrice
                    ?: subscription?.firstOrNull()?.formattedPrice
                products.put(
                    JSONObject().put("id", product.productId).put("title", product.name)
                        .put("description", product.description).put("price", price.orEmpty()),
                )
            }
            reply.answer(JSONObject().put("products", products))
        }
    }

    private fun buy(reply: Reply, id: String) = connected(reply) { client ->
        details(client, reply, listOf(id)) { found ->
            val product =
                found.firstOrNull() ?: return@details reply.fail("NOT_FOUND", "The store has no product `$id`")
            val offerToken = (
                product.oneTimePurchaseOfferDetails?.offerToken
                    ?: product.oneTimePurchaseOfferDetailsList?.firstOrNull()?.offerToken
                    ?: product.subscriptionOfferDetails?.firstOrNull()?.offerToken
                )?.takeIf { it.isNotEmpty() }
            if (product.productType == BillingClient.ProductType.SUBS && offerToken == null) {
                return@details reply.fail("UNAVAILABLE", "No eligible subscription offer is available for `$id`")
            }
            val flow = try {
                val offered = BillingFlowParams.ProductDetailsParams.newBuilder().setProductDetails(product)
                offerToken?.let { offered.setOfferToken(it) }
                BillingFlowParams.newBuilder().setProductDetailsParamsList(listOf(offered.build())).build()
            } catch (error: Exception) {
                return@details reply.fail(
                    "PURCHASE_FAILED",
                    "The store couldn't start the purchase: ${error.message}",
                )
            }
            main.post {
                val activity = plugin.activity
                if (activity.isFinishing || activity.isDestroyed) {
                    reply.fail("UNAVAILABLE", "The app's screen isn't available for the store")
                    return@post
                }
                buying?.answer(JSONObject().put("purchase", JSONObject.NULL))
                buying = reply
                try {
                    val launched = client.launchBillingFlow(activity, flow)
                    if (launched.responseCode != BillingClient.BillingResponseCode.OK) {
                        buying = null
                        reply.fail("PURCHASE_FAILED", "The store didn't open: ${launched.debugMessage}")
                    }
                } catch (error: Exception) {
                    buying = null
                    reply.fail("PURCHASE_FAILED", "The store didn't open: ${error.message}")
                }
            }
        }
    }

    override fun onPurchasesUpdated(result: BillingResult, purchases: MutableList<Purchase>?) {
        main.post {
            val reply = buying
            buying = null
            if (reply == null) {
                if (result.responseCode == BillingClient.BillingResponseCode.OK && !purchases.isNullOrEmpty()) {
                    EventSink.send(PURCHASES_UPDATED, JSONObject().put("purchases", JSONArray(purchases.map(::json))))
                }
                return@post
            }
            when (result.responseCode) {
                BillingClient.BillingResponseCode.OK -> {
                    val purchase = purchases?.firstOrNull()
                    if (purchase == null) {
                        reply.answer(JSONObject().put("purchase", JSONObject.NULL))
                    } else if (purchase.purchaseState == Purchase.PurchaseState.PURCHASED ||
                        purchase.purchaseState == Purchase.PurchaseState.PENDING
                    ) {
                        reply.answer(JSONObject().put("purchase", json(purchase)))
                    } else {
                        reply.fail("PURCHASE_FAILED", "Google Play returned an unspecified purchase state")
                    }
                }

                BillingClient.BillingResponseCode.USER_CANCELED -> reply.answer(
                    JSONObject().put("purchase", JSONObject.NULL),
                )

                BillingClient.BillingResponseCode.ITEM_ALREADY_OWNED -> reply.fail(
                    "ALREADY_OWNED",
                    "It's bought already",
                )

                else -> reply.fail("PURCHASE_FAILED", "The purchase failed: ${result.debugMessage}")
            }
        }
    }

    private fun owned(reply: Reply) = connected(reply) { client ->
        fun query(type: String, next: (List<Purchase>) -> Unit) {
            client.queryPurchasesAsync(QueryPurchasesParams.newBuilder().setProductType(type).build()) {
                    result,
                    found,
                ->
                if (result.responseCode != BillingClient.BillingResponseCode.OK) {
                    reply.fail("UNAVAILABLE", "Google Play couldn't load purchases: ${result.debugMessage}")
                } else {
                    next(found)
                }
            }
        }
        query(BillingClient.ProductType.INAPP) { once ->
            query(BillingClient.ProductType.SUBS) { subscriptions ->
                reply.answer(JSONObject().put("purchases", JSONArray((once + subscriptions).map(::json))))
            }
        }
    }

    private fun finish(reply: Reply, token: String, consumable: Boolean) = connected(reply) { client ->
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

    private fun json(purchase: Purchase): JSONObject {
        val state = when (purchase.purchaseState) {
            Purchase.PurchaseState.PURCHASED -> "purchased"
            Purchase.PurchaseState.PENDING -> "pending"
            else -> "unspecified"
        }
        return JSONObject()
            .put("product", purchase.products.firstOrNull().orEmpty())
            .put("id", purchase.orderId.orEmpty())
            .put("token", purchase.purchaseToken)
            .put("state", state)
    }
}
