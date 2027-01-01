package com.laranative.bridge.screens

import android.app.Activity
import android.os.Build
import androidx.activity.compose.BackHandler
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope
import androidx.compose.animation.AnimatedContentTransitionScope.SlideDirection
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.ContentTransform
import androidx.compose.animation.SizeTransform
import androidx.compose.animation.animateContentSize
import androidx.compose.animation.core.MutableTransitionState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.slideInVertically
import androidx.compose.animation.slideOutVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.WindowInsets
import androidx.compose.foundation.layout.WindowInsetsSides
import androidx.compose.foundation.layout.aspectRatio
import androidx.compose.foundation.layout.consumeWindowInsets
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.imePadding
import androidx.compose.foundation.layout.only
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.Search
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Badge
import androidx.compose.material3.BadgedBox
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.ColorScheme
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExtendedFloatingActionButton
import androidx.compose.material3.FilledTonalButton
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LargeTopAppBar
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ModalBottomSheet
import androidx.compose.material3.ModalBottomSheetProperties
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.Scaffold
import androidx.compose.material3.ScaffoldDefaults
import androidx.compose.material3.SearchBarDefaults
import androidx.compose.material3.SnackbarDuration
import androidx.compose.material3.SnackbarHost
import androidx.compose.material3.SnackbarHostState
import androidx.compose.material3.SnackbarResult
import androidx.compose.material3.Surface
import androidx.compose.material3.SwipeToDismissBox
import androidx.compose.material3.SwipeToDismissBoxState
import androidx.compose.material3.SwipeToDismissBoxValue
import androidx.compose.material3.Switch
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TopAppBar
import androidx.compose.material3.TopAppBarDefaults
import androidx.compose.material3.Typography
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.dynamicDarkColorScheme
import androidx.compose.material3.dynamicLightColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.material3.pulltorefresh.PullToRefreshBox
import androidx.compose.material3.rememberModalBottomSheetState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.SideEffect
import androidx.compose.runtime.compositionLocalOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.key
import androidx.compose.runtime.mutableIntStateOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.produceState
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.SaveableStateHolder
import androidx.compose.runtime.saveable.rememberSaveableStateHolder
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.ExperimentalComposeUiApi
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.focus.FocusRequester
import androidx.compose.ui.focus.focusRequester
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.luminance
import androidx.compose.ui.input.nestedscroll.nestedScroll
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.layout.Layout
import androidx.compose.ui.layout.onSizeChanged
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalDensity
import androidx.compose.ui.platform.LocalFocusManager
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.CustomAccessibilityAction
import androidx.compose.ui.semantics.LiveRegionMode
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.customActions
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.liveRegion
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.testTagsAsResourceId
import androidx.compose.ui.semantics.text
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.ImeAction
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.style.TextDirection
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.text.withLink
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.core.view.WindowCompat
import com.laranative.bridge.R
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.first
import org.json.JSONArray
import org.json.JSONObject

/**
 * The screen on top of the stack, sliding in and out as screens come and go. Fields are tagged
 * with their names, as resource IDs, so UI tests (Maestro's `id:`) find them by name on Android
 * as on iOS.
 */
@Composable
fun ScreensHost(screens: NativeScreens) {
    val top = screens.stack.lastOrNull() ?: return
    val holder = rememberSaveableStateHolder()
    // The tab bar, under the screens that have it, which a screen without it covers...
    val tabs = screens.tabBar
    val barShows = tabs != null && top.screen.has("tab_bar")

    // Opaque, in the screen's own background: while one screen fades into the next, the webview
    // underneath, with whatever page it last loaded, mustn't show through...
    ScreenTheme(top.screen) {
        Column(Modifier.fillMaxSize().background(MaterialTheme.colorScheme.background)) {
            // The bar's height is the keyboard's already, when it's up: a screen's fields keep clear of
            // the rest of it, and no more...
            var bar by remember { mutableIntStateOf(0) }
            val under = with(LocalDensity.current) { (if (barShows) bar else 0).toDp() }
            Box(Modifier.weight(1f).consumeWindowInsets(PaddingValues(bottom = under))) {
                CompositionLocalProvider(LocalOverTabBar provides barShows) { Screens(screens, top, holder) }
            }
            AnimatedVisibility(
                visible = barShows,
                modifier = Modifier.onSizeChanged { bar = it.height },
                enter = expandVertically(expandFrom = Alignment.Top),
                exit = shrinkVertically(shrinkTowards = Alignment.Top),
            ) {
                tabs?.let { TabBar(screens, it) }
            }
        }
    }

    Sheet(screens, holder)

    screens.confirming?.let { (entry, action) ->
        ScreenTheme(entry.screen) { Confirm(screens, action.optJSONObject("confirm") ?: JSONObject()) }
    }
    screens.prompting?.let { (entry, action) ->
        ScreenTheme(entry.screen) { Prompt(screens, action.optJSONObject("prompt") ?: JSONObject()) }
    }
}

/** Whether a screen's drawn over the tab bar, which keeps clear of the phone's navigation for it. */
private val LocalOverTabBar = compositionLocalOf { false }

/** The app's tab bar: a tab for each of its main parts, which keep their screens. */
@Composable
private fun TabBar(screens: NativeScreens, tabs: JSONArray) {
    NavigationBar {
        objects(tabs).forEach { tab ->
            val url = tab.optString("url")
            val badge = tab.optString("badge")
            NavigationBarItem(
                selected = url == screens.selectedTab,
                onClick = { screens.selectTab(url) },
                icon = {
                    BadgedBox(badge = { if (badge.isNotEmpty()) Badge { Text(badge) } }) {
                        NamedIcon(tab.optString("icon"), null)
                    }
                },
                label = { Text(tab.optString("label"), maxLines = 1, overflow = TextOverflow.Ellipsis) },
            )
        }
    }
}

/**
 * The sheet, over the screens while one's open: its screens slide in and out in it as the stack's
 * do. Swiping it down closes it; back goes back in it first.
 */
@OptIn(ExperimentalMaterial3Api::class, ExperimentalComposeUiApi::class)
@Composable
private fun Sheet(screens: NativeScreens, holder: SaveableStateHolder) {
    val open = screens.sheet.isNotEmpty()
    val shown = screens.sheet.lastOrNull() ?: screens.closingSheet.lastOrNull() ?: return
    val first = screens.sheet.firstOrNull() ?: screens.closingSheet.first()
    key(first.id) {
        val state = rememberModalBottomSheetState(skipPartiallyExpanded = true)
        // Closed by the app, as a form in it leads back: it slides away, then it's gone...
        LaunchedEffect(open) {
            if (!open) {
                state.hide()
                screens.sheetGone()
            }
        }
        ScreenTheme(shown.screen) {
            ModalBottomSheet(
                onDismissRequest = { if (open) screens.closeSheet() else screens.sheetGone() },
                sheetState = state,
                properties = ModalBottomSheetProperties(shouldDismissOnBackPress = false),
            ) {
                BackHandler(enabled = open) { screens.sheetBack() }
                AnimatedContent(
                    targetState = shown,
                    transitionSpec = { slide(screens.motion) },
                    modifier = Modifier.semantics { testTagsAsResourceId = true },
                    contentKey = { it.id },
                    label = "sheet",
                ) { entry ->
                    holder.SaveableStateProvider(entry.id) {
                        ScreenTheme(entry.screen) { ScreenView(screens, entry, inSheet = true) }
                    }
                }
            }
        }
    }
}

/**
 * How a screen comes in over the last, or goes back to it, or another tab's shows: from the end, and
 * back towards it, which is the left, right to left.
 */
private fun <S> AnimatedContentTransitionScope<S>.slide(motion: Motion): ContentTransform = when (motion) {
    Motion.FORWARD ->
        (slideIntoContainer(SlideDirection.Start) + fadeIn()) togetherWith
            (slideOutOfContainer(SlideDirection.Start) { it / 4 } + fadeOut())

    Motion.BACK ->
        (slideIntoContainer(SlideDirection.End) { it / 4 } + fadeIn()) togetherWith
            (slideOutOfContainer(SlideDirection.End) + fadeOut())

    Motion.FADE -> fadeIn() togetherWith fadeOut()
}

/** The screens, sliding in and out as they come and go. */
@OptIn(ExperimentalComposeUiApi::class)
@Composable
private fun Screens(screens: NativeScreens, top: ScreenEntry, holder: SaveableStateHolder) {
    AnimatedContent(
        targetState = top,
        transitionSpec = { slide(screens.motion) },
        modifier = Modifier.semantics { testTagsAsResourceId = true },
        contentKey = { it.id },
        label = "screens",
    ) { entry ->
        // Each screen keeps its scroll position while others are on top of it...
        holder.SaveableStateProvider(entry.id) {
            ScreenTheme(entry.screen) { ScreenView(screens, entry) }
        }
    }
}

/** The screen's colours: dark or light as it says, or as the phone is, in its accent colour. */
@Composable
private fun ScreenTheme(screen: JSONObject, content: @Composable () -> Unit) {
    val dark = when (screen.optString("scheme")) {
        "dark" -> true
        "light" -> false
        else -> isSystemInDarkTheme()
    }
    val accent = parseColor(screen.optString("accent"))
    val background = parseColor(screen.optString("background"))
    val context = LocalContext.current
    val colors = remember(dark, accent, background) {
        val scheme = when {
            accent != null -> accented(if (dark) darkColorScheme() else lightColorScheme(), accent, dark)

            Build.VERSION.SDK_INT >= Build.VERSION_CODES.S -> if (dark) {
                dynamicDarkColorScheme(
                    context,
                )
            } else {
                dynamicLightColorScheme(context)
            }

            else -> if (dark) darkColorScheme() else lightColorScheme()
        }
        if (background != null) surfaced(scheme, background) else scheme
    }
    SideEffect {
        val window = (context as? Activity)?.window ?: return@SideEffect
        WindowCompat.getInsetsController(window, window.decorView).apply {
            isAppearanceLightStatusBars = !dark
            isAppearanceLightNavigationBars = !dark
        }
    }
    MaterialTheme(colorScheme = colors, typography = TYPOGRAPHY, content = content)
}

/**
 * Material's type, with each paragraph's direction its own words', as Android's own text views
 * take it: right to left, English still reads from the left, its full stop at its end.
 */
private val TYPOGRAPHY = Typography().run {
    fun TextStyle.ownDirection() = copy(textDirection = TextDirection.Content)
    copy(
        displayLarge = displayLarge.ownDirection(),
        displayMedium = displayMedium.ownDirection(),
        displaySmall = displaySmall.ownDirection(),
        headlineLarge = headlineLarge.ownDirection(),
        headlineMedium = headlineMedium.ownDirection(),
        headlineSmall = headlineSmall.ownDirection(),
        titleLarge = titleLarge.ownDirection(),
        titleMedium = titleMedium.ownDirection(),
        titleSmall = titleSmall.ownDirection(),
        bodyLarge = bodyLarge.ownDirection(),
        bodyMedium = bodyMedium.ownDirection(),
        bodySmall = bodySmall.ownDirection(),
        labelLarge = labelLarge.ownDirection(),
        labelMedium = labelMedium.ownDirection(),
        labelSmall = labelSmall.ownDirection(),
    )
}

/** `base`, with `accent` as its primary colour and the colours made from it. */
private fun accented(base: ColorScheme, accent: Color, dark: Boolean): ColorScheme {
    val on = if (accent.luminance() > 0.5f) Color.Black else Color.White
    val container = mix(accent, base.surface, if (dark) 0.3f else 0.18f)
    val onContainer = if (dark) mix(accent, Color.White, 0.75f) else mix(accent, Color.Black, 0.6f)
    return base.copy(
        primary = accent,
        onPrimary = on,
        primaryContainer = container,
        onPrimaryContainer = onContainer,
        secondaryContainer = container,
        onSecondaryContainer = onContainer,
        surfaceTint = accent,
    )
}

/** `base`, on `background`, with its surfaces (groups, cards, bars) shades of it. */
private fun surfaced(base: ColorScheme, background: Color): ColorScheme {
    val on = if (background.luminance() < 0.5f) Color.White else Color.Black
    val shade = { amount: Float -> mix(on, background, amount) }
    return base.copy(
        background = background,
        surface = background,
        surfaceDim = background,
        surfaceBright = shade(0.12f),
        surfaceContainerLowest = background,
        surfaceContainerLow = shade(0.03f),
        surfaceContainer = shade(0.05f),
        surfaceContainerHigh = shade(0.08f),
        surfaceContainerHighest = shade(0.11f),
        surfaceVariant = shade(0.11f),
        outlineVariant = shade(0.18f),
    )
}

private fun mix(a: Color, b: Color, amount: Float) = Color(
    red = a.red * amount + b.red * (1 - amount),
    green = a.green * amount + b.green * (1 - amount),
    blue = a.blue * amount + b.blue * (1 - amount),
)

private fun parseColor(text: String): Color? {
    if (!text.startsWith("#") || (text.length != 7 && text.length != 9)) return null
    return try {
        Color(android.graphics.Color.parseColor(text))
    } catch (error: IllegalArgumentException) {
        null
    }
}

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun ScreenView(screens: NativeScreens, entry: ScreenEntry, inSheet: Boolean = false) {
    val screen = entry.screen
    val index = if (inSheet) screens.sheet.indexOf(entry) else screens.stack.indexOf(entry)
    val root = index <= 0
    val canGoBack = !root || (!inSheet && screens.rootCanGoBack)
    val snackbar = remember { SnackbarHostState() }
    LaunchedEffect(entry.notice) {
        val notice = entry.notice ?: return@LaunchedEffect
        // A message with a button, such as Undo, stays a little longer for it...
        val action = notice.action
        val shown = snackbar.showSnackbar(
            notice.text,
            actionLabel = action?.optString("label"),
            duration = if (action != null) SnackbarDuration.Long else SnackbarDuration.Short,
        )
        if (shown == SnackbarResult.ActionPerformed) action?.optJSONObject("on")?.let { screens.perform(entry, it) }
    }

    // The first screen has a large title that shrinks as it scrolls, as a phone's own apps do, unless
    // it has none, as one that starts with its own heading...
    val large = root && !inSheet && screen.optString("title").isNotBlank()
    val scroll =
        if (large) TopAppBarDefaults.exitUntilCollapsedScrollBehavior() else TopAppBarDefaults.pinnedScrollBehavior()
    val title: @Composable () -> Unit = {
        Text(screen.optString("title"), maxLines = 1, overflow = TextOverflow.Ellipsis)
    }
    val navigation: @Composable () -> Unit = {
        if (inSheet && root) {
            // A sheet's first screen closes it...
            IconButton(onClick = { screens.closeSheet() }) {
                Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.laranative_close))
            }
        } else if (canGoBack) {
            IconButton(onClick = { screens.goBack(entry) }) {
                Icon(Icons.AutoMirrored.Filled.ArrowBack, contentDescription = stringResource(R.string.laranative_back))
            }
        }
    }
    // In a sheet, which is clear of the phone's bars already; over the tab bar, clear of the
    // phone's navigation, which the bar keeps clear of...
    val bars = if (inSheet) WindowInsets(0) else TopAppBarDefaults.windowInsets
    val insets = when {
        inSheet -> WindowInsets(0)

        LocalOverTabBar.current -> ScaffoldDefaults.contentWindowInsets.only(
            WindowInsetsSides.Top + WindowInsetsSides.Horizontal,
        )

        else -> ScaffoldDefaults.contentWindowInsets
    }
    val actions: @Composable RowScope.() -> Unit = {
        objects(screen.optJSONArray("actions")).forEach { button ->
            IconButton(onClick = {
                button.optJSONObject("on")?.let { screens.perform(entry, it) }
            }, enabled = !entry.busy) {
                NamedIcon(button.optString("icon"), button.optString("label"))
            }
        }
    }

    Scaffold(
        modifier = Modifier.nestedScroll(scroll.nestedScrollConnection),
        contentWindowInsets = insets,
        topBar = {
            Column {
                if (large) {
                    LargeTopAppBar(
                        title = title,
                        navigationIcon = navigation,
                        actions = actions,
                        scrollBehavior = scroll,
                    )
                } else {
                    TopAppBar(
                        title = title,
                        navigationIcon = navigation,
                        actions = actions,
                        scrollBehavior = scroll,
                        windowInsets = bars,
                    )
                }
                screen.optJSONObject("search")?.let { SearchField(screens, entry, it) }
            }
        },
        floatingActionButton = {
            screen.optJSONObject("floating")?.let { button ->
                val label = button.optString("label")
                ExtendedFloatingActionButton(
                    text = { Text(label) },
                    icon = { NamedIcon(button.optString("icon"), null) },
                    onClick = { button.optJSONObject("on")?.let { screens.perform(entry, it) } },
                    // Its label's text isn't read out by itself, so the button says it...
                    modifier = Modifier.semantics { contentDescription = label },
                )
            }
        },
        snackbarHost = { SnackbarHost(snackbar) },
    ) { padding ->
        Box(Modifier.padding(padding).consumeWindowInsets(padding).fillMaxSize()) {
            if (screen.optBoolean("refreshable")) {
                PullToRefreshBox(isRefreshing = entry.refreshing, onRefresh = { screens.refresh(entry) }) {
                    Body(screens, entry)
                }
            } else {
                Body(screens, entry)
            }
            if (entry.busy) LinearProgressIndicator(Modifier.fillMaxWidth().align(Alignment.TopCenter))
            screens.connection?.let { status ->
                val failed = status.optString("state") == "failed"
                val statusTitle = when (status.optString("state")) {
                    "failed" -> "The app didn’t build"
                    "building" -> "Rebuilding the app…"
                    else -> "Reconnecting…"
                }
                val message = status.optString("message")
                var expanded by remember { mutableStateOf(false) }
                val firstLine =
                    message.lineSequence().firstOrNull { it.startsWith("error") }
                        ?: message.lineSequence().firstOrNull().orEmpty()
                Surface(
                    Modifier.fillMaxWidth().align(Alignment.TopCenter).semantics {
                        liveRegion =
                            LiveRegionMode.Polite
                    },
                    color =
                    if (failed) {
                        MaterialTheme.colorScheme.errorContainer
                    } else {
                        MaterialTheme.colorScheme.surfaceContainerHigh
                    },
                ) {
                    Column(Modifier.padding(12.dp)) {
                        Text(statusTitle, style = MaterialTheme.typography.titleSmall)
                        if (message.isNotEmpty()) {
                            Text(
                                if (expanded) message.take(2048) else firstLine,
                                maxLines = if (expanded) 8 else 2,
                                overflow = TextOverflow.Ellipsis,
                            )
                        }
                        if (failed && message.contains('\n')) {
                            TextButton(onClick = { expanded = !expanded }) {
                                Text(if (expanded) "Hide build errors" else "Show build errors")
                            }
                        }
                    }
                }
            }
        }
    }
}

/**
 * The colour of the group a node's drawn in (a section, a disclosure), or null on the screen
 * itself: a row that moves with a finger covers what's under it with it.
 */
internal val LocalGroup = compositionLocalOf<Color?> { null }

/** The parts of a section drawn edge to edge, as rows, rather than with room around them. */
private val ROWS = setOf("item", "toggle", "checkbox", "radio", "stepper", "date", "disclosure")

/**
 * One row of a screen's body: a node, or a section's heading, one of its rows, or its footer. A
 * section's rows are rows of the list of their own, so rows added, taken away or moved within it
 * animate as the screen's own parts do.
 */
private class BodyRow(
    val key: String,
    val kind: String,
    val node: JSONObject,
    val gap: Dp,
    val first: Boolean = false,
    val last: Boolean = false,
)

/**
 * The body's rows, each by its node's key (or its place, without one), so that when the screen
 * loads again, the list knows which are the same, which are new and which have gone.
 */
private fun bodyRows(nodes: List<JSONObject>): List<BodyRow> {
    val rows = mutableListOf<BodyRow>()
    val used = HashSet<String>()

    // (Keys are unique among their siblings; one that isn't is made so, as a list needs.)
    fun unique(key: String): String {
        var unique = key
        var count = 1
        while (!used.add(unique)) unique = "$key~${count++}"
        return unique
    }
    nodes.forEachIndexed { index, node ->
        val gap = if (index == 0) 0.dp else 12.dp
        val base = node.optString("key").ifEmpty { "#$index" }
        if (node.optString("type") == "grid") {
            rows += gridRows(node, base, gap, ::unique)
            return@forEachIndexed
        }
        if (node.optString("type") != "section") {
            rows += BodyRow(unique(base), "node", node, gap)
            return@forEachIndexed
        }
        var next = gap
        if (node.has("title")) {
            rows += BodyRow(unique("$base/title"), "title", node, next)
            next = 6.dp
        }
        val children = objects(node.optJSONArray("children"))
        children.forEachIndexed { at, child ->
            val key = unique("$base/" + child.optString("key").ifEmpty { "#$at" })
            rows += BodyRow(key, "row", child, if (at == 0) next else 0.dp, at == 0, at == children.lastIndex)
        }
        if (node.has("footer")) {
            val alone = !node.has("title") && children.isEmpty()
            rows += BodyRow(unique("$base/footer"), "footer", node, if (alone) gap else 6.dp)
        }
        // Its next rows, which load as this comes into view...
        if (node.optString("more").isNotEmpty()) {
            val more = JSONObject().put("url", node.optString("more")).put(
                "section",
                node.optString("key").ifEmpty {
                    "#$index"
                },
            )
            rows += BodyRow(unique("$base/more"), "more", more, 0.dp)
        }
    }
    return rows
}

/** A grid's rows, each a row of the list of their own, so a long grid draws only what shows. */
private fun gridRows(node: JSONObject, base: String, gap: Dp, unique: (String) -> String): List<BodyRow> {
    val columns = node.optInt("columns", 2).coerceAtLeast(1)
    val spacing = node.optDouble("spacing", 8.0)
    return objects(node.optJSONArray("children")).chunked(columns).mapIndexed { at, cells ->
        val row = JSONObject().put("children", JSONArray(cells)).put("columns", columns).put("spacing", spacing)
        BodyRow(unique("$base/#$at"), "grid", row, if (at == 0) gap else spacing.dp)
    }
}

@Composable
private fun Body(screens: NativeScreens, entry: ScreenEntry) {
    val rows = remember(entry.screen) { bodyRows(objects(entry.screen.optJSONArray("body"))) }
    LazyColumn(
        modifier = Modifier.fillMaxSize().imePadding(),
        state = entry.scroll,
        contentPadding = PaddingValues(start = 16.dp, end = 16.dp, top = 8.dp, bottom = 112.dp),
    ) {
        items(rows, key = { it.key }, contentType = { it.kind }) { row ->
            // Rows that come fade in, those that go fade out, and the rest slide to their places...
            Box(Modifier.animateItem().fillMaxWidth().padding(top = row.gap)) {
                when (row.kind) {
                    "title" -> SectionTitle(row.node)
                    "row" -> SectionRow(screens, entry, row.node, row.first, row.last)
                    "footer" -> SectionFooter(row.node)
                    "grid" -> GridRow(screens, entry, row.node)
                    "more" -> MoreRows(screens, entry, row.node)
                    else -> Node(screens, entry, row.node)
                }
            }
        }
    }
}

/** One row of a grid: its cells side by side, each as wide as the others, those it lacks left empty. */
@Composable
private fun GridRow(screens: NativeScreens, entry: ScreenEntry, row: JSONObject) {
    val columns = row.optInt("columns", 2)
    val cells = objects(row.optJSONArray("children"))
    Row(Modifier.fillMaxWidth(), horizontalArrangement = Arrangement.spacedBy(row.optDouble("spacing", 8.0).dp)) {
        for (at in 0 until columns) {
            Box(Modifier.weight(1f)) { cells.getOrNull(at)?.let { Node(screens, entry, it) } }
        }
    }
}

/** A section's next rows, on their way: shown as it comes into view, which loads them. */
@Composable
private fun MoreRows(screens: NativeScreens, entry: ScreenEntry, more: JSONObject) {
    val url = more.optString("url")
    LaunchedEffect(url) { screens.more(entry, more.optString("section"), url) }
    Box(Modifier.fillMaxWidth().padding(16.dp), contentAlignment = Alignment.Center) {
        CircularProgressIndicator(Modifier.size(24.dp), strokeWidth = 2.dp)
    }
}

/** The screen's search field, under its top bar. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SearchField(screens: NativeScreens, entry: ScreenEntry, search: JSONObject) {
    val focus = LocalFocusManager.current
    val placeholder = search.optString("placeholder").ifEmpty { stringResource(R.string.laranative_search) }
    Surface(
        shape = CircleShape,
        color = MaterialTheme.colorScheme.surfaceContainerHigh,
        modifier = Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 8.dp),
    ) {
        SearchBarDefaults.InputField(
            query = entry.searchText,
            onQueryChange = { screens.search(entry, it) },
            onSearch = {
                screens.searchNow(entry)
                focus.clearFocus()
            },
            expanded = false,
            onExpandedChange = {},
            placeholder = { Text(placeholder) },
            leadingIcon = { Icon(Icons.Filled.Search, contentDescription = null) },
            trailingIcon = if (entry.searchText.isNotEmpty()) {
                {
                    IconButton(onClick = {
                        screens.search(entry, "")
                        screens.searchNow(entry)
                    }) { Icon(Icons.Filled.Close, contentDescription = stringResource(R.string.laranative_clear)) }
                }
            } else {
                null
            },
            modifier = Modifier.fillMaxWidth().testTag(search.optString("name")),
        )
    }
}

/** One node of a screen, of whichever type it is; `inRow`, beside others. */
@Composable
internal fun Node(
    screens: NativeScreens,
    entry: ScreenEntry,
    node: JSONObject,
    modifier: Modifier = Modifier,
    inRow: Boolean = false,
) {
    val on = node.optJSONObject("on")
    val tap: (() -> Unit)? = on?.let { { screens.perform(entry, it) } }

    when (node.optString("type")) {
        "text" -> {
            // At the middle or the end of the line, so as wide as it, but for text in a row...
            val width = if (!inRow && node.optString("align") in setOf("center", "end")) {
                Modifier.fillMaxWidth()
            } else {
                Modifier
            }
            if (node.optBoolean("markdown")) {
                MarkdownText(screens, entry, node, modifier.then(width))
            } else if (node.optBoolean("animate")) {
                AnimatedText(node, modifier, width)
            } else {
                NodeText(node, node.optString("text"), modifier.then(width))
            }
        }

        "select" -> NodeSelect(screens, entry, node, modifier)

        "segmented" -> NodeSegmented(screens, entry, node, modifier)

        "checkbox" -> NodeCheckbox(screens, entry, node, modifier)

        "radio" -> NodeRadio(screens, entry, node, modifier)

        "slider" -> NodeSlider(screens, entry, node, modifier)

        "stepper" -> NodeStepper(screens, entry, node, modifier)

        "date" -> NodeDate(screens, entry, node, modifier)

        "chips" -> NodeChips(screens, entry, node, modifier)

        "progress" -> NodeProgress(node, modifier)

        "disclosure" -> NodeDisclosure(screens, entry, node, modifier)

        "tabs" -> NodeTabs(screens, entry, node, modifier)

        "pager" -> NodePager(screens, entry, node, modifier)

        "menu" -> NodeMenu(screens, entry, node, modifier)

        "clock" -> Clock(node, modifier)

        "image" -> NodeImage(node, modifier.fillMaxWidth(), tap = tap)

        // A grid inside something else, such as a card, drawn whole...
        "grid" -> Column(
            modifier.fillMaxWidth(),
            verticalArrangement = Arrangement.spacedBy(node.optDouble("spacing", 8.0).dp),
        ) {
            gridRows(node, "grid", 0.dp) { it }.forEach { row -> GridRow(screens, entry, row.node) }
        }

        "icon" -> NamedIcon(
            node.optString("name"),
            node.optString("label").takeIf { it.isNotEmpty() },
            modifier.size(node.optDouble("size", 24.0).dp),
            tone(node.optString("tone"), MaterialTheme.colorScheme.onSurfaceVariant),
        )

        "row" -> Row(
            modifier = modifier.fillMaxWidth(),
            horizontalArrangement = Arrangement.spacedBy(node.optDouble("spacing", 8.0).dp),
            verticalAlignment = if (node.optString("align") == "top") Alignment.Top else Alignment.CenterVertically,
        ) {
            objects(node.optJSONArray("children")).forEach { child -> RowChild(screens, entry, child) }
        }

        "column" -> Column(
            modifier = modifier.fillMaxWidth().padding(node.optDouble("padding", 0.0).dp),
            verticalArrangement = Arrangement.spacedBy(node.optDouble("spacing", 8.0).dp),
            horizontalAlignment = if (node.optString("align") ==
                "center"
            ) {
                Alignment.CenterHorizontally
            } else {
                Alignment.Start
            },
        ) {
            objects(node.optJSONArray("children")).forEach { child -> Node(screens, entry, child) }
        }

        "card" -> {
            val inner: @Composable ColumnScope.() -> Unit = {
                Column(Modifier.padding(16.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) {
                    objects(node.optJSONArray("children")).forEach { child -> Node(screens, entry, child) }
                }
            }
            val colors = CardDefaults.cardColors(containerColor = MaterialTheme.colorScheme.surfaceContainerHigh)
            if (tap != null) {
                Card(onClick = tap, modifier = modifier.fillMaxWidth(), colors = colors, content = inner)
            } else {
                Card(modifier = modifier.fillMaxWidth(), colors = colors, content = inner)
            }
        }

        "section" -> Section(screens, entry, node, modifier)

        "item" -> Item(screens, entry, node, modifier)

        "button" -> NodeButton(node, modifier, entry.busy, tap ?: {})

        "field" -> Field(entry, node, modifier)

        "richtext" -> RichTextEditor(screens, entry, node, modifier)

        "toggle" -> Toggle(screens, entry, node, modifier)

        "spacer" -> Spacer(modifier.height(node.optDouble("size", 16.0).dp))

        "divider" -> HorizontalDivider(modifier)

        "badge" -> Badge(node, modifier)

        "empty" -> Column(
            modifier = modifier.fillMaxWidth().padding(vertical = 48.dp, horizontal = 24.dp),
            horizontalAlignment = Alignment.CenterHorizontally,
            verticalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            if (node.has(
                    "icon",
                )
            ) {
                NamedIcon(
                    node.optString("icon"),
                    null,
                    Modifier.size(48.dp),
                    MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            Text(node.optString("title"), style = MaterialTheme.typography.titleMedium, textAlign = TextAlign.Center)
            if (node.has("message")) {
                Text(
                    node.optString("message"),
                    style = MaterialTheme.typography.bodyMedium,
                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                    textAlign = TextAlign.Center,
                )
            }
            node.optJSONObject("button")?.let { button -> Node(screens, entry, button, Modifier.padding(top = 8.dp)) }
        }

        // ...and those plugins draw, such as maps and videos.
        else -> NodeFromPlugin(screens, entry, node, modifier)
    }
}

/** A node in a row: text and columns take the room there is, a spacer all of it. */
@Composable
private fun RowScope.RowChild(screens: NativeScreens, entry: ScreenEntry, node: JSONObject) {
    when (node.optString("type")) {
        "spacer" -> Spacer(Modifier.weight(1f))
        "text", "column" -> Node(screens, entry, node, Modifier.weight(1f, fill = false), inRow = true)
        "image" -> NodeImage(node, Modifier.width(node.optDouble("height", 48.0).dp))
        else -> Node(screens, entry, node)
    }
}

@Composable
private fun SectionTitle(node: JSONObject) {
    Text(
        node.optString("title"),
        style = MaterialTheme.typography.labelLarge,
        color = MaterialTheme.colorScheme.primary,
        modifier = Modifier.padding(start = 16.dp, top = 8.dp).semantics { heading() },
    )
}

@Composable
private fun SectionFooter(node: JSONObject) {
    Text(
        node.optString("footer"),
        style = MaterialTheme.typography.bodySmall,
        color = MaterialTheme.colorScheme.onSurfaceVariant,
        modifier = Modifier.padding(horizontal = 16.dp),
    )
}

/** One of a section's parts on the screen's body, on its piece of the section's surface. */
@Composable
private fun SectionRow(screens: NativeScreens, entry: ScreenEntry, child: JSONObject, first: Boolean, last: Boolean) {
    val top = if (first) 20.dp else 0.dp
    val bottom = if (last) 20.dp else 0.dp
    val color = MaterialTheme.colorScheme.surfaceContainer
    Surface(
        shape = RoundedCornerShape(topStart = top, topEnd = top, bottomStart = bottom, bottomEnd = bottom),
        color = color,
        modifier = Modifier.fillMaxWidth(),
    ) {
        CompositionLocalProvider(LocalGroup provides color) {
            Column {
                if (!first) HorizontalDivider(color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f))
                SectionChild(screens, entry, child)
            }
        }
    }
}

@Composable
private fun SectionChild(screens: NativeScreens, entry: ScreenEntry, child: JSONObject) {
    val padded = child.optString("type") !in ROWS
    Node(screens, entry, child, if (padded) Modifier.padding(16.dp) else Modifier)
}

/**
 * Items, switches and fields grouped on a surface, under a heading: one inside another node, such
 * as a card or a tab (the body's own are drawn row by row, by [Body]). Rows with keys keep what's
 * theirs as others come and go, and new ones open in; the surface grows and shrinks to fit.
 */
@Composable
private fun Section(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val color = MaterialTheme.colorScheme.surfaceContainer
    // The keys of the rows drawn last time, so new ones open in, but not those there from the start...
    val drawn = remember { mutableSetOf<String>() }
    val children = objects(node.optJSONArray("children"))
    val keys = children.mapIndexed { index, child -> child.optString("key").ifEmpty { "#$index" } }
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(6.dp)) {
        if (node.has("title")) SectionTitle(node)
        Surface(
            shape = RoundedCornerShape(20.dp),
            color = color,
            modifier = Modifier.fillMaxWidth().animateContentSize(),
        ) {
            CompositionLocalProvider(LocalGroup provides color) {
                Column {
                    children.forEachIndexed { index, child ->
                        key(keys[index]) {
                            val visible = remember {
                                MutableTransitionState(drawn.isEmpty() || keys[index] in drawn || !child.has("key"))
                            }
                            visible.targetState = true
                            AnimatedVisibility(visibleState = visible, enter = expandVertically() + fadeIn()) {
                                Column {
                                    if (index > 0) {
                                        HorizontalDivider(
                                            color = MaterialTheme.colorScheme.outlineVariant.copy(alpha = 0.5f),
                                        )
                                    }
                                    SectionChild(screens, entry, child)
                                }
                            }
                        }
                    }
                }
            }
        }
        if (node.has("footer")) SectionFooter(node)
    }
    SideEffect {
        drawn.clear()
        drawn.addAll(keys)
    }
}

/**
 * A list row: with `swipe`, actions revealed by swiping it, the first from the end and the second
 * from the start; with `menu`, actions to choose from by pressing and holding it.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun Item(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val swipe = objects(node.optJSONArray("swipe"))
    if (swipe.isEmpty()) {
        ItemRow(screens, entry, node, modifier)
        return
    }
    // Which way it's been swiped, once it's let go a third of the way across, or more...
    var swiped by remember { mutableStateOf(SwipeToDismissBoxValue.Settled) }
    // ...in a state that isn't saved, as Material's own is: the list keeps a row's saved state by its
    // key, so a row swiped away and put back by the app (the same key again) would come back swiped,
    // and run its action again.
    val density = LocalDensity.current
    val state = remember {
        SwipeToDismissBoxState(
            SwipeToDismissBoxValue.Settled,
            density,
            { value ->
                if (value != SwipeToDismissBoxValue.Settled) swiped = value
                true
            },
            { distance -> distance * 0.3f },
        )
    }
    val surface = LocalGroup.current ?: MaterialTheme.colorScheme.background
    var width by remember { mutableIntStateOf(0) }
    // A row Material throws to the side (1.3) can stop just short of it, and then never says it's
    // been swiped: where it stops says so.
    LaunchedEffect(state) {
        snapshotFlow {
            val offset = runCatching { state.requireOffset() }.getOrDefault(0f)
            when {
                width == 0 -> SwipeToDismissBoxValue.Settled
                offset <= -width * 0.9f -> SwipeToDismissBoxValue.EndToStart
                offset >= width * 0.9f -> SwipeToDismissBoxValue.StartToEnd
                else -> SwipeToDismissBoxValue.Settled
            }
        }.collect { value ->
            if (value != SwipeToDismissBoxValue.Settled && swiped == SwipeToDismissBoxValue.Settled) swiped = value
        }
    }
    // Swiped: run the action, keeping the row off to the side while the app answers. Its next screen
    // takes the row away, or the row slides back...
    LaunchedEffect(swiped) {
        val direction = swiped
        val action = when (direction) {
            SwipeToDismissBoxValue.EndToStart -> swipe.getOrNull(0)
            SwipeToDismissBoxValue.StartToEnd -> swipe.getOrNull(1)
            SwipeToDismissBoxValue.Settled -> null
        } ?: return@LaunchedEffect
        action.optJSONObject("on")?.let { screens.perform(entry, it) }
        snapshotFlow { entry.busy || screens.confirming != null }.first { !it }
        state.reset()
        swiped = SwipeToDismissBoxValue.Settled
    }
    SwipeToDismissBox(
        state = state,
        modifier = modifier.onSizeChanged { width = it.width }.semantics {
            // ...and for a screen reader, which can't swipe a row, each action's its own.
            customActions = swipe.map { action ->
                CustomAccessibilityAction(action.optString("label")) {
                    action.optJSONObject("on")?.let { screens.perform(entry, it) }
                    true
                }
            }
        },
        enableDismissFromStartToEnd = swipe.size > 1,
        gesturesEnabled = !entry.busy,
        backgroundContent = { SwipeBackground(state, swipe) },
    ) {
        ItemRow(screens, entry, node, Modifier.background(surface))
    }
}

/** What a swipe reveals under its row: the action it runs, in red for a `danger` one. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun SwipeBackground(state: SwipeToDismissBoxState, actions: List<JSONObject>) {
    val direction = state.dismissDirection
    val action = when (direction) {
        SwipeToDismissBoxValue.EndToStart -> actions.getOrNull(0)
        SwipeToDismissBoxValue.StartToEnd -> actions.getOrNull(1)
        SwipeToDismissBoxValue.Settled -> null
    } ?: return
    val danger = action.optString("tone") == "danger"
    val color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.primary
    val ink = if (danger) MaterialTheme.colorScheme.onError else MaterialTheme.colorScheme.onPrimary
    val side = if (direction == SwipeToDismissBoxValue.EndToStart) Alignment.End else Alignment.Start
    Row(
        Modifier.fillMaxSize().background(color).padding(horizontal = 24.dp),
        horizontalArrangement = Arrangement.spacedBy(8.dp, side),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        NamedIcon(action.optString("icon"), null, tint = ink)
        Text(action.optString("label"), color = ink, style = MaterialTheme.typography.labelLarge)
    }
}

@OptIn(ExperimentalFoundationApi::class)
@Composable
private fun ItemRow(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val on = node.optJSONObject("on")
    val danger = node.optString("tone") == "danger"
    val chevron = if (node.has("chevron")) node.optBoolean("chevron") else on?.optString("type") == "visit"
    val largeText = LocalDensity.current.fontScale >= 1.5f
    val detail = node.optString("detail")
    val subtitle = node.optString("subtitle")
    val menu = objects(node.optJSONArray("menu"))
    var menuOpen by remember { mutableStateOf(false) }
    val actions = stringResource(R.string.laranative_actions)
    val tap = when {
        menu.isNotEmpty() -> Modifier.combinedClickable(
            enabled = !entry.busy,
            role = Role.Button,
            onLongClickLabel = actions,
            onLongClick = { menuOpen = true },
            onClick = { on?.let { screens.perform(entry, it) } },
        )

        on != null -> Modifier.clickable(enabled = !entry.busy, role = Role.Button) { screens.perform(entry, on) }

        else -> Modifier
    }
    Box(modifier) {
        ItemContent(node, tap, danger, chevron, largeText, detail, subtitle)
        if (menu.isNotEmpty()) {
            ActionMenu(menuOpen, menu, { menuOpen = false }) { screens.perform(entry, it) }
        }
    }
}

@Composable
private fun ItemContent(
    node: JSONObject,
    modifier: Modifier,
    danger: Boolean,
    chevron: Boolean,
    largeText: Boolean,
    detail: String,
    subtitle: String,
) {
    ListItem(
        modifier = modifier,
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = {
            Text(
                node.optString("title"),
                color = if (danger) MaterialTheme.colorScheme.error else MaterialTheme.colorScheme.onSurface,
                maxLines = if (largeText) Int.MAX_VALUE else 2,
                overflow = TextOverflow.Ellipsis,
            )
        },
        supportingContent = if (subtitle.isNotEmpty() || (largeText && detail.isNotEmpty())) {
            {
                if (subtitle.isNotEmpty()) {
                    Text(
                        subtitle,
                        maxLines = if (largeText) Int.MAX_VALUE else 2,
                        overflow = TextOverflow.Ellipsis,
                    )
                }
                if (largeText && detail.isNotEmpty()) Text(detail)
            }
        } else {
            null
        },
        leadingContent = node.optJSONObject("leading")?.let { leading ->
            {
                if (leading.optString("type") == "image") {
                    NodeImage(leading, Modifier.size(48.dp), RoundedCornerShape(leading.optDouble("corner", 10.0).dp))
                } else {
                    Box(
                        Modifier.size(40.dp).clip(CircleShape).background(MaterialTheme.colorScheme.primaryContainer),
                        contentAlignment = Alignment.Center,
                    ) {
                        NamedIcon(
                            leading.optString("name"),
                            null,
                            Modifier.size(22.dp),
                            MaterialTheme.colorScheme.onPrimaryContainer,
                        )
                    }
                }
            }
        },
        trailingContent = if ((!largeText && detail.isNotEmpty()) || chevron) {
            {
                Row(
                    verticalAlignment = Alignment.CenterVertically,
                    horizontalArrangement = Arrangement.spacedBy(4.dp),
                ) {
                    if (!largeText &&
                        detail.isNotEmpty()
                    ) {
                        Text(
                            detail,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                    if (chevron) {
                        Icon(
                            Icons.AutoMirrored.Filled.KeyboardArrowRight,
                            contentDescription = null,
                            tint = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
            }
        } else {
            null
        },
    )
}

@Composable
private fun NodeButton(node: JSONObject, modifier: Modifier, busy: Boolean, onClick: () -> Unit) {
    val danger = node.optString("tone") == "danger"
    val width = if (node.optBoolean("full")) modifier.fillMaxWidth() else modifier
    val label: @Composable RowScope.() -> Unit = {
        if (node.has("icon")) {
            NamedIcon(node.optString("icon"), null, Modifier.size(18.dp))
            Spacer(Modifier.width(8.dp))
        }
        Text(node.optString("label"))
    }
    val error = MaterialTheme.colorScheme.error
    when (node.optString("style")) {
        "tonal" -> FilledTonalButton(onClick, width, enabled = !busy, content = label)

        "outlined" -> OutlinedButton(
            onClick,
            width,
            enabled = !busy,
            colors = if (danger) {
                ButtonDefaults.outlinedButtonColors(
                    contentColor = error,
                )
            } else {
                ButtonDefaults.outlinedButtonColors()
            },
            content = label,
        )

        "text" -> TextButton(
            onClick,
            width,
            enabled = !busy,
            colors = if (danger) {
                ButtonDefaults.textButtonColors(
                    contentColor = error,
                )
            } else {
                ButtonDefaults.textButtonColors()
            },
            content = label,
        )

        else -> Button(
            onClick,
            width,
            enabled = !busy,
            colors = if (danger) {
                ButtonDefaults.buttonColors(
                    containerColor = error,
                    contentColor = MaterialTheme.colorScheme.onError,
                )
            } else {
                ButtonDefaults.buttonColors()
            },
            content = label,
        )
    }
}

@Composable
private fun Field(entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val input = node.optString("input")
    val error = entry.errors[name]
    OutlinedTextField(
        value = entry.values[name] as? String ?: "",
        onValueChange = {
            entry.values[name] = it
            entry.errors.remove(name)
        },
        // (A screen reader says what's wrong, not only that something is.)
        modifier = modifier.fillMaxWidth().testTag(name).semantics { if (error != null) error(error) },
        enabled = !entry.busy,
        label = if (node.has("label")) {
            { Text(node.optString("label")) }
        } else {
            null
        },
        placeholder = if (node.has("placeholder")) {
            { Text(node.optString("placeholder")) }
        } else {
            null
        },
        isError = error != null,
        supportingText = error?.let { { Text(it) } },
        singleLine = input != "multiline",
        minLines = if (input == "multiline") 3 else 1,
        visualTransformation = if (input == "password" || input == "secret") {
            PasswordVisualTransformation()
        } else {
            androidx.compose.ui.text.input.VisualTransformation.None
        },
        keyboardOptions = KeyboardOptions(
            keyboardType = when (input) {
                "email" -> KeyboardType.Email
                "number" -> KeyboardType.Number
                "password", "secret" -> KeyboardType.Password
                "url" -> KeyboardType.Uri
                "phone" -> KeyboardType.Phone
                else -> KeyboardType.Text
            },
        ),
    )
}

@Composable
private fun Toggle(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val checked = entry.values[name] as? Boolean ?: false
    val change = { value: Boolean ->
        entry.values[name] = value
        node.optJSONObject("on")?.let { screens.perform(entry, it) }
        Unit
    }
    ListItem(
        modifier = modifier.toggleable(
            value = checked,
            enabled = !entry.busy,
            role = Role.Switch,
            onValueChange = change,
        ),
        colors = ListItemDefaults.colors(containerColor = Color.Transparent),
        headlineContent = { Text(node.optString("label")) },
        supportingContent = if (node.has("subtitle")) {
            { Text(node.optString("subtitle")) }
        } else {
            null
        },
        trailingContent = { Switch(checked = checked, onCheckedChange = null, enabled = !entry.busy) },
    )
}

/** A text node's style, tone and weight. */
@Composable
private fun nodeTextStyle(node: JSONObject, digits: Boolean): TextStyle {
    val base = when (node.optString("style")) {
        "title" -> MaterialTheme.typography.headlineSmall
        "headline" -> MaterialTheme.typography.titleMedium
        "caption" -> MaterialTheme.typography.bodySmall
        else -> MaterialTheme.typography.bodyLarge
    }
    // A clock's digits keep their width as they change, so it doesn't jiggle...
    return base.copy(
        fontFeatureSettings = if (digits) "tnum" else base.fontFeatureSettings,
        color = tone(node.optString("tone"), MaterialTheme.colorScheme.onSurface),
        fontWeight = if (node.optBoolean("bold")) FontWeight.Bold else base.fontWeight,
    )
}

/** A text node's text, in its style, tone, weight and alignment: a clock's too. */
@Composable
private fun NodeText(node: JSONObject, text: String, modifier: Modifier, digits: Boolean = false) {
    val heading = node.optString("style") in setOf("title", "headline")
    Text(
        text,
        modifier = if (heading) modifier.semantics { heading() } else modifier,
        style = nodeTextStyle(node, digits),
        textAlign = when (node.optString("align")) {
            "center" -> TextAlign.Center
            "end" -> TextAlign.End
            else -> null
        },
        maxLines = node.optInt("lines", Int.MAX_VALUE).coerceAtLeast(1),
        overflow = TextOverflow.Ellipsis,
    )
}

/** Text that's a number, give or take its separators and a unit or sign, such as `1,204` or `12:04`. */
private fun isNumber(text: String) = text.any { it.isDigit() } && text.all { it.isDigit() || it in " +-.,:%" }

/** A number's value, for which way it changed. */
private fun numberValue(text: String) = text.filter { it.isDigit() || it == '.' || it == '-' }.toDoubleOrNull() ?: 0.0

/**
 * Text that animates as the screen loads again with other text in it: a number rolls to its new
 * value, digit by digit (up as it grows, down as it shrinks), and other text cross-fades.
 */
@Composable
private fun AnimatedText(node: JSONObject, modifier: Modifier, width: Modifier) {
    val text = node.optString("text")
    if (isNumber(text)) {
        RollingNumber(node, text, modifier)
    } else {
        AnimatedContent(
            targetState = text,
            transitionSpec = { fadeIn() togetherWith fadeOut() },
            modifier = modifier,
            label = "text",
        ) { shown -> NodeText(node, shown, width) }
    }
}

@Composable
private fun RollingNumber(node: JSONObject, text: String, modifier: Modifier) {
    val value = numberValue(text)
    // Which way it went, from the number it was...
    val last = remember { doubleArrayOf(value) }
    val rising = remember(text) {
        val up = value >= last[0]
        last[0] = value
        up
    }
    val style = nodeTextStyle(node, digits = true)
    val heading = node.optString("style") in setOf("title", "headline")
    Box(
        modifier.fillMaxWidth().clearAndSetSemantics {
            this.text = AnnotatedString(text)
            if (heading) heading()
        },
        contentAlignment = when (node.optString("align")) {
            "center" -> Alignment.Center
            "end" -> Alignment.CenterEnd
            else -> Alignment.CenterStart
        },
    ) {
        // Each character by its place from the end, the ones first, so a ten's added after the rest
        // (none of them moving, which would hold up their animations), and laid out from the right...
        Layout(
            content = {
                for (place in text.indices) {
                    key(place) {
                        AnimatedContent(
                            targetState = text[text.length - 1 - place],
                            transitionSpec = {
                                val enter = slideInVertically { if (rising) it else -it } + fadeIn()
                                val exit = slideOutVertically { if (rising) -it else it } + fadeOut()
                                (enter togetherWith exit).using(SizeTransform(clip = false))
                            },
                            label = "digit",
                        ) { shown -> Text(shown.toString(), style = style) }
                    }
                }
            },
        ) { measurables, constraints ->
            val placeables = measurables.map { it.measure(constraints.copy(minWidth = 0)) }
            val width = placeables.sumOf { it.width }
            layout(width, placeables.maxOfOrNull { it.height } ?: 0) {
                var x = width
                placeables.forEach { placeable ->
                    x -= placeable.width
                    placeable.place(x, 0)
                }
            }
        }
    }
}

/**
 * A clock that ticks here, second by second: the time left until `until`, or since `since`, in
 * seconds since 1970. A countdown at zero says its `done` text, if it has one.
 */
@Composable
private fun Clock(node: JSONObject, modifier: Modifier) {
    val now by produceState(System.currentTimeMillis() / 1000, node) {
        while (true) {
            delay(1000 - System.currentTimeMillis() % 1000)
            value = System.currentTimeMillis() / 1000
        }
    }
    val counting = node.has("until")
    val seconds = if (counting) node.optLong("until") - now else now - node.optLong("since", now)
    val done = node.optString("done")
    val text = if (counting && seconds <= 0 && done.isNotEmpty()) done else clockText(seconds)
    NodeText(node, text, modifier.fillMaxWidth(), digits = true)
}

/** `seconds` as a clock shows them: `12:04`, or `1:02:03`. */
private fun clockText(seconds: Long): String {
    val total = seconds.coerceAtLeast(0)
    val hours = total / 3600
    val minutes = total / 60 % 60
    val rest = total % 60
    return if (hours > 0) "%d:%02d:%02d".format(hours, minutes, rest) else "%d:%02d".format(minutes, rest)
}

@Composable
private fun Badge(node: JSONObject, modifier: Modifier) {
    val color = tone(node.optString("tone", "accent"), MaterialTheme.colorScheme.primary)
    Surface(shape = CircleShape, color = color.copy(alpha = 0.16f), modifier = modifier) {
        Text(
            node.optString("text"),
            style = MaterialTheme.typography.labelMedium,
            color = color,
            modifier = Modifier.padding(horizontal = 10.dp, vertical = 4.dp),
        )
    }
}

/** An image, from the screen (sent with it) or from a website, filling its frame. */
@Composable
private fun NodeImage(
    node: JSONObject,
    modifier: Modifier,
    shape: androidx.compose.ui.graphics.Shape? = null,
    tap: (() -> Unit)? = null,
) {
    val source = node.optString("src")
    val image by produceState<ImageBitmap?>(Images.cached(source), source) {
        if (value == null) value = Images.load(source)
    }
    val clipShape = shape ?: when {
        node.optBoolean("circle") -> CircleShape
        else -> RoundedCornerShape(node.optDouble("corner", 0.0).dp)
    }
    var framed = modifier.clip(clipShape)
    if (tap != null) framed = framed.clickable(onClick = tap)
    framed = when {
        node.has("height") && shape == null -> framed.height(node.optDouble("height").dp)

        node.has("aspect") -> framed.aspectRatio(node.optDouble("aspect", 1.0).toFloat().coerceIn(0.1f, 10f))

        shape == null -> framed.aspectRatio(
            (
                image?.let {
                    it.width.toFloat() / it.height.coerceAtLeast(1)
                } ?: (4f / 3f)
                ).coerceIn(0.1f, 10f),
        )

        else -> framed
    }
    val loaded = image
    if (loaded == null) {
        Box(framed.background(MaterialTheme.colorScheme.surfaceContainerHighest))
    } else {
        androidx.compose.foundation.Image(
            bitmap = loaded,
            contentDescription = node.optString("alt").takeIf { it.isNotEmpty() },
            modifier = framed,
            contentScale = if (node.optString("fit") == "contain") ContentScale.Fit else ContentScale.Crop,
        )
    }
}

@Composable
private fun Confirm(screens: NativeScreens, confirm: JSONObject) {
    val destructive = confirm.optBoolean("destructive")
    AlertDialog(
        onDismissRequest = { screens.confirmed(false) },
        title = { Text(confirm.optString("title")) },
        text = if (confirm.has("message")) {
            { Text(confirm.optString("message")) }
        } else {
            null
        },
        confirmButton = {
            TextButton(
                onClick = { screens.confirmed(true) },
                colors = if (destructive) {
                    ButtonDefaults.textButtonColors(
                        contentColor = MaterialTheme.colorScheme.error,
                    )
                } else {
                    ButtonDefaults.textButtonColors()
                },
            ) { Text(confirm.optString("button").ifEmpty { stringResource(R.string.laranative_ok) }) }
        },
        dismissButton = {
            TextButton(onClick = { screens.confirmed(false) }) { Text(stringResource(R.string.laranative_cancel)) }
        },
    )
}

/** An alert asking for some words, which the tap sends. */
@Composable
private fun Prompt(screens: NativeScreens, prompt: JSONObject) {
    val value = prompt.optString("value")
    var answer by remember { mutableStateOf(TextFieldValue(value, TextRange(0, value.length))) }
    val focus = remember { FocusRequester() }
    AlertDialog(
        onDismissRequest = { screens.prompted(null) },
        title = { Text(prompt.optString("title")) },
        text = {
            Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
                if (prompt.has("message")) Text(prompt.optString("message"))
                OutlinedTextField(
                    value = answer,
                    onValueChange = { answer = it },
                    placeholder = prompt.optString("placeholder").takeIf { it.isNotEmpty() }?.let { { Text(it) } },
                    singleLine = true,
                    keyboardOptions = KeyboardOptions(imeAction = ImeAction.Done),
                    keyboardActions = KeyboardActions(onDone = { screens.prompted(answer.text) }),
                    modifier = Modifier.fillMaxWidth().focusRequester(focus).testTag(prompt.optString("name")),
                )
            }
        },
        confirmButton = {
            TextButton(onClick = { screens.prompted(answer.text) }) {
                Text(prompt.optString("button").ifEmpty { stringResource(R.string.laranative_ok) })
            }
        },
        dismissButton = {
            TextButton(onClick = { screens.prompted(null) }) { Text(stringResource(R.string.laranative_cancel)) }
        },
    )
    LaunchedEffect(Unit) { focus.requestFocus() }
}

/**
 * A text's Markdown, within a line, as the app's browser pages read it: `**bold**`, `*italic*`,
 * `` `code` `` and `[links](url)`, each link as `link` makes it; anything else as it's written.
 */
internal fun markdown(source: String, link: (String) -> LinkAnnotation, code: SpanStyle): AnnotatedString =
    buildAnnotatedString {
        val open = ArrayDeque<String>()
        var at = 0
        while (at < source.length) {
            val character = source[at]
            // A link: its text, then where it goes...
            if (character == '[') {
                val middle = source.indexOf("](", at + 1)
                val end = if (middle >= 0) source.indexOf(')', middle + 2) else -1
                if (end >= 0 && !source.substring(at + 1, middle).contains('[')) {
                    withLink(link(source.substring(middle + 2, end))) {
                        append(markdown(source.substring(at + 1, middle), link, code))
                    }
                    at = end + 1
                    continue
                }
            }
            if (character == '`') {
                val end = source.indexOf('`', at + 1)
                if (end >= 0) {
                    withStyle(code) { append(source.substring(at + 1, end)) }
                    at = end + 1
                    continue
                }
            }
            // ...and bold and italic, where they open and close.
            val mark = when {
                source.startsWith("**", at) -> "**"
                character == '*' || character == '_' -> character.toString()
                else -> ""
            }
            if (mark.isNotEmpty() && open.lastOrNull() == mark) {
                open.removeLast()
                pop()
                at += mark.length
                continue
            }
            if (mark.isNotEmpty() && source.indexOf(mark, at + mark.length) >= 0) {
                open.addLast(mark)
                pushStyle(
                    if (mark ==
                        "**"
                    ) {
                        SpanStyle(fontWeight = FontWeight.Bold)
                    } else {
                        SpanStyle(fontStyle = FontStyle.Italic)
                    },
                )
                at += mark.length
                continue
            }
            append(character)
            at++
        }
    }

/** Text in Markdown, whose links open the app's screens, or a website's, the browser. */
@Composable
private fun MarkdownText(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val linkColor = MaterialTheme.colorScheme.primary
    val codeBackground = MaterialTheme.colorScheme.surfaceContainerHighest
    val source = node.optString("text")
    val text = remember(source, linkColor, codeBackground) {
        val styles = TextLinkStyles(SpanStyle(color = linkColor, textDecoration = TextDecoration.Underline))
        markdown(
            source,
            { url ->
                LinkAnnotation.Clickable(url, styles) {
                    // A website's, or another app's (mailto:, tel:), rather than one of the app's paths...
                    val outside = !url.startsWith("/") && url.contains(':')
                    screens.perform(entry, JSONObject().put("type", if (outside) "open" else "visit").put("url", url))
                }
            },
            SpanStyle(fontFamily = FontFamily.Monospace, background = codeBackground),
        )
    }
    Text(
        text,
        modifier = modifier,
        style = nodeTextStyle(node, false),
        textAlign = when (node.optString("align")) {
            "center" -> TextAlign.Center
            "end" -> TextAlign.End
            else -> null
        },
        maxLines = node.optInt("lines", Int.MAX_VALUE).coerceAtLeast(1),
        overflow = TextOverflow.Ellipsis,
    )
}

@Composable
internal fun tone(tone: String, default: Color): Color = when (tone) {
    "muted" -> MaterialTheme.colorScheme.onSurfaceVariant

    "accent" -> MaterialTheme.colorScheme.primary

    "danger" -> MaterialTheme.colorScheme.error

    "success" -> if (isSystemInDarkTheme() ||
        MaterialTheme.colorScheme.surface.luminance() < 0.5f
    ) {
        Color(0xFF4ADE80)
    } else {
        Color(0xFF15803D)
    }

    "warning" -> if (MaterialTheme.colorScheme.surface.luminance() < 0.5f) Color(0xFFFBBF24) else Color(0xFFB45309)

    else -> default
}

internal fun objects(array: JSONArray?): List<JSONObject> {
    array ?: return emptyList()
    return (0 until array.length()).mapNotNull { array.optJSONObject(it) }
}
