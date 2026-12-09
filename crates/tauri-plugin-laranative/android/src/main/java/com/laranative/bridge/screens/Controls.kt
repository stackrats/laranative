package com.laranative.bridge.screens

import android.text.format.DateFormat
import androidx.compose.animation.AnimatedContent
import androidx.compose.animation.AnimatedContentTransitionScope.SlideDirection
import androidx.compose.animation.AnimatedVisibility
import androidx.compose.animation.animateColorAsState
import androidx.compose.animation.core.animateFloatAsState
import androidx.compose.animation.expandVertically
import androidx.compose.animation.fadeIn
import androidx.compose.animation.fadeOut
import androidx.compose.animation.shrinkVertically
import androidx.compose.animation.togetherWith
import androidx.compose.foundation.ExperimentalFoundationApi
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.pager.HorizontalPager
import androidx.compose.foundation.pager.rememberPagerState
import androidx.compose.foundation.selection.selectable
import androidx.compose.foundation.selection.selectableGroup
import androidx.compose.foundation.selection.toggleable
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.Remove
import androidx.compose.material3.AlertDialog
import androidx.compose.material3.Checkbox
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.ExposedDropdownMenuBox
import androidx.compose.material3.ExposedDropdownMenuDefaults
import androidx.compose.material3.FilledTonalIconButton
import androidx.compose.material3.FilterChip
import androidx.compose.material3.FilterChipDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.LinearProgressIndicator
import androidx.compose.material3.ListItem
import androidx.compose.material3.ListItemDefaults
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.MenuAnchorType
import androidx.compose.material3.MenuDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.ProgressIndicatorDefaults
import androidx.compose.material3.RadioButton
import androidx.compose.material3.SegmentedButton
import androidx.compose.material3.SegmentedButtonDefaults
import androidx.compose.material3.SelectableDates
import androidx.compose.material3.SingleChoiceSegmentedButtonRow
import androidx.compose.material3.Slider
import androidx.compose.material3.SliderDefaults
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.material3.TextButton
import androidx.compose.material3.TimePicker
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.material3.rememberTimePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.snapshotFlow
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.draw.rotate
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.platform.LocalLayoutDirection
import androidx.compose.ui.platform.testTag
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.error
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.semantics.stateDescription
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.LayoutDirection
import androidx.compose.ui.unit.dp
import com.laranative.bridge.R
import org.json.JSONObject
import java.math.BigDecimal
import java.math.RoundingMode
import java.time.Instant
import java.time.LocalDate
import java.time.LocalDateTime
import java.time.LocalTime
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle
import java.util.Locale
import kotlin.math.roundToInt
import kotlin.math.roundToLong

/*
 * The inputs beyond fields and switches (pickers, choices, a slider, a stepper, dates, chips), and
 * the parts that change on the phone alone: tabs, pages, disclosures, progress and menus.
 *
 * Each input keeps its value in the screen's `values`, by its name, as a submit sends it, and runs
 * its `on` action as soon as it changes (a slider's once it's let go). Each is tagged with its
 * name, as fields are, so UI tests find it by name.
 */

/** `name`'s input changed to `value`: keep it, clear its error, and run its `on`, if it has one. */
private fun changed(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, value: Any) {
    val name = node.optString("name")
    entry.values[name] = value
    entry.errors.remove(name)
    node.optJSONObject("on")?.let { screens.perform(entry, it) }
}

/** What's wrong with an input, under it, as a field shows it. */
@Composable
private fun InputError(error: String?, modifier: Modifier = Modifier) {
    error ?: return
    Text(
        error,
        color = MaterialTheme.colorScheme.error,
        style = MaterialTheme.typography.bodySmall,
        modifier = modifier.padding(horizontal = 16.dp, vertical = 4.dp),
    )
}

/** A choice's icon, if it names one there is. */
private fun choiceIcon(choice: JSONObject): String? = choice.optString("icon").takeIf { namedIcon(it) != null }

/** A picker: the chosen option in a read-only field, which opens a menu of them all. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NodeSelect(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val options = objects(node.optJSONArray("options"))
    val value = entry.values[name] as? String ?: ""
    val chosen = options.firstOrNull { it.optString("value") == value }
    val error = entry.errors[name]
    var expanded by remember { mutableStateOf(false) }
    ExposedDropdownMenuBox(
        expanded = expanded,
        onExpandedChange = { expanded = it && !entry.busy },
        modifier = modifier.fillMaxWidth(),
    ) {
        OutlinedTextField(
            value = chosen?.optString("label").orEmpty(),
            onValueChange = {},
            readOnly = true,
            singleLine = true,
            enabled = !entry.busy,
            modifier = Modifier
                .menuAnchor(MenuAnchorType.PrimaryNotEditable)
                .fillMaxWidth()
                .testTag(name)
                .semantics { if (error != null) error(error) },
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
            leadingIcon = chosen?.let(::choiceIcon)?.let { icon -> { NamedIcon(icon, null) } },
            trailingIcon = { ExposedDropdownMenuDefaults.TrailingIcon(expanded = expanded) },
            isError = error != null,
            supportingText = error?.let { { Text(it) } },
        )
        ExposedDropdownMenu(expanded = expanded, onDismissRequest = { expanded = false }) {
            options.forEach { option ->
                val optionValue = option.optString("value")
                val subtitle = option.optString("subtitle")
                DropdownMenuItem(
                    text = {
                        Column {
                            Text(option.optString("label"))
                            if (subtitle.isNotEmpty()) {
                                Text(
                                    subtitle,
                                    style = MaterialTheme.typography.bodySmall,
                                    color = MaterialTheme.colorScheme.onSurfaceVariant,
                                )
                            }
                        }
                    },
                    leadingIcon = choiceIcon(option)?.let { icon -> { NamedIcon(icon, null) } },
                    trailingIcon = if (optionValue == value) {
                        { Icon(Icons.Filled.Check, contentDescription = stringResource(R.string.laranative_chosen)) }
                    } else {
                        null
                    },
                    onClick = {
                        expanded = false
                        if (optionValue != value) changed(screens, entry, node, optionValue)
                    },
                    contentPadding = ExposedDropdownMenuDefaults.ItemContentPadding,
                )
            }
        }
    }
}

/** A few choices side by side, one of them on: Material's segmented buttons. */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NodeSegmented(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val options = objects(node.optJSONArray("options"))
    val value = entry.values[name] as? String ?: ""
    val error = entry.errors[name]
    Column(modifier.fillMaxWidth()) {
        SingleChoiceSegmentedButtonRow(
            Modifier.fillMaxWidth().testTag(name).semantics { if (error != null) error(error) },
        ) {
            options.forEachIndexed { index, option ->
                val optionValue = option.optString("value")
                val selected = optionValue == value
                val icon = choiceIcon(option)
                SegmentedButton(
                    selected = selected,
                    onClick = { if (!selected) changed(screens, entry, node, optionValue) },
                    shape = SegmentedButtonDefaults.itemShape(index, options.size),
                    enabled = !entry.busy,
                    icon = {
                        SegmentedButtonDefaults.Icon(
                            active = selected,
                            inactiveContent = icon?.let {
                                { NamedIcon(it, null, Modifier.size(SegmentedButtonDefaults.IconSize)) }
                            },
                        )
                    },
                    label = { Text(option.optString("label"), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                )
            }
        }
        InputError(error)
    }
}

/** A box to tick, on a row: tapping anywhere on the row ticks it. */
@Composable
internal fun NodeCheckbox(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val checked = entry.values[name] as? Boolean ?: false
    val error = entry.errors[name]
    Column(modifier.fillMaxWidth()) {
        ListItem(
            modifier = Modifier
                .toggleable(
                    value = checked,
                    enabled = !entry.busy,
                    role = Role.Checkbox,
                    onValueChange = { changed(screens, entry, node, it) },
                )
                .testTag(name)
                .semantics { if (error != null) error(error) },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            leadingContent = { Checkbox(checked = checked, onCheckedChange = null, enabled = !entry.busy) },
            headlineContent = { Text(node.optString("label")) },
            supportingContent = if (node.has("subtitle")) {
                { Text(node.optString("subtitle")) }
            } else {
                null
            },
        )
        InputError(error, Modifier.padding(bottom = 8.dp))
    }
}

/** One of a list, each choice a row of its own with a radio button. */
@Composable
internal fun NodeRadio(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val value = entry.values[name] as? String ?: ""
    val error = entry.errors[name]
    Column(
        modifier
            .fillMaxWidth()
            .selectableGroup()
            .testTag(name)
            .semantics { if (error != null) error(error) },
    ) {
        objects(node.optJSONArray("options")).forEach { option ->
            val optionValue = option.optString("value")
            val selected = optionValue == value
            ListItem(
                modifier = Modifier.selectable(
                    selected = selected,
                    enabled = !entry.busy,
                    role = Role.RadioButton,
                    onClick = { if (!selected) changed(screens, entry, node, optionValue) },
                ),
                colors = ListItemDefaults.colors(containerColor = Color.Transparent),
                leadingContent = { RadioButton(selected = selected, onClick = null, enabled = !entry.busy) },
                headlineContent = { Text(option.optString("label")) },
                supportingContent = if (option.has("subtitle")) {
                    { Text(option.optString("subtitle")) }
                } else {
                    null
                },
                trailingContent = choiceIcon(option)?.let { icon ->
                    { NamedIcon(icon, null, tint = MaterialTheme.colorScheme.onSurfaceVariant) }
                },
            )
        }
        InputError(error, Modifier.padding(bottom = 8.dp))
    }
}

/** `value` as a person reads it: whole numbers without decimals, others with two at most. */
private fun numberText(value: Double): String = if (value == Math.floor(value) && Math.abs(value) < 1e15) {
    value.toLong().toString()
} else {
    BigDecimal.valueOf(value).setScale(2, RoundingMode.HALF_UP).stripTrailingZeros().toPlainString()
}

/**
 * A slider, with its label and the number it's at above it. It moves with the finger, and its `on`
 * runs once it's let go.
 */
@Composable
internal fun NodeSlider(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val min = node.optDouble("min", 0.0)
    val max = node.optDouble("max", 1.0).coerceAtLeast(min)
    val step = node.optDouble("step", 0.0).takeIf { it > 0 && !it.isNaN() }
    val value = ((entry.values[name] as? Number)?.toDouble() ?: min).coerceIn(min, max)
    val label = node.optString("label")
    val error = entry.errors[name]
    val steps = step?.let { ((max - min) / it).roundToInt() - 1 }?.coerceAtLeast(0) ?: 0
    Column(modifier.fillMaxWidth()) {
        Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Text(label, style = MaterialTheme.typography.bodyLarge, modifier = Modifier.weight(1f))
            Text(
                numberText(value) + node.optString("unit"),
                style = MaterialTheme.typography.bodyLarge,
                color = MaterialTheme.colorScheme.primary,
            )
        }
        Slider(
            value = value.toFloat(),
            onValueChange = { moved ->
                // On a step, exactly (a float's 9.999999 is 10), and with no float noise between...
                val snapped = if (step != null) min + ((moved - min) / step).roundToLong() * step else moved.toDouble()
                entry.values[name] = Math.round(snapped.coerceIn(min, max) * 1e6) / 1e6
                entry.errors.remove(name)
            },
            valueRange = min.toFloat()..max.toFloat(),
            steps = steps,
            onValueChangeFinished = { node.optJSONObject("on")?.let { screens.perform(entry, it) } },
            enabled = !entry.busy,
            // A mark for each step, while there are few enough to tell apart...
            colors = if (steps > 20) {
                SliderDefaults.colors(
                    activeTickColor = Color.Transparent,
                    inactiveTickColor = Color.Transparent,
                    disabledActiveTickColor = Color.Transparent,
                    disabledInactiveTickColor = Color.Transparent,
                )
            } else {
                SliderDefaults.colors()
            },
            modifier = Modifier
                .fillMaxWidth()
                .testTag(name)
                .semantics {
                    if (label.isNotEmpty()) contentDescription = label
                    if (error != null) error(error)
                },
        )
        InputError(error)
    }
}

/** A whole number, with − and + either side of it, which stop at its bounds. */
@Composable
internal fun NodeStepper(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val value = (entry.values[name] as? Number)?.toLong() ?: 0L
    val min = if (node.has("min")) node.optLong("min") else Long.MIN_VALUE
    val max = if (node.has("max")) node.optLong("max") else Long.MAX_VALUE
    val step = node.optLong("step", 1L).coerceAtLeast(1L)
    val label = node.optString("label")
    val error = entry.errors[name]
    Column(modifier.fillMaxWidth()) {
        ListItem(
            modifier = Modifier.testTag(name).semantics { if (error != null) error(error) },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            headlineContent = { Text(label) },
            trailingContent = {
                Row(verticalAlignment = Alignment.CenterVertically) {
                    // (Named as iOS's stepper names its buttons, so a UI test taps either by the same
                    // name on both.)
                    FilledTonalIconButton(
                        onClick = { changed(screens, entry, node, (value - step).coerceAtLeast(min)) },
                        enabled = !entry.busy && value > min,
                    ) { Icon(Icons.Filled.Remove, contentDescription = stringResource(R.string.laranative_decrement)) }
                    Text(
                        value.toString(),
                        style = MaterialTheme.typography.titleMedium,
                        textAlign = TextAlign.Center,
                        modifier = Modifier.widthIn(min = 40.dp).semantics { contentDescription = "$label: $value" },
                    )
                    FilledTonalIconButton(
                        onClick = { changed(screens, entry, node, (value + step).coerceAtMost(max)) },
                        enabled = !entry.busy && value < max,
                    ) { Icon(Icons.Filled.Add, contentDescription = stringResource(R.string.laranative_increment)) }
                }
            },
        )
        InputError(error, Modifier.padding(bottom = 8.dp))
    }
}

/** Dates as the phone's language writes them: `8 Dec 2026`, or `Dec 8, 2026`. */
private val DATES = DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)

private fun parseDate(text: String): LocalDate? = runCatching { LocalDate.parse(text.take(10)) }.getOrNull()

private fun parseTime(text: String): LocalTime? = runCatching { LocalTime.parse(text) }.getOrNull()

/** A date as the date picker keeps it: midnight, UTC, in milliseconds. */
private fun utcMillis(date: LocalDate) = date.atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli()

private fun utcDate(millis: Long) = Instant.ofEpochMilli(millis).atZone(ZoneOffset.UTC).toLocalDate()

/** A date, a time, or both, as ISO text, as a person reads them, in the phone's language and clock. */
private fun dateText(value: String, mode: String, is24Hour: Boolean): String {
    val times = DateTimeFormatter.ofPattern(
        DateFormat.getBestDateTimePattern(Locale.getDefault(), if (is24Hour) "Hm" else "hm"),
    )
    return runCatching {
        when (mode) {
            "time" -> times.format(LocalTime.parse(value))
            "datetime" -> LocalDateTime.parse(value).let { "${DATES.format(it)}, ${times.format(it)}" }
            else -> DATES.format(LocalDate.parse(value))
        }
    }.getOrDefault(value)
}

/**
 * A date, a time, or both: a row showing it, which opens Material's date picker, its time picker,
 * or the one then the other. Sends ISO text in the phone's own time: `2026-12-08`, `14:30`, or
 * `2026-12-08T14:30`; `""` before one's chosen.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NodeDate(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val mode = node.optString("mode", "date")
    val value = entry.values[name] as? String ?: ""
    val error = entry.errors[name]
    val label = node.optString("label")
    val is24Hour = DateFormat.is24HourFormat(LocalContext.current)
    val choose = stringResource(R.string.laranative_choose)
    val shown = if (value.isEmpty()) choose else dateText(value, mode, is24Hour)
    // The picker that's open, if one is, and the date a date and time has so far...
    var picking by remember { mutableStateOf<String?>(null) }
    var day by remember { mutableStateOf<LocalDate?>(null) }

    fun choose(text: String) {
        picking = null
        // Nothing earlier than `min` or later than `max`, where they're written as it is...
        val min = node.optString("min").takeIf { it.length == text.length }
        val max = node.optString("max").takeIf { it.length == text.length }
        val bounded = when {
            min != null && text < min -> min
            max != null && text > max -> max
            else -> text
        }
        if (bounded != value) changed(screens, entry, node, bounded)
    }

    Column(modifier.fillMaxWidth()) {
        ListItem(
            modifier = Modifier
                .clickable(enabled = !entry.busy, role = Role.Button, onClickLabel = choose) {
                    picking = if (mode == "time") "time" else "date"
                }
                .testTag(name)
                .semantics { if (error != null) error(error) },
            colors = ListItemDefaults.colors(containerColor = Color.Transparent),
            leadingContent = {
                NamedIcon(
                    if (mode == "time") "clock" else "calendar",
                    null,
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            },
            headlineContent = { Text(label.ifEmpty { shown }) },
            trailingContent = if (label.isNotEmpty()) {
                {
                    Text(
                        shown,
                        style = MaterialTheme.typography.bodyLarge,
                        color = if (value.isEmpty()) {
                            MaterialTheme.colorScheme.onSurfaceVariant
                        } else {
                            MaterialTheme.colorScheme.primary
                        },
                    )
                }
            } else {
                null
            },
        )
        InputError(error, Modifier.padding(bottom = 8.dp))
    }

    when (picking) {
        "date" -> {
            val first = parseDate(node.optString("min"))
            val last = parseDate(node.optString("max"))
            val initial = parseDate(value)
            val today = LocalDate.now()
            // The month it opens on: the date chosen, or today's, if it's allowed...
            var opening = initial ?: today
            if (first != null && opening < first) opening = first
            if (last != null && opening > last) opening = last
            val years = listOfNotNull(first, last, initial, today).map { it.year }
            val state = rememberDatePickerState(
                initialSelectedDateMillis = initial?.let(::utcMillis),
                initialDisplayedMonthMillis = utcMillis(opening),
                yearRange = minOf(first?.year ?: 1900, years.min())..maxOf(last?.year ?: 2100, years.max()),
                selectableDates = remember(first, last) {
                    object : SelectableDates {
                        override fun isSelectableDate(utcTimeMillis: Long): Boolean {
                            val date = utcDate(utcTimeMillis)
                            return (first == null || date >= first) && (last == null || date <= last)
                        }

                        override fun isSelectableYear(year: Int) =
                            (first == null || year >= first.year) && (last == null || year <= last.year)
                    }
                },
            )
            DatePickerDialog(
                onDismissRequest = { picking = null },
                confirmButton = {
                    TextButton(
                        onClick = {
                            val date = state.selectedDateMillis?.let(::utcDate) ?: return@TextButton
                            if (mode == "datetime") {
                                day = date
                                picking = "time"
                            } else {
                                choose(date.toString())
                            }
                        },
                        enabled = state.selectedDateMillis != null,
                    ) {
                        val label = if (mode == "datetime") R.string.laranative_next else R.string.laranative_ok
                        Text(stringResource(label))
                    }
                },
                dismissButton = {
                    TextButton(onClick = { picking = null }) { Text(stringResource(R.string.laranative_cancel)) }
                },
            ) { DatePicker(state) }
        }

        "time" -> {
            val initial = parseTime(if (mode == "datetime") value.substringAfter('T', "") else value)
                ?: LocalTime.now()
            val state = rememberTimePickerState(initial.hour, initial.minute, is24Hour)
            AlertDialog(
                onDismissRequest = { picking = null },
                confirmButton = {
                    TextButton(onClick = {
                        val time = String.format(Locale.ROOT, "%02d:%02d", state.hour, state.minute)
                        if (mode == "datetime") {
                            val date = day ?: parseDate(value) ?: LocalDate.now()
                            choose("${date}T$time")
                        } else {
                            choose(time)
                        }
                    }) { Text(stringResource(R.string.laranative_ok)) }
                },
                dismissButton = {
                    TextButton(onClick = { picking = null }) { Text(stringResource(R.string.laranative_cancel)) }
                },
                text = { TimePicker(state) },
            )
        }
    }
}

/**
 * Choices as filter chips, flowing onto as many lines as they need: any number of them on, or
 * with `single`, one at most.
 */
@OptIn(ExperimentalLayoutApi::class)
@Composable
internal fun NodeChips(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val name = node.optString("name")
    val single = node.optBoolean("single")
    val options = objects(node.optJSONArray("options"))
    val on = when (val value = entry.values[name]) {
        is List<*> -> value.filterIsInstance<String>()
        is String -> listOfNotNull(value.takeIf { it.isNotEmpty() })
        else -> emptyList()
    }
    val error = entry.errors[name]
    Column(modifier.fillMaxWidth()) {
        FlowRow(
            Modifier.fillMaxWidth().testTag(name).semantics { if (error != null) error(error) },
            horizontalArrangement = Arrangement.spacedBy(8.dp),
        ) {
            options.forEach { option ->
                val optionValue = option.optString("value")
                val selected = optionValue in on
                val icon = choiceIcon(option)
                FilterChip(
                    selected = selected,
                    onClick = {
                        val value: Any = if (single) {
                            if (selected) "" else optionValue
                        } else {
                            // In the options' order, as they show...
                            val wanted = if (selected) on - optionValue else on + optionValue
                            options.map { it.optString("value") }.filter { it in wanted }
                        }
                        changed(screens, entry, node, value)
                    },
                    enabled = !entry.busy,
                    label = { Text(option.optString("label")) },
                    leadingIcon = when {
                        selected -> {
                            { Icon(Icons.Filled.Check, null, Modifier.size(FilterChipDefaults.IconSize)) }
                        }

                        icon != null -> {
                            { NamedIcon(icon, null, Modifier.size(FilterChipDefaults.IconSize)) }
                        }

                        else -> null
                    },
                )
            }
        }
        InputError(error)
    }
}

/** How far along something is, as a bar or a circle, sliding to each new value; or, with none, that it's under way. */
@Composable
internal fun NodeProgress(node: JSONObject, modifier: Modifier) {
    val value = if (node.has("value")) node.optDouble("value", 0.0).toFloat().coerceIn(0f, 1f) else null
    val label = node.optString("label")
    val color = tone(node.optString("tone"), MaterialTheme.colorScheme.primary)
    val shown by animateFloatAsState(
        value ?: 0f,
        animationSpec = ProgressIndicatorDefaults.ProgressAnimationSpec,
        label = "progress",
    )
    val caption: @Composable () -> Unit = {
        if (label.isNotEmpty()) {
            Text(label, style = MaterialTheme.typography.bodyMedium, color = MaterialTheme.colorScheme.onSurfaceVariant)
        }
    }
    if (node.optString("style") == "circle") {
        Row(
            modifier,
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(12.dp),
        ) {
            if (value == null) {
                CircularProgressIndicator(color = color)
            } else {
                CircularProgressIndicator(progress = { shown }, color = color)
            }
            caption()
        }
    } else {
        Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(8.dp)) {
            caption()
            if (value == null) {
                LinearProgressIndicator(Modifier.fillMaxWidth(), color = color)
            } else {
                LinearProgressIndicator(progress = { shown }, modifier = Modifier.fillMaxWidth(), color = color)
            }
        }
    }
}

/**
 * What names a tab bar, a pager or a disclosure from one load of its screen to the next, for what
 * the phone keeps of it: its key, its name, or else `fallback`, what it says.
 */
private fun localKey(kind: String, node: JSONObject, fallback: String): String =
    kind + ":" + node.optString("key").ifEmpty { node.optString("name") }.ifEmpty { fallback }

/** A heading that opens to show what's under it, and closes again, on the phone alone. */
@Composable
internal fun NodeDisclosure(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val key = localKey("disclosure", node, node.optString("title"))
    val open = entry.local[key] as? Boolean ?: node.optBoolean("open")
    // The chevron turns down to open: the other way, right to left, where it points left...
    val down = if (LocalLayoutDirection.current == LayoutDirection.Rtl) -90f else 90f
    val turn by animateFloatAsState(if (open) down else 0f, label = "chevron")
    val subtitle = node.optString("subtitle")
    val tapDoes = stringResource(if (open) R.string.laranative_close else R.string.laranative_open)
    val shownAs = stringResource(if (open) R.string.laranative_opened else R.string.laranative_closed)
    val content: @Composable () -> Unit = {
        Column(Modifier.fillMaxWidth()) {
            Row(
                Modifier
                    .fillMaxWidth()
                    .clickable(role = Role.Button, onClickLabel = tapDoes) {
                        entry.local[key] = !open
                    }
                    .semantics { stateDescription = shownAs }
                    .padding(horizontal = 16.dp, vertical = 14.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                Column(Modifier.weight(1f)) {
                    Text(node.optString("title"), style = MaterialTheme.typography.bodyLarge)
                    if (subtitle.isNotEmpty()) {
                        Text(
                            subtitle,
                            style = MaterialTheme.typography.bodyMedium,
                            color = MaterialTheme.colorScheme.onSurfaceVariant,
                        )
                    }
                }
                Icon(
                    Icons.AutoMirrored.Filled.KeyboardArrowRight,
                    contentDescription = null,
                    modifier = Modifier.rotate(turn),
                    tint = MaterialTheme.colorScheme.onSurfaceVariant,
                )
            }
            AnimatedVisibility(
                visible = open,
                enter = expandVertically() + fadeIn(),
                exit = shrinkVertically() + fadeOut(),
            ) {
                Column(
                    Modifier.fillMaxWidth().padding(start = 16.dp, end = 16.dp, bottom = 16.dp),
                    verticalArrangement = Arrangement.spacedBy(8.dp),
                ) {
                    objects(node.optJSONArray("children")).forEach { child -> Node(screens, entry, child) }
                }
            }
        }
    }
    // In a section, a row of it; on its own, a surface of its own, as a section's...
    if (LocalGroup.current != null) {
        Box(modifier.fillMaxWidth()) { content() }
    } else {
        val color = MaterialTheme.colorScheme.surfaceContainer
        Surface(modifier.fillMaxWidth(), shape = RoundedCornerShape(20.dp), color = color) {
            CompositionLocalProvider(LocalGroup provides color, content = content)
        }
    }
}

/**
 * Panes, one showing at a time, with segmented buttons above them to switch, on the phone alone:
 * a named one keeps the showing tab's value in the screen's values, to send.
 */
@OptIn(ExperimentalMaterial3Api::class)
@Composable
internal fun NodeTabs(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val tabs = objects(node.optJSONArray("tabs"))
    if (tabs.isEmpty()) return
    val name = node.optString("name")
    val key = localKey("tabs", node, tabs.joinToString(",") { it.optString("value") })
    val chosen = (if (name.isNotEmpty()) entry.values[name] else entry.local[key]) as? String
        ?: node.optString("value")
    val index = tabs.indexOfFirst { it.optString("value") == chosen }.coerceAtLeast(0)
    Column(modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
        SingleChoiceSegmentedButtonRow(
            Modifier.fillMaxWidth().then(if (name.isNotEmpty()) Modifier.testTag(name) else Modifier),
        ) {
            tabs.forEachIndexed { at, tab ->
                val icon = choiceIcon(tab)
                SegmentedButton(
                    selected = at == index,
                    onClick = {
                        if (at == index) return@SegmentedButton
                        val value = tab.optString("value")
                        if (name.isNotEmpty()) entry.values[name] = value else entry.local[key] = value
                        node.optJSONObject("on")?.let { screens.perform(entry, it) }
                    },
                    shape = SegmentedButtonDefaults.itemShape(at, tabs.size),
                    icon = {
                        SegmentedButtonDefaults.Icon(
                            active = at == index,
                            inactiveContent = icon?.let {
                                { NamedIcon(it, null, Modifier.size(SegmentedButtonDefaults.IconSize)) }
                            },
                        )
                    },
                    label = { Text(tab.optString("label"), maxLines = 1, overflow = TextOverflow.Ellipsis) },
                )
            }
        }
        // The new tab slides in from the side it's on (the left of the last, right to left)...
        AnimatedContent(
            targetState = index,
            transitionSpec = {
                val towards = if (targetState > initialState) SlideDirection.Start else SlideDirection.End
                (slideIntoContainer(towards) { it / 4 } + fadeIn()) togetherWith
                    (slideOutOfContainer(towards) { it / 4 } + fadeOut())
            },
            label = "tabs",
        ) { shown ->
            Column(Modifier.fillMaxWidth(), verticalArrangement = Arrangement.spacedBy(12.dp)) {
                objects(tabs.getOrNull(shown)?.optJSONArray("children")).forEach { child ->
                    Node(screens, entry, child)
                }
            }
        }
    }
}

/**
 * Pages side by side, swiped between, with a dot for each below them, on the phone alone: a named
 * one keeps the showing page's number, from 0, in the screen's values, to send.
 */
@OptIn(ExperimentalFoundationApi::class)
@Composable
internal fun NodePager(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    val pages = objects(node.optJSONArray("pages"))
    if (pages.isEmpty()) return
    val name = node.optString("name")
    val key = localKey("pager", node, pages.size.toString())
    val start = (if (name.isNotEmpty()) entry.values[name] else entry.local[key]) as? Int ?: node.optInt("value", 0)
    val state = rememberPagerState(initialPage = start.coerceIn(0, pages.size - 1)) { pages.size }
    // Where it ends, once a swipe's settled, is what's kept...
    LaunchedEffect(state, name, key) {
        snapshotFlow { state.settledPage }.collect { page ->
            if (name.isNotEmpty()) entry.values[name] = page else entry.local[key] = page
        }
    }
    Column(
        modifier.fillMaxWidth().then(if (name.isNotEmpty()) Modifier.testTag(name) else Modifier),
        verticalArrangement = Arrangement.spacedBy(10.dp),
        horizontalAlignment = Alignment.CenterHorizontally,
    ) {
        HorizontalPager(
            state = state,
            modifier = Modifier.fillMaxWidth().height(node.optDouble("height", 240.0).dp),
            pageSpacing = 12.dp,
        ) { page ->
            Box(Modifier.fillMaxSize()) {
                pages.getOrNull(page)?.let { Node(screens, entry, it, Modifier.fillMaxSize()) }
            }
        }
        if (pages.size > 1) {
            val showing = stringResource(R.string.laranative_page, state.currentPage + 1, pages.size)
            Row(
                Modifier.clearAndSetSemantics { contentDescription = showing },
                horizontalArrangement = Arrangement.spacedBy(6.dp),
                verticalAlignment = Alignment.CenterVertically,
            ) {
                repeat(pages.size) { page ->
                    val current = page == state.currentPage
                    val color by animateColorAsState(
                        if (current) MaterialTheme.colorScheme.primary else MaterialTheme.colorScheme.outlineVariant,
                        label = "dot",
                    )
                    Box(Modifier.size(if (current) 8.dp else 6.dp).clip(CircleShape).background(color))
                }
            }
        }
    }
}

/** A button that opens a menu of actions: with no label, a "more" button of just its icon. */
@Composable
internal fun NodeMenu(screens: NativeScreens, entry: ScreenEntry, node: JSONObject, modifier: Modifier) {
    var open by remember { mutableStateOf(false) }
    val label = node.optString("label")
    val icon = node.optString("icon")
    Box(modifier) {
        if (label.isEmpty()) {
            IconButton(onClick = { open = true }, enabled = !entry.busy) {
                NamedIcon(icon.ifEmpty { "more" }, stringResource(R.string.laranative_more))
            }
        } else {
            OutlinedButton(onClick = { open = true }, enabled = !entry.busy) {
                if (namedIcon(icon) != null) {
                    NamedIcon(icon, null, Modifier.size(18.dp))
                    Spacer(Modifier.width(8.dp))
                }
                Text(label)
            }
        }
        ActionMenu(open, objects(node.optJSONArray("items")), { open = false }) { screens.perform(entry, it) }
    }
}

/** A menu of actions, a menu's or an item's: `danger` ones in red. */
@Composable
internal fun ActionMenu(
    expanded: Boolean,
    items: List<JSONObject>,
    onDismiss: () -> Unit,
    onChoose: (JSONObject) -> Unit,
) {
    DropdownMenu(expanded = expanded, onDismissRequest = onDismiss) {
        items.forEach { item ->
            val color = if (item.optString("tone") == "danger") {
                MaterialTheme.colorScheme.error
            } else {
                MaterialTheme.colorScheme.onSurface
            }
            val icon = item.optString("icon")
            DropdownMenuItem(
                text = { Text(item.optString("label")) },
                onClick = {
                    onDismiss()
                    item.optJSONObject("on")?.let(onChoose)
                },
                leadingIcon = if (namedIcon(icon) != null) {
                    { NamedIcon(icon, null) }
                } else {
                    null
                },
                colors = MenuDefaults.itemColors(textColor = color, leadingIconColor = color),
            )
        }
    }
}
