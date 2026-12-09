package com.laranative.bridge.screens

import android.graphics.Canvas
import android.graphics.Paint
import android.graphics.Typeface
import android.os.Handler
import android.os.Looper
import android.text.Editable
import android.text.Layout
import android.text.SpannableStringBuilder
import android.text.Spanned
import android.text.TextPaint
import android.text.TextWatcher
import android.text.style.LeadingMarginSpan
import android.text.style.MetricAffectingSpan
import android.text.style.StrikethroughSpan
import android.text.style.StyleSpan
import android.text.style.UnderlineSpan
import android.view.Gravity
import android.widget.EditText
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.rememberScrollState
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.FormatListBulleted
import androidx.compose.material.icons.filled.FormatBold
import androidx.compose.material.icons.filled.FormatItalic
import androidx.compose.material.icons.filled.FormatListNumbered
import androidx.compose.material.icons.filled.FormatStrikethrough
import androidx.compose.material.icons.filled.FormatUnderlined
import androidx.compose.material.icons.filled.Title
import androidx.compose.material3.Icon
import androidx.compose.material3.IconToggleButton
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.OutlinedCard
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.toArgb
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.unit.dp
import androidx.compose.ui.viewinterop.AndroidView
import com.laranative.bridge.R
import org.json.JSONArray
import org.json.JSONObject

/** How long the editor waits after the last keystroke before it saves. */
private const val SAVE_AFTER_MS = 800L

/** The inline marks the toolbar sets, as a delta names them. */
private val INLINE = listOf("bold", "italic", "underline", "strike")

/**
 * Rich text, as a delta (Quill's format, which LaraNative's sync keeps): an Android EditText,
 * with its spans, and a toolbar. It saves by itself a moment after the person stops typing when
 * the screen says how ([NativeScreens.save]), and takes the screen's new value when it loads
 * again only if nothing's been typed since it last saved.
 */
@Composable
internal fun RichTextEditor(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val save = node.optJSONObject("save")
    val error = entry.errors[name]
    // What the toolbar shows as on, for the selection or what's typed next...
    var marks by remember { mutableStateOf(emptySet<String>()) }
    var blocks by remember { mutableStateOf(emptySet<String>()) }
    val holder = remember { EditorHolder() }

    DisposableEffect(Unit) { onDispose { holder.handler.removeCallbacksAndMessages(null) } }

    fun changed(editor: EditText) {
        val delta = toDelta(editor.text).toString()
        entry.values[name] = delta
        entry.errors.remove(name)
        holder.applied = delta
        if (save != null) {
            holder.handler.removeCallbacksAndMessages(null)
            holder.handler.postDelayed({ screens.save(entry, save) }, SAVE_AFTER_MS)
        }
    }

    fun refreshToolbar(editor: EditText) {
        marks = marksAt(editor.text, editor.selectionStart, editor.selectionEnd, holder.typing)
        blocks = blocksAt(editor.text, editor.selectionStart)
    }

    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(4.dp)) {
        OutlinedCard(Modifier.fillMaxWidth()) {
            Row(
                Modifier.fillMaxWidth().horizontalScroll(rememberScrollState()).padding(horizontal = 4.dp),
                horizontalArrangement = Arrangement.spacedBy(2.dp),
            ) {
                val tools: List<Triple<String, ImageVector, Int>> = listOf(
                    Triple("bold", Icons.Filled.FormatBold, R.string.laranative_bold),
                    Triple("italic", Icons.Filled.FormatItalic, R.string.laranative_italic),
                    Triple("underline", Icons.Filled.FormatUnderlined, R.string.laranative_underline),
                    Triple("strike", Icons.Filled.FormatStrikethrough, R.string.laranative_strikethrough),
                )
                tools.forEach { (mark, icon, label) ->
                    IconToggleButton(checked = mark in marks, onCheckedChange = {
                        holder.editor?.let { editor ->
                            toggleMark(editor, mark, holder)
                            changed(editor)
                            refreshToolbar(editor)
                        }
                    }) { Icon(icon, contentDescription = stringResource(label)) }
                }
                val lineTools: List<Triple<String, ImageVector, Int>> = listOf(
                    Triple("header", Icons.Filled.Title, R.string.laranative_heading),
                    Triple("bullet", Icons.AutoMirrored.Filled.FormatListBulleted, R.string.laranative_bulleted_list),
                    Triple("ordered", Icons.Filled.FormatListNumbered, R.string.laranative_numbered_list),
                )
                lineTools.forEach { (kind, icon, label) ->
                    IconToggleButton(checked = kind in blocks, onCheckedChange = {
                        holder.editor?.let { editor ->
                            toggleBlock(editor, kind)
                            changed(editor)
                            refreshToolbar(editor)
                        }
                    }) { Icon(icon, contentDescription = stringResource(label)) }
                }
            }
            val ink = MaterialTheme.colorScheme.onSurface.toArgb()
            val hintColor = MaterialTheme.colorScheme.onSurfaceVariant.toArgb()
            AndroidView(
                modifier = Modifier.fillMaxWidth().testTag(name),
                factory = { context ->
                    RichEditText(context).apply {
                        background = null
                        gravity = Gravity.TOP or Gravity.START
                        minLines = 6
                        setPadding(40, 16, 40, 32)
                        setTextColor(ink)
                        setHintTextColor(hintColor)
                        hint = node.optString("placeholder")
                        // Its name is its test ID, as fields' are (Android's resource ID)...
                        accessibilityDelegate = object : android.view.View.AccessibilityDelegate() {
                            override fun onInitializeAccessibilityNodeInfo(
                                host: android.view.View,
                                info: android.view.accessibility.AccessibilityNodeInfo,
                            ) {
                                super.onInitializeAccessibilityNodeInfo(host, info)
                                info.viewIdResourceName = name
                            }
                        }
                        holder.editor = this
                        holder.loading = true
                        val value = entry.values[name] as? String ?: "[]"
                        text = fromDelta(delta(value))
                        holder.loading = false
                        holder.applied = value
                        addTextChangedListener(object : TextWatcher {
                            private var start = 0
                            private var count = 0

                            override fun beforeTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) = Unit

                            override fun onTextChanged(s: CharSequence?, start: Int, before: Int, count: Int) {
                                this.start = start
                                this.count = count
                            }

                            override fun afterTextChanged(text: Editable) {
                                if (holder.loading) return
                                // Enter on an empty item ends the list, as in Notes (and on iOS)...
                                if (count == 1 && start < text.length && text[start] == '\n') {
                                    val line = lineAt(text, start).first
                                    val item = { span: ListSpan -> text.getSpanStart(span) == line }
                                    if (line == start && text.getSpans(line, line, ListSpan::class.java).any(item)) {
                                        holder.loading = true
                                        text.delete(start, start + 1)
                                        text.getSpans(line, line, ListSpan::class.java).filter(item)
                                            .forEach { text.removeSpan(it) }
                                        holder.loading = false
                                        normalize(text)
                                        changed(this@apply)
                                        refreshToolbar(this@apply)
                                        return
                                    }
                                }
                                // What's typed takes the marks the toolbar shows, and each line keeps
                                // its own heading or list...
                                if (count > 0) typed(text, start, start + count, holder.typing)
                                normalize(text)
                                changed(this@apply)
                                refreshToolbar(this@apply)
                            }
                        })
                        onSelection = {
                            holder.typing = null
                            refreshToolbar(this)
                        }
                    }
                },
                update = { editor ->
                    editor.isEnabled = !entry.busy
                    // The screen loaded again with a value of its own: taken unless it's what's
                    // here already, keeping the cursor where it was...
                    val value = entry.values[name] as? String ?: "[]"
                    // The same note, written another way (as the server writes it), isn't loaded
                    // over what's being typed: loading interrupts the keyboard...
                    if (value != holder.applied &&
                        toDelta(fromDelta(delta(value))).toString() == toDelta(editor.text).toString()
                    ) {
                        holder.applied = value
                    } else if (value != holder.applied) {
                        val selection = editor.selectionStart.coerceAtLeast(0)
                        holder.loading = true
                        editor.text = fromDelta(delta(value))
                        holder.loading = false
                        // What came, as it came: the same value next time isn't loaded again...
                        holder.applied = value
                        editor.setSelection(selection.coerceAtMost(editor.text.length))
                    }
                },
            )
        }
        error?.let { Text(it, color = MaterialTheme.colorScheme.error, style = MaterialTheme.typography.bodySmall) }
    }
}

/** A field's value, the delta's JSON text, as a delta. */
private fun delta(value: Any?): JSONArray = try {
    JSONArray(value as? String ?: "[]")
} catch (_: Exception) {
    JSONArray()
}

/** The editor, and what it knows between keystrokes. */
private class EditorHolder {
    var editor: EditText? = null
    val handler = Handler(Looper.getMainLooper())

    /** Loading a value: not a keystroke. */
    var loading = false

    /** The value last loaded or sent, as JSON text, so the same value isn't loaded over itself. */
    var applied = ""

    /** The marks for what's typed next, when the toolbar's been tapped with nothing selected. */
    var typing: Set<String>? = null
}

/** An EditText that says when its selection moves, which EditText only offers by overriding. */
private class RichEditText(context: android.content.Context) : EditText(context) {
    var onSelection: (() -> Unit)? = null

    override fun onSelectionChanged(selStart: Int, selEnd: Int) {
        super.onSelectionChanged(selStart, selEnd)
        onSelection?.invoke()
    }
}

// A heading: bigger, and bold.
internal class HeaderSpan(val level: Int) : MetricAffectingSpan() {
    private val scale = when (level) {
        1 -> 1.6f
        2 -> 1.35f
        else -> 1.15f
    }

    override fun updateMeasureState(paint: TextPaint) = apply(paint)

    override fun updateDrawState(paint: TextPaint) = apply(paint)

    private fun apply(paint: TextPaint) {
        paint.textSize *= scale
        paint.typeface = Typeface.create(paint.typeface, Typeface.BOLD)
    }
}

// A list item: a bullet, or its number, counted from the items on the lines just before it.
internal class ListSpan(val ordered: Boolean) : LeadingMarginSpan {
    override fun getLeadingMargin(first: Boolean) = 64

    override fun drawLeadingMargin(
        canvas: Canvas,
        paint: Paint,
        x: Int,
        dir: Int,
        top: Int,
        baseline: Int,
        bottom: Int,
        text: CharSequence,
        start: Int,
        end: Int,
        first: Boolean,
        layout: Layout?,
    ) {
        if (!first || text !is Spanned || text.getSpanStart(this) != start) return
        val marker = if (ordered) "${number(text, start)}." else "•"
        canvas.drawText(marker, (x + dir * 16).toFloat(), baseline.toFloat(), paint)
    }

    private fun number(text: Spanned, start: Int): Int {
        var number = 1
        var line = start
        while (line > 0) {
            line = lineAt(text, line - 1).first
            val item = lineSpans(text, line).filterIsInstance<ListSpan>().firstOrNull() ?: break
            if (!item.ordered) break
            number++
        }
        return number
    }
}

/** How a heading or list item covers its line: the line's text, and what's typed at either end. */
private const val LINE = Spanned.SPAN_INCLUSIVE_INCLUSIVE

/** The line `at` is on: where it starts, and where its text ends, before its newline. */
private fun lineAt(text: CharSequence, at: Int): Pair<Int, Int> {
    var start = at.coerceIn(0, text.length)
    while (start > 0 && text[start - 1] != '\n') start--
    var end = start
    while (end < text.length && text[end] != '\n') end++
    return start to end
}

/** Each line of `text`: where it starts, and where its text ends. */
private fun lines(text: CharSequence): List<Pair<Int, Int>> {
    val lines = mutableListOf<Pair<Int, Int>>()
    var start = 0
    for (at in text.indices) {
        if (text[at] == '\n') {
            lines += start to at
            start = at + 1
        }
    }
    lines += start to text.length
    return lines
}

/** The heading and list spans of the line that starts at `start`. */
private fun lineSpans(text: Spanned, start: Int): List<Any> = text.getSpans(start, start, Any::class.java).filter {
    (it is HeaderSpan || it is ListSpan) &&
        text.getSpanStart(it) == start
}

/**
 * Each heading and list item on a line of its own, as the delta keeps them, on each line's
 * newline: after an edit, such as Enter in a list (the new line's an item too) or at the end of a
 * heading (the new line isn't one), or a line joined to the one before.
 */
private fun normalize(text: Editable) {
    val wanted = linkedMapOf<Pair<Int, String>, Any>()
    for (span in text.getSpans(0, text.length, Any::class.java).filter { it is HeaderSpan || it is ListSpan }) {
        val (start, end) = text.getSpanStart(span) to text.getSpanEnd(span)
        text.removeSpan(span)
        if (start < 0) continue
        var line = lineAt(text, start).first
        when (span) {
            is HeaderSpan -> wanted.putIfAbsent(line to "header", HeaderSpan(span.level))

            is ListSpan -> while (true) {
                wanted.putIfAbsent(line to "list", ListSpan(span.ordered))
                val lineEnd = lineAt(text, line).second
                if (lineEnd >= text.length || lineEnd + 1 > end) break
                line = lineEnd + 1
            }
        }
    }
    for ((key, span) in wanted) text.setSpan(span, key.first, lineAt(text, key.first).second, LINE)
}

/** The spans for a delta's inline marks. */
private fun spanFor(mark: String): Any = when (mark) {
    "bold" -> StyleSpan(Typeface.BOLD)
    "italic" -> StyleSpan(Typeface.ITALIC)
    "underline" -> UnderlineSpan()
    else -> StrikethroughSpan()
}

private fun markOf(span: Any): String? = when {
    span is StyleSpan && span.style == Typeface.BOLD -> "bold"
    span is StyleSpan && span.style == Typeface.ITALIC -> "italic"
    span is UnderlineSpan -> "underline"
    span is StrikethroughSpan -> "strike"
    else -> null
}

/**
 * A delta as the editor's text: its marks as spans, and each line's heading or list on the line.
 * The delta's last newline ends its last line, as Quill's and Yjs's do: it isn't a line of its own.
 */
internal fun fromDelta(delta: JSONArray): SpannableStringBuilder {
    val text = SpannableStringBuilder()
    val formats = mutableListOf<Pair<Int, JSONObject>>()
    var line = 0
    for (index in 0 until delta.length()) {
        val op = delta.optJSONObject(index) ?: continue
        val insert = op.optString("insert")
        val attributes = op.optJSONObject("attributes") ?: JSONObject()
        val pieces = insert.split("\n")
        for ((at, piece) in pieces.withIndex()) {
            val start = text.length
            text.append(piece)
            for (mark in INLINE) {
                if (attributes.optBoolean(mark) && piece.isNotEmpty()) {
                    text.setSpan(spanFor(mark), start, text.length, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
                }
            }
            if (at < pieces.size - 1) {
                formats += line to attributes
                text.append('\n')
                line = text.length
            }
        }
    }
    if (text.isNotEmpty() && text.last() == '\n') text.delete(text.length - 1, text.length)
    for ((start, attributes) in formats) {
        if (start > text.length) continue
        val end = lineAt(text, start).second
        val header = attributes.optInt("header", 0)
        if (header in 1..3) text.setSpan(HeaderSpan(header), start, end, LINE)
        when (attributes.optString("list")) {
            "bullet" -> text.setSpan(ListSpan(false), start, end, LINE)
            "ordered" -> text.setSpan(ListSpan(true), start, end, LINE)
        }
    }
    return text
}

/** The editor's text as a delta: each run of the same marks, and each line's newline with its own formatting. */
internal fun toDelta(text: CharSequence): JSONArray {
    val delta = JSONArray()
    val spanned = text as? Spanned
    fun marks(at: Int): JSONObject {
        val attributes = JSONObject()
        spanned?.getSpans(at, at + 1, Any::class.java)?.forEach { span ->
            if (spanned.getSpanStart(span) <= at && spanned.getSpanEnd(span) > at) {
                markOf(span)?.let { attributes.put(it, true) }
            }
        }
        return attributes
    }
    fun lineOf(start: Int): JSONObject {
        val attributes = JSONObject()
        val spans = spanned?.let { lineSpans(it, start) }.orEmpty()
        spans.filterIsInstance<HeaderSpan>().firstOrNull()?.let { attributes.put("header", it.level) }
        spans.filterIsInstance<ListSpan>().firstOrNull()?.let {
            attributes.put("list", if (it.ordered) "ordered" else "bullet")
        }
        return attributes
    }
    fun push(insert: String, attributes: JSONObject) {
        val last = if (delta.length() > 0) delta.getJSONObject(delta.length() - 1) else null
        val same = last != null && insert != "\n" && !last.optString("insert").endsWith("\n") &&
            (last.optJSONObject("attributes")?.toString() ?: "{}") == attributes.toString()
        if (same) {
            last!!.put("insert", last.optString("insert") + insert)
        } else {
            val op = JSONObject().put("insert", insert)
            if (attributes.length() > 0) op.put("attributes", attributes)
            delta.put(op)
        }
    }
    for ((start, end) in lines(text)) {
        var at = start
        while (at < end) {
            val attributes = marks(at)
            val from = at
            while (at < end && marks(at).toString() == attributes.toString()) at++
            push(text.substring(from, at), attributes)
        }
        push("\n", lineOf(start))
    }
    return delta
}

/** The marks the toolbar shows: the selection's, or what's typed next. */
private fun marksAt(text: CharSequence, start: Int, end: Int, typing: Set<String>?): Set<String> {
    typing?.let { return it }
    val spanned = text as? Spanned ?: return emptySet()
    if (text.isEmpty()) return emptySet()
    val from = if (start == end) (start - 1).coerceAtLeast(0) else start
    val to = if (start == end) start.coerceAtLeast(1) else end
    return INLINE.filter { mark ->
        (from until to.coerceAtMost(text.length)).all { at ->
            spanned.getSpans(at, at + 1, Any::class.java).any {
                markOf(it) == mark && spanned.getSpanStart(it) <= at && spanned.getSpanEnd(it) > at
            }
        }
    }.toSet()
}

/** The line formats the toolbar shows: the cursor's line's. */
private fun blocksAt(text: CharSequence, at: Int): Set<String> {
    val spanned = text as? Spanned ?: return emptySet()
    return lineSpans(spanned, lineAt(text, at).first).mapNotNull { span ->
        when (span) {
            is HeaderSpan -> "header"
            is ListSpan -> if (span.ordered) "ordered" else "bullet"
            else -> null
        }
    }.toSet()
}

/** Mark or unmark the selection; with nothing selected, what's typed next. */
private fun toggleMark(editor: EditText, mark: String, holder: EditorHolder) {
    val text = editor.text
    val (start, end) = editor.selectionStart to editor.selectionEnd
    val current = marksAt(text, start, end, holder.typing)
    val on = mark in current
    if (start == end) {
        holder.typing = if (on) current - mark else current + mark
        return
    }
    unmark(text, mark, start, end)
    if (!on) text.setSpan(spanFor(mark), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
}

/** Take `mark` off `start` to `end`, keeping it either side. */
private fun unmark(text: Editable, mark: String, start: Int, end: Int) {
    text.getSpans(start, end, Any::class.java).filter { markOf(it) == mark }.forEach { span ->
        val (from, to) = text.getSpanStart(span) to text.getSpanEnd(span)
        text.removeSpan(span)
        if (from < start) text.setSpan(spanFor(mark), from, start, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
        if (to > end) text.setSpan(spanFor(mark), end, to, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

/** What's just been typed, `start` to `end`: the marks for typing, or those of what's before it. */
private fun typed(text: Editable, start: Int, end: Int, typing: Set<String>?) {
    val wanted = typing ?: marksAt(text, start, start, null)
    for (mark in INLINE) {
        unmark(text, mark, start, end)
        if (mark in wanted) text.setSpan(spanFor(mark), start, end, Spanned.SPAN_EXCLUSIVE_EXCLUSIVE)
    }
}

/** A heading or a list for the lines the selection touches, or none if the cursor's line is one already. */
private fun toggleBlock(editor: EditText, kind: String) {
    val text = editor.text
    val on = kind in blocksAt(text, editor.selectionStart)
    var line = lineAt(text, editor.selectionStart).first
    val last = lineAt(text, editor.selectionEnd).first
    while (true) {
        val end = lineAt(text, line).second
        lineSpans(text, line).forEach { span ->
            val same = if (kind == "header") span is HeaderSpan else span is ListSpan
            if (same) text.removeSpan(span)
        }
        if (!on) {
            val span: Any = when (kind) {
                "header" -> HeaderSpan(1)
                "bullet" -> ListSpan(false)
                else -> ListSpan(true)
            }
            text.setSpan(span, line, end, LINE)
        }
        if (line >= last || end >= text.length) break
        line = end + 1
    }
}
