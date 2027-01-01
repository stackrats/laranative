package com.laranative.bridge.screens

import android.app.Activity
import android.content.Intent
import android.net.Uri
import android.os.Handler
import android.os.Looper
import android.util.Log
import android.view.View
import android.view.ViewGroup
import android.webkit.WebView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity
import androidx.compose.foundation.lazy.LazyListState
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.ui.platform.ComposeView
import androidx.core.view.ViewCompat
import androidx.core.view.WindowCompat
import androidx.core.view.WindowInsetsCompat
import com.laranative.bridge.EventSink
import com.laranative.bridge.R
import com.laranative.bridge.functions.isSafeExternalUrl
import org.json.JSONArray
import org.json.JSONObject
import org.json.JSONTokener

/** The native event a tap sends, which Rust turns into a request to the app. */
private const val ACTION = "LaraNative\\View\\Action"

/**
 * How long a tap waits for the app's answer before giving up: long enough for a person to aim at a
 * code (a scan gives up after two minutes), show a face, or answer a permission prompt.
 */
private const val ANSWER_TIMEOUT_MS = 180_000L

/**
 * A message for the screen's snackbar, with its button if it has one (`{label, on}`); a new one
 * each time, so the same text shows again.
 */
class Notice(val text: String, val action: JSONObject? = null)

/** How the screens change: one comes in over the last, goes back to the one under it, or another tab's shows. */
enum class Motion { FORWARD, BACK, FADE }

/** A native screen on the stack: what the app sent, and what's been typed into it since. */
class ScreenEntry(val id: String, url: String, screen: JSONObject) {
    var url by mutableStateOf(url)
    var screen by mutableStateOf(screen)

    /**
     * Standing in for a screen that's on its way: a tab's first, or a sheet's, which show as
     * they're asked for. The app's answer takes its place.
     */
    var placeholder = false

    /** What's typed in the screen's search field, which stays as the screen loads with what it finds. */
    var searchText by mutableStateOf(screen.optJSONObject("search")?.optString("value").orEmpty())

    /** The next rows on their way, by their URL, so they're asked for once. */
    var loadingMore: String? = null

    /**
     * Inputs' values, by name: text, `true` or `false`, a number, or a list of chips' values, as
     * each is sent.
     */
    val values = mutableStateMapOf<String, Any>()
    private var defaults = emptyMap<String, Any>()

    /**
     * Which tab shows, which page, and which disclosures are open, for those that send nothing,
     * by what names each (see `localKey`): they change on the phone alone, and stay as they are
     * while the same screen loads again.
     */
    val local = mutableStateMapOf<String, Any>()

    /** The fields holding secrets that aren't sign-in passwords, emptied once they're sent. */
    private val secrets = mutableSetOf<String>()
    val scroll = LazyListState()

    /** Fields' errors, by name. */
    val errors = mutableStateMapOf<String, String>()

    /** Waiting for the app's answer to a tap. */
    var busy by mutableStateOf(false)

    /** Waiting for the app's answer to a pull to refresh. */
    var refreshing by mutableStateOf(false)
    var notice by mutableStateOf<Notice?>(null)

    /** Which tap the screen waits on, so a late answer to an earlier one doesn't stop the wait. */
    var waitingFor = 0

    /** Rich text fields, which save by themselves, and what each last sent, as JSON. */
    private val richTexts = mutableSetOf<String>()
    val sent = mutableMapOf<String, String>()

    /** Saving by itself (one save at a time), and the save to send once it's answered. */
    var saving = false
    var saveAgain: JSONObject? = null

    /** The native events the app's handled while the screen was busy. */
    var missed = emptySet<String>()

    init {
        load(screen)
    }

    /**
     * Show `screen`, as the app sent it, with its fields as it filled them. The same screen loaded
     * again keeps what's been typed into it, such as after a photo's taken.
     */
    fun replace(url: String, screen: JSONObject) {
        val same = url == this.url
        val typed = if (same) {
            values.filter { (name, value) ->
                name !in richTexts && defaults[name] != value
            }
        } else {
            emptyMap()
        }
        // Rich text typed since it last saved stays, for its next save; otherwise the screen's own
        // value, others' edits and all, shows...
        val written = if (same) {
            richTexts.mapNotNull { name ->
                val now = values[name]?.toString() ?: return@mapNotNull null
                if (now != sent[name] && now != defaults[name]?.toString()) name to values[name]!! else null
            }.toMap()
        } else {
            emptyMap()
        }
        if (!same) {
            local.clear()
            // Somewhere else, such as what a search found, starts at its top...
            scroll.requestScrollToItem(0)
        }
        this.url = url
        this.screen = screen
        loadingMore = null
        load(screen)
        typed.forEach { (name, value) -> if (values.containsKey(name)) values[name] = value }
        written.forEach { (name, value) -> if (values.containsKey(name)) values[name] = value }
        busy = false
        refreshing = false
    }

    private fun load(screen: JSONObject) {
        values.clear()
        errors.clear()
        secrets.clear()
        richTexts.clear()
        collect(screen.optJSONArray("body"))
        defaults = values.toMap()
        screen.optString("message").takeIf { it.isNotEmpty() }?.let {
            notice =
                Notice(it, screen.optJSONObject("message_action"))
        }
    }

    private fun collect(nodes: JSONArray?) {
        nodes ?: return
        for (index in 0 until nodes.length()) {
            val node = nodes.optJSONObject(index) ?: continue
            val name = node.optString("name")
            when (node.optString("type")) {
                "field" -> {
                    values[name] = if (node.has("value")) node.optString("value") else ""
                    if (node.has("error")) errors[name] = node.optString("error")
                    if (node.optString("input") == "secret") secrets.add(name)
                }

                "toggle" -> values[name] = node.optBoolean("value")

                "richtext" -> {
                    // Its delta as JSON text, as it's sent: no middleware trims inside that...
                    values[name] = (node.optJSONArray("value") ?: JSONArray()).toString()
                    richTexts.add(name)
                    if (node.has("error")) errors[name] = node.optString("error")
                }

                // A choice's value, or a date as ISO text: "" while there's none...
                "select", "radio", "date" -> {
                    values[name] = node.optString("value")
                    if (node.has("error")) errors[name] = node.optString("error")
                }

                // ...where segments always have one on: by default, the first.
                "segmented" -> values[name] = node.optString("value").ifEmpty {
                    node.optJSONArray("options")?.optJSONObject(0)?.optString("value").orEmpty()
                }

                "checkbox" -> values[name] = node.optBoolean("value")

                "slider" -> values[name] = node.optDouble("value", node.optDouble("min", 0.0))

                "stepper" -> values[name] = node.optLong("value")

                // The values of the chips that are on, as a list; or, with `single`, the one's.
                "chips" -> {
                    val on = strings(node.optJSONArray("value"))
                    values[name] = if (node.optBoolean("single")) on.firstOrNull().orEmpty() else on
                }

                // Tabs and pages send which shows only when they're named; the inputs in all of
                // them are the screen's, showing or not...
                "tabs" -> {
                    val tabs = node.optJSONArray("tabs") ?: JSONArray()
                    if (name.isNotEmpty()) {
                        values[name] = node.optString("value").ifEmpty {
                            tabs.optJSONObject(0)?.optString("value").orEmpty()
                        }
                    }
                    for (tab in 0 until tabs.length()) collect(tabs.optJSONObject(tab)?.optJSONArray("children"))
                }

                "pager" -> {
                    if (name.isNotEmpty()) values[name] = node.optInt("value", 0)
                    collect(node.optJSONArray("pages"))
                }
            }
            collect(node.optJSONArray("children"))
        }
    }

    private fun strings(array: JSONArray?): List<String> {
        array ?: return emptyList()
        return (0 until array.length()).map { array.optString(it) }
    }

    /** The values as JSON, as they're sent: chips' lists as arrays. */
    fun valuesJson(): JSONObject {
        val json = JSONObject()
        values.forEach { (name, value) -> json.put(name, if (value is List<*>) JSONArray(value) else value) }
        return json
    }

    /** What the rich text fields say now is what's been sent. */
    fun markSent() {
        richTexts.forEach { name -> sent[name] = values[name]?.toString() ?: "" }
    }

    /** Empty the secrets once they're sent: they needn't stay on the screen. */
    fun forgetSecrets() {
        secrets.forEach { values[it] = "" }
    }
}

/**
 * The stack of native screens, drawn over the webview while there are any.
 *
 * A page that holds a screen (`#laranative-screen`, which the bridge sends when a route answers
 * a page load with one) starts a stack as it loads; any other page ends it. Taps go to Rust as
 * native events, and Rust answers with the commands here: a screen to show, a page, errors.
 */
class NativeScreens(private var activity: Activity, private val webView: () -> WebView?) {
    val stack = mutableStateListOf<ScreenEntry>()

    /** The screens of the sheet over the stack, while one's open: a stack of its own. */
    val sheet = mutableStateListOf<ScreenEntry>()

    /** A sheet's screens as it slides away, once it's closed: still drawn, but no longer part of anything. */
    val closingSheet = mutableStateListOf<ScreenEntry>()

    /** The tab showing, by its URL, while the stack is part of a tab bar's. */
    var selectedTab by mutableStateOf<String?>(null)
        private set

    /** The other tabs' stacks, as they were left. */
    private val tabStacks = mutableMapOf<String, MutableList<ScreenEntry>>()

    /** The tab bar: the one of the nearest screen down the stack that has one. */
    val tabBar: JSONArray?
        get() = stack.asReversed().firstNotNullOfOrNull { entry ->
            entry.screen.optJSONArray("tab_bar")?.takeIf { it.length() > 0 }
        }

    /** How the last change went, for which way the screens slide. */
    var motion by mutableStateOf(Motion.FORWARD)
        private set

    /** Whether the webview has a page to go back to from the first screen. */
    var rootCanGoBack by mutableStateOf(false)
        private set

    /** The tap waiting for its question to be answered: on which screen, and what it does. */
    var confirming by mutableStateOf<Pair<ScreenEntry, JSONObject>?>(null)

    /** The tap waiting for words, which it sends: on which screen, and what it does. */
    var prompting by mutableStateOf<Pair<ScreenEntry, JSONObject>?>(null)
    var connection by mutableStateOf<JSONObject?>(null)
        private set

    fun connectionChanged(status: JSONObject): Boolean {
        val visible = view?.visibility == View.VISIBLE && stack.isNotEmpty()
        if (status.optString("state") == "reset") {
            connection = null
            hide()
            return visible
        }
        // (The next page may have shown its own screen already, so this hides none.)
        if (status.optString("state") == "left") {
            connection = null
            return visible
        }
        if (status.optString("state") == "running") {
            val resumed = connection != null
            connection = null
            if (visible && resumed) stack.lastOrNull()?.let { send(it, JSONObject().put("type", "reload")) }
        } else {
            if (connection == null) {
                entries().forEach {
                    it.busy = false
                    it.refreshing = false
                    it.waitingFor = -1
                }
            }
            connection = status
        }
        return visible
    }

    private var view: ComposeView? = null
    private var openedWeb = false
    private var webAccessibility: Int? = null
    private var screens = 0
    private var taps = 0
    private val handler = Handler(Looper.getMainLooper())

    /**
     * Android can recreate the host activity while Rust and its screen stack are still running. The
     * app's new web view, if it has one, goes back to `page`, which the last one showed.
     */
    fun reattach(activity: Activity, page: String? = null) {
        val wasVisible = view?.visibility == View.VISIBLE
        webAccessibility = null
        back.remove()
        view?.let { previous ->
            previous.disposeComposition()
            (previous.parent as? ViewGroup)?.removeView(previous)
        }
        view = null
        this.activity = activity
        if (wasVisible && stack.isNotEmpty()) showHost(true)
        webView()?.let { web ->
            historyIndex = web.copyBackForwardList().currentIndex
            if (page != null && page != web.url) {
                returning = Return.LEAVING_FIRST_PAGE
                web.loadUrl(page)
            } else {
                returning = Return.OPENING_PAGE
            }
        }
    }

    /** How far a new web view is on its way back to the page the last one showed. */
    private enum class Return { LEAVING_FIRST_PAGE, OPENING_PAGE, BACK }

    private var returning: Return? = null

    /** The web view went to another page, or to another place in this one, which may still be loading. */
    fun pageOpened() {
        returning = when (returning) {
            Return.LEAVING_FIRST_PAGE ->
                if (webView()?.copyBackForwardList()?.currentIndex == historyIndex) returning else Return.OPENING_PAGE

            // Somewhere else, whose screens are its own...
            else -> null
        }
    }

    /**
     * Pops a screen when back is pressed, while there's one to pop; on another tab's first screen,
     * goes to the first tab, as the phone's own apps do.
     */
    private val back = object : OnBackPressedCallback(false) {
        override fun handleOnBackPressed() {
            val decor = activity.window.decorView
            val ime = WindowInsetsCompat.Type.ime()
            if (ViewCompat.getRootWindowInsets(decor)?.isVisible(ime) == true) {
                WindowCompat.getInsetsController(activity.window, decor).hide(ime)
                return
            }
            when {
                sheet.isNotEmpty() -> sheetBack()
                stack.size > 1 -> pop()
                else -> firstTab()?.let { selectTab(it) }
            }
        }
    }

    /** The first tab's URL, when another's showing. */
    private fun firstTab(): String? {
        val first = tabBar?.optJSONObject(0)?.optString("url") ?: return null
        return first.takeIf {
            selectedTab != null && it != selectedTab &&
                stack.lastOrNull()?.screen?.has("tab_bar") == true
        }
    }

    /** Where the webview was in its history at the last page: a page before it was gone back to. */
    private var historyIndex = -1

    /** Show the screen the page that just loaded holds, if it holds one; otherwise, the page. */
    fun matchPage() {
        val webView = webView() ?: return
        // (Rust says so for each page, and may do for the new web view's first one late.)
        if (returning == Return.LEAVING_FIRST_PAGE) return
        val index = webView.copyBackForwardList().currentIndex
        val back = index < historyIndex
        historyIndex = index
        if (returning != null && stack.isNotEmpty()) {
            // The page's screens, or the ones under it, are as they were left...
            if (returning == Return.OPENING_PAGE) {
                returning = Return.BACK
                rootCanGoBack = webView.canGoBack()
                showHost(!openedWeb)
            }
            return
        }
        if (Uri.parse(webView.url ?: "").path == BOOTSTRAP_PATH) {
            if (openedWeb && stack.isNotEmpty()) {
                openedWeb = false
                showHost(true)
            }
            return
        }
        webView.evaluateJavascript(PAGE_SCREEN_SCRIPT) { result ->
            val text = try {
                JSONTokener(result ?: "").nextValue() as? String
            } catch (error: Exception) {
                null
            }
            val page = text?.takeIf { it.isNotEmpty() }?.let {
                try {
                    JSONObject(it)
                } catch (error: Exception) {
                    Log.e(TAG, "The page's screen isn't JSON", error)
                    null
                }
            }
            if (page != null) {
                val screen = page.optJSONObject("screen") ?: JSONObject()
                start(screen, page.optString("url", "/"), webView.canGoBack(), back)
            } else if (openedWeb) {
                showHost(false)
            } else {
                hide()
            }
        }
    }

    /** A new stack, with `screen` at its root: coming in from the side it was gone back to from. */
    private fun start(screen: JSONObject, url: String, canGoBack: Boolean, back: Boolean = false) {
        motion = if (back) Motion.BACK else Motion.FORWARD
        openedWeb = false
        rootCanGoBack = canGoBack
        sheet.clear()
        tabStacks.clear()
        stack.clear()
        stack.add(entry(url, screen))
        selectedTab = tabBar?.let { showingTab(it, url) }
        showHost(true)
    }

    fun hide() {
        if (stack.isEmpty() && view?.visibility != View.VISIBLE) return
        stack.clear()
        sheet.clear()
        closingSheet.clear()
        tabStacks.clear()
        selectedTab = null
        confirming = null
        prompting = null
        showHost(false)
    }

    /** Every screen there is: the stack's, the sheet's, and the other tabs'. */
    private fun entries(): Sequence<ScreenEntry> =
        stack.asSequence() + sheet.asSequence() + tabStacks.values.asSequence().flatten()

    private fun find(id: String) = entries().firstOrNull { it.id == id }

    /** Rust's answer to a tap: show `screen`, from `url`, as `navigation` says. */
    fun isCurrent(from: String, request: Int) =
        request == 0 || entries().any { it.id == from && it.waitingFor == request }

    fun show(
        screen: JSONObject,
        url: String,
        navigation: String,
        from: String,
        refreshParent: Boolean,
        section: String = "",
    ) {
        if (stack.isEmpty()) {
            start(screen, url, webView()?.canGoBack() == true)
            return
        }
        val source = find(from) ?: sheet.lastOrNull() ?: stack.last()
        source.busy = false
        source.refreshing = false
        saved(source)
        catchUp(source)

        // A section's next rows, added to it where it is...
        if (navigation == "more") {
            addMore(source, screen, section)
            return
        }

        // A sheet's screen, or another tab's, that came while a different one showed...
        if (source in sheet) {
            showInSheet(source, screen, url, navigation)
            syncBack()
            return
        }
        tabStacks.values.firstOrNull { source in it }?.let { hidden ->
            if (navigation ==
                "refresh"
            ) {
                source.replace(url, screen)
            } else {
                hidden[hidden.indexOf(source)] = entry(url, screen)
            }
            return
        }

        when (navigation) {
            // Pulled to refresh, or loaded again...
            "refresh" -> source.replace(url, screen)

            // A form went where its redirect led: back to a screen already open, or on in place
            // of the form...
            "return" -> {
                val earlier = stack.indexOfLast { it.url == url }
                if (earlier >= 0) {
                    popTo(earlier)
                    stack[earlier].replace(url, screen)
                } else {
                    motion = Motion.FORWARD
                    replaceTop(entry(url, screen))
                }
            }

            "replace" -> {
                // A tab's first screen, in place of what stood in for it, comes in as it is...
                motion = if (source.placeholder) Motion.FADE else Motion.FORWARD
                val index = stack.indexOf(source).takeIf { it >= 0 } ?: stack.lastIndex
                stack[index] = entry(url, screen)
            }

            else -> {
                if (stack.last().url == url) {
                    stack.last().replace(url, screen)
                } else {
                    motion = Motion.FORWARD
                    stack.add(entry(url, screen))
                }
            }
        }
        syncBack()
        if (refreshParent && connection == null) {
            stack.dropLast(1).lastOrNull { it.screen.optBoolean("refreshable") && !it.busy }?.let {
                send(it, JSONObject().put("type", "reload"))
            }
        }
    }

    /**
     * What a screen in the sheet led to: another in the sheet; or, a form's redirect, the screen
     * under the sheet it led back to, loaded again, or a new one over it, closing the sheet.
     */
    private fun showInSheet(source: ScreenEntry, screen: JSONObject, url: String, navigation: String) {
        when (navigation) {
            "refresh" -> source.replace(url, screen)

            "return" -> {
                val under = stack.indexOfLast { it.url == url }
                val earlier = sheet.indexOfLast { it.url == url }
                when {
                    under >= 0 -> {
                        closeSheet()
                        popTo(under)
                        stack[under].replace(url, screen)
                    }

                    earlier >= 0 -> {
                        motion = Motion.BACK
                        while (sheet.lastIndex > earlier) sheet.removeAt(sheet.lastIndex)
                        sheet[earlier].replace(url, screen)
                    }

                    else -> {
                        closeSheet()
                        motion = Motion.FORWARD
                        stack.add(entry(url, screen))
                    }
                }
            }

            "replace" -> sheet[sheet.indexOf(source)] = entry(url, screen)

            else -> if (sheet.last().url == url) {
                sheet.last().replace(url, screen)
            } else {
                motion = Motion.FORWARD
                sheet.add(entry(url, screen))
            }
        }
    }

    /**
     * Add the rows of `screen`'s section `section` (by its key, or `#` and its place) to `entry`'s,
     * with where its next rows are, if there are more.
     */
    private fun addMore(entry: ScreenEntry, screen: JSONObject, section: String) {
        entry.loadingMore = null
        val body = entry.screen.optJSONArray("body") ?: return
        val index = sectionIndex(body, section) ?: return
        val next = screen.optJSONArray("body")?.let { sectionIndex(it, section)?.let(it::optJSONObject) } ?: return
        val merged = JSONObject(body.optJSONObject(index).toString())
        val rows = merged.optJSONArray("children") ?: JSONArray().also { merged.put("children", it) }
        next.optJSONArray("children")?.let { more -> for (at in 0 until more.length()) rows.put(more.opt(at)) }
        if (next.has("more")) merged.put("more", next.optString("more")) else merged.remove("more")
        val updated = JSONObject(entry.screen.toString())
        updated.optJSONArray("body")?.put(index, merged)
        entry.screen = updated
    }

    /** Where the section `section` is in `body`: by its key, or, for `#3`, the fourth node, if it's one. */
    private fun sectionIndex(body: JSONArray, section: String): Int? {
        val sections = (0 until body.length()).filter { body.optJSONObject(it)?.optString("type") == "section" }
        return if (section.startsWith("#")) {
            section.drop(1).toIntOrNull()?.takeIf { it in sections }
        } else {
            sections.firstOrNull { body.optJSONObject(it)?.optString("key") == section }
        }
    }

    /** Load what's typed in `entry`'s search field, a moment after the typing stops. */
    fun search(entry: ScreenEntry, text: String) {
        entry.searchText = text
        pendingSearch?.let(handler::removeCallbacks)
        pendingSearch = Runnable {
            pendingSearch = null
            sendSearch(entry)
        }.also { handler.postDelayed(it, SEARCH_DELAY_MS) }
    }

    /** Load what's typed now, as the keyboard's search key asks. */
    fun searchNow(entry: ScreenEntry) {
        pendingSearch?.let(handler::removeCallbacks)
        pendingSearch = null
        sendSearch(entry)
    }

    private var pendingSearch: Runnable? = null

    private fun sendSearch(entry: ScreenEntry) {
        val search = entry.screen.optJSONObject("search") ?: return
        if (connection != null) return
        send(
            entry,
            JSONObject().put("type", "search").put("name", search.optString("name")).put("value", entry.searchText),
        )
    }

    /** Load a section's next rows, as it's scrolled to its end. */
    fun more(entry: ScreenEntry, section: String, url: String) {
        if (entry.loadingMore == url || entry.busy || connection != null) return
        entry.loadingMore = url
        send(entry, JSONObject().put("type", "more").put("url", url).put("section", section))
    }

    /** A form's fields didn't validate: show each one's message under it. */
    fun errors(from: String, message: String?, errors: JSONObject) {
        val entry = find(from) ?: return
        entry.busy = false
        saved(entry)
        entry.errors.clear()
        errors.keys().forEach { name -> entry.errors[name] = errors.optString(name) }
        // A message no field shows, such as one for the whole form...
        val shown = errors.keys().asSequence().any { name -> entry.values.containsKey(name) }
        if (!shown && !message.isNullOrEmpty()) entry.notice = Notice(message)
    }

    /**
     * The app's answer to a tap: it failed, saying why in `message`, or with only its HTTP `status`
     * (0 for none), for LaraNative's own words. What wasn't asked from a screen (`from` is null),
     * such as the app's first, shows a screen saying so in place of the one showing, with a way to
     * try `url` again.
     */
    fun failed(from: String?, message: String?, status: Int, url: String) {
        val why = message?.takeIf { it.isNotEmpty() } ?: failure(status)
        if (from == null) {
            val body = failedBody(R.string.laranative_couldnt_open_app, why, url)
            show(JSONObject().put("title", "").put("body", body), url, "replace", "", false)
            return
        }
        val entry = find(from) ?: stack.lastOrNull() ?: return
        entry.busy = false
        entry.refreshing = false
        entry.loadingMore = null
        saved(entry)
        catchUp(entry)
        if (entry.placeholder && entry in sheet) {
            // A sheet whose screen didn't come closes, and the screen under it says why...
            closeSheet()
            stack.lastOrNull()?.notice = Notice(why)
            return
        }
        if (entry.placeholder) {
            // ...and a tab's first screen that didn't says so, with a way to try again.
            val body = failedBody(R.string.laranative_couldnt_open, why, entry.url)
            entry.screen = JSONObject(entry.screen.toString()).put("body", body)
            return
        }
        entry.notice = Notice(why)
    }

    /** LaraNative's words for a failure the app said nothing about, by its HTTP status. */
    private fun failure(status: Int): String = when (status) {
        0 -> activity.getString(R.string.laranative_failed)
        403 -> activity.getString(R.string.laranative_not_allowed)
        404 -> activity.getString(R.string.laranative_not_here)
        419 -> activity.getString(R.string.laranative_expired)
        else -> activity.getString(R.string.laranative_failed_status, status)
    }

    /** A body in place of what didn't open: `title`, `why`, and a button that tries `url` again. */
    private fun failedBody(title: Int, why: String, url: String): JSONArray {
        val again = JSONObject().put("type", "visit").put("url", url).put("replace", true)
        val button = JSONObject()
            .put("type", "button")
            .put("label", activity.getString(R.string.laranative_try_again))
            .put("on", again)
        return JSONArray().put(
            JSONObject()
                .put("type", "empty")
                .put("icon", "refresh")
                .put("title", activity.getString(title))
                .put("message", why)
                .put("button", button),
        )
    }

    /** The tap led to `url`: one of the app's pages shows in the webview, a website in the browser. */
    fun web(from: String, url: String) {
        idle(from)
        if (find(from)?.let { it in sheet } == true) closeSheet()
        val webView = webView()
        if (webView != null && isAppUrl(webView, url)) {
            // Retain the native stack while its web destination occupies the window.
            openedWeb = stack.isNotEmpty() && Uri.parse(webView.url ?: "").path == BOOTSTRAP_PATH
            webView.loadUrl(url)
        } else {
            openExternally(url)
        }
    }

    fun idle(from: String) {
        find(from)?.let {
            it.busy = false
            it.refreshing = false
            saved(it)
            catchUp(it)
            // A sheet that was asked for, and nothing came to show in it...
            if (it.placeholder && it in sheet) closeSheet()
        }
    }

    /** A tap on `action`, on `entry`: ask first if it says to. */
    fun perform(entry: ScreenEntry, action: JSONObject) {
        if (entry.busy) return
        if (connection != null && action.optString("type") != "back") return
        if (action.optJSONObject("prompt") != null) {
            prompting = entry to action
            return
        }
        if (action.optJSONObject("confirm") != null) {
            confirming = entry to action
            return
        }
        run(entry, action)
    }

    /** The words were given, or not: go ahead with them as the answer's name, or not at all. */
    fun prompted(answer: String?) {
        val (entry, action) = prompting ?: return
        prompting = null
        val name = action.optJSONObject("prompt")?.optString("name") ?: return
        if (answer != null) run(entry, action, JSONObject().put(name, answer))
    }

    /** The question was answered: go ahead, or not. */
    fun confirmed(go: Boolean) {
        val (entry, action) = confirming ?: return
        confirming = null
        if (go) run(entry, action)
    }

    /**
     * Save `entry` by itself, as rich text does a moment after the person stops typing: quietly,
     * with the screen still in use, and one save at a time, so they reach the app in order. A save
     * asked for while one's on its way goes once it's answered.
     */
    fun save(entry: ScreenEntry, action: JSONObject) {
        if (entry.saving || entry.busy || connection != null) {
            entry.saveAgain = action
            return
        }
        entry.saving = true
        entry.markSent()
        send(entry, action)
    }

    /** A save was answered, however: the next, if one's waiting. */
    private fun saved(entry: ScreenEntry?) {
        if (entry == null || !entry.saving) return
        entry.saving = false
        val again = entry.saveAgain ?: return
        entry.saveAgain = null
        handler.post { save(entry, again) }
    }

    /** The app's listeners have handled the native event `name`: screens that reload on it do. */
    fun event(name: String) = reload(setOf(name))

    /** Reload the screens that do on any of `events`: one that's waiting for an answer, once it has it. */
    private fun reload(events: Set<String>) {
        (stack + sheet).forEach { entry ->
            if (entry.busy) {
                entry.missed += events
                return@forEach
            }
            val reloadsOn = entry.screen.optJSONArray("reload_on") ?: return@forEach
            if ((0 until reloadsOn.length()).any { reloadsOn.optString(it) in events }) {
                send(entry, JSONObject().put("type", "reload"))
            }
        }
    }

    /**
     * The answer `entry` waited for came: it may show how things were before the events handled
     * meanwhile, on it or on the screen it led to. (Errors under a form's fields don't count, as
     * loading again would take them away: the events wait for the next answer.)
     */
    private fun catchUp(entry: ScreenEntry) {
        if (entry.missed.isEmpty()) return
        val missed = entry.missed
        entry.missed = emptySet()
        handler.post { reload(missed) }
    }

    fun refresh(entry: ScreenEntry) {
        if (connection != null) return
        entry.refreshing = true
        send(entry, JSONObject().put("type", "reload"))
    }

    /** The back arrow in a screen's top bar. */
    fun goBack(entry: ScreenEntry) {
        when {
            entry in sheet -> sheetBack()
            stack.indexOf(entry) > 0 -> pop()
            else -> webView()?.takeIf { it.canGoBack() }?.goBack()
        }
    }

    /** Back in the sheet: to its screen before, or, from its first, closing it. */
    fun sheetBack() {
        if (sheet.size <= 1) {
            closeSheet()
            return
        }
        motion = Motion.BACK
        sheet.removeAt(sheet.lastIndex)
        val current = sheet.last()
        if (current.screen.optBoolean("refreshable") && !current.busy) send(current, JSONObject().put("type", "reload"))
    }

    /** Close the sheet, with what it holds. */
    fun closeSheet() {
        if (sheet.isEmpty()) return
        closingSheet.clear()
        closingSheet.addAll(sheet)
        sheet.clear()
        syncBack()
    }

    /** The sheet's gone from the screen. */
    fun sheetGone() {
        closingSheet.clear()
    }

    /** Open a sheet over `from`, for what `action` leads to: at once, as the app's answer comes. */
    private fun openSheet(from: ScreenEntry, action: JSONObject) {
        // In the sheet, as it comes: relative to the screen it was asked from, in its colours...
        val placeholder = entry(from.url, waiting(from.screen, "")).apply {
            this.placeholder = true
            busy = true
        }
        if (from in sheet) motion = Motion.FORWARD
        sheet.add(placeholder)
        syncBack()
        val visit = JSONObject().put("type", "visit").put("url", action.optString("url")).put("replace", true)
        send(placeholder, visit)
    }

    /**
     * Show the tab at `url`, as tapping it does: its screens as they were left, or its first, as it
     * comes. Tapping the one showing goes back to its first screen.
     */
    fun selectTab(url: String) {
        val tabs = tabBar ?: return
        if (connection != null) return
        if (url == selectedTab) {
            if (sheet.isEmpty() && stack.size > 1) {
                popTo(0)
                stack[0].takeIf {
                    it.screen.optBoolean("refreshable") && !it.busy
                }?.let { send(it, JSONObject().put("type", "reload")) }
                syncBack()
            }
            return
        }
        closeSheet()
        selectedTab?.let { tabStacks[it] = stack.toMutableList() }
        selectedTab = url
        motion = Motion.FADE
        val kept = tabStacks.remove(url)
        val current = stack.lastOrNull()
        stack.clear()
        if (!kept.isNullOrEmpty()) {
            stack.addAll(kept)
            stack.last().takeIf {
                it.screen.optBoolean("refreshable") && !it.busy
            }?.let { send(it, JSONObject().put("type", "reload")) }
        } else {
            val label = objects(tabs).firstOrNull { it.optString("url") == url }?.optString("label").orEmpty()
            val placeholder = entry(url, waiting(current?.screen, label).put("tab_bar", tabs)).apply {
                this.placeholder = true
                busy = true
            }
            stack.add(placeholder)
            send(placeholder, JSONObject().put("type", "visit").put("url", url).put("replace", true))
        }
        syncBack()
    }

    /** A screen with nothing on it yet, titled `title`, in the colours of `like`. */
    private fun waiting(like: JSONObject?, title: String): JSONObject {
        val screen = JSONObject().put("title", title).put("body", JSONArray())
        for (key in listOf("scheme", "accent", "background")) like?.opt(key)?.let { screen.put(key, it) }
        return screen
    }

    private fun run(entry: ScreenEntry, action: JSONObject, extra: JSONObject? = null) {
        val kind = action.optString("type")
        if (kind == "visit" && action.optBoolean("tab")) {
            selectTab(action.optString("url"))
            return
        }
        if (kind == "visit" && action.optBoolean("sheet")) {
            openSheet(entry, action)
            return
        }
        when (kind) {
            "back" -> goBack(entry)

            "open" -> openExternally(action.optString("url"))

            "reload" -> refresh(entry)

            else -> {
                entry.busy = true
                if (action.optString("type") == "submit") entry.errors.clear()
                send(entry, action, extra)
            }
        }
    }

    private fun send(entry: ScreenEntry, action: JSONObject, extra: JSONObject? = null) {
        val tap = ++taps
        entry.waitingFor = tap
        val values = entry.valuesJson()
        extra?.keys()?.forEach { name -> values.put(name, extra.get(name)) }
        val payload = JSONObject()
            .put("screen", entry.id)
            .put("url", entry.url)
            .put("request", tap)
            .put("action", action)
            .put("values", values)
            // The phone's languages, the app's own first where it has one, for Laravel's locale...
            .put("languages", activity.resources.configuration.locales.toLanguageTags())
        EventSink.send(ACTION, payload.toString())
        if (action.optString("type") == "submit") entry.forgetSecrets()

        // The app answers every tap; one that doesn't, such as when the dev server has gone, stops
        // waiting in the end...
        handler.postDelayed({
            if (entry.waitingFor == tap && (entry.busy || entry.refreshing)) {
                entry.busy = false
                entry.refreshing = false
                entry.notice = Notice(activity.getString(R.string.laranative_no_answer))
                catchUp(entry)
            }
            if (entry.waitingFor == tap) saved(entry)
        }, ANSWER_TIMEOUT_MS)
    }

    private fun pop() {
        if (stack.size <= 1) return
        motion = Motion.BACK
        stack.removeAt(stack.lastIndex)
        syncBack()
        val current = stack.last()
        if (current.screen.optBoolean("refreshable") && !current.busy) {
            send(current, JSONObject().put("type", "reload"))
        }
    }

    private fun popTo(index: Int) {
        if (index >= stack.lastIndex) return
        motion = Motion.BACK
        while (stack.lastIndex > index) stack.removeAt(stack.lastIndex)
    }

    private fun replaceTop(entry: ScreenEntry) {
        stack[stack.lastIndex] = entry
    }

    private fun entry(url: String, screen: JSONObject) = ScreenEntry("s${++screens}", url, screen)

    /**
     * Take the back button while there's a screen to pop. Added again on each change, so it comes
     * before Tauri's, which goes back in the webview's history instead.
     */
    private fun syncBack() {
        back.remove()
        back.isEnabled =
            (sheet.isNotEmpty() || stack.size > 1 || firstTab() != null) && view?.visibility == View.VISIBLE
        if (back.isEnabled) {
            (activity as? AppCompatActivity)?.let { owner -> owner.onBackPressedDispatcher.addCallback(owner, back) }
        }
    }

    private fun showHost(visible: Boolean) {
        if (visible) attach().visibility = View.VISIBLE else view?.visibility = View.GONE
        webView()?.let { web ->
            if (visible) {
                if (webAccessibility == null) webAccessibility = web.importantForAccessibility
                web.importantForAccessibility = View.IMPORTANT_FOR_ACCESSIBILITY_NO_HIDE_DESCENDANTS
            } else {
                webAccessibility?.let { web.importantForAccessibility = it }
                webAccessibility = null
            }
        }
        syncBack()
    }

    /** The view the screens are drawn in, over the webview, added the first time it's needed. */
    private fun attach(): ComposeView {
        view?.let { return it }
        val content = activity.findViewById<ViewGroup>(android.R.id.content)
        val compose = ComposeView(activity).apply {
            setContent { ScreensHost(this@NativeScreens) }
        }
        if (webView() == null) {
            // ComponentActivity installs the view-tree owners Compose needs in setContentView.
            activity.setContentView(compose)
        } else {
            content.addView(
                compose,
                ViewGroup.LayoutParams(ViewGroup.LayoutParams.MATCH_PARENT, ViewGroup.LayoutParams.MATCH_PARENT),
            )
        }
        view = compose
        return compose
    }

    private fun openExternally(url: String) {
        val uri = Uri.parse(url)
        if (!isSafeExternalUrl(uri)) {
            Log.w(TAG, "Refused to open URL with disallowed scheme: ${uri.scheme}")
            return
        }
        try {
            activity.startActivity(Intent(Intent.ACTION_VIEW, uri))
        } catch (error: Exception) {
            Log.e(TAG, "Couldn't open $url", error)
        }
    }

    private fun isAppUrl(webView: WebView, url: String): Boolean {
        val page = webView.url?.let { Uri.parse(it) } ?: return false
        val target = Uri.parse(url)
        return target.scheme == page.scheme && target.authority == page.authority
    }

    companion object {
        private const val TAG = "NativeScreens"

        /** How long after the typing stops a search goes. */
        private const val SEARCH_DELAY_MS = 350L

        /**
         * Which of `tabs` a screen at `url` is part of, by its URL: the one marked `selected`, or
         * else the one whose URL is the longest that the path is, or starts with as a directory;
         * or else the first. As the app's browser pages choose.
         */
        fun showingTab(tabs: JSONArray, url: String): String? {
            val all = objects(tabs)
            all.firstOrNull { it.optBoolean("selected") }?.let { return it.optString("url") }
            val path = (Uri.parse(url).path ?: url).trimEnd('/')
            return all.mapNotNull { tab ->
                val tabUrl = tab.optString("url")
                val tabPath = (Uri.parse(tabUrl).path ?: tabUrl).trimEnd('/')
                val matches = path == tabPath || (tabPath.isNotEmpty() && path.startsWith("$tabPath/"))
                if (matches) tabUrl to tabPath.length else null
            }.maxByOrNull { it.second }?.first ?: all.firstOrNull()?.optString("url")
        }
        private const val BOOTSTRAP_PATH = "/_laranative/bootstrap"

        /**
         * The screen a page holds, as the bridge puts it there: `{screen, url}` as JSON, or "". The
         * page's own rendering of it, for browsers, is taken out of the accessibility tree under
         * the phone's, where UI tests (and any service that asks for every view) would find its
         * text first. It stays drawn, for the dev console's preview of the webview.
         */
        private const val PAGE_SCREEN_SCRIPT =
            "(() => { const holder = document.getElementById('laranative-screen'); " +
                "if (!holder) return ''; " +
                "if (document.body) { " +
                "document.body.setAttribute('aria-hidden', 'true'); document.body.inert = true; } " +
                "return holder.textContent; })()"
    }
}
