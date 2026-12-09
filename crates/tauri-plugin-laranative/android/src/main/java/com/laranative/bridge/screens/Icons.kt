package com.laranative.bridge.screens

import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.automirrored.filled.ArrowBack
import androidx.compose.material.icons.automirrored.filled.ArrowForward
import androidx.compose.material.icons.automirrored.filled.KeyboardArrowRight
import androidx.compose.material.icons.automirrored.filled.List
import androidx.compose.material.icons.automirrored.filled.Notes
import androidx.compose.material.icons.automirrored.filled.Send
import androidx.compose.material.icons.filled.Add
import androidx.compose.material.icons.filled.Bolt
import androidx.compose.material.icons.filled.CalendarMonth
import androidx.compose.material.icons.filled.Call
import androidx.compose.material.icons.filled.Check
import androidx.compose.material.icons.filled.CheckCircle
import androidx.compose.material.icons.filled.Close
import androidx.compose.material.icons.filled.ContentCopy
import androidx.compose.material.icons.filled.Delete
import androidx.compose.material.icons.filled.Edit
import androidx.compose.material.icons.filled.Email
import androidx.compose.material.icons.filled.Explore
import androidx.compose.material.icons.filled.Favorite
import androidx.compose.material.icons.filled.FavoriteBorder
import androidx.compose.material.icons.filled.Fingerprint
import androidx.compose.material.icons.filled.Home
import androidx.compose.material.icons.filled.Image
import androidx.compose.material.icons.filled.Info
import androidx.compose.material.icons.filled.LocationOn
import androidx.compose.material.icons.filled.Lock
import androidx.compose.material.icons.filled.LockOpen
import androidx.compose.material.icons.filled.Map
import androidx.compose.material.icons.filled.Menu
import androidx.compose.material.icons.filled.Mic
import androidx.compose.material.icons.filled.MoreVert
import androidx.compose.material.icons.filled.Navigation
import androidx.compose.material.icons.filled.Notifications
import androidx.compose.material.icons.filled.Person
import androidx.compose.material.icons.filled.PhoneAndroid
import androidx.compose.material.icons.filled.PhotoCamera
import androidx.compose.material.icons.filled.Place
import androidx.compose.material.icons.filled.PushPin
import androidx.compose.material.icons.filled.QrCodeScanner
import androidx.compose.material.icons.filled.Refresh
import androidx.compose.material.icons.filled.Schedule
import androidx.compose.material.icons.filled.Search
import androidx.compose.material.icons.filled.Settings
import androidx.compose.material.icons.filled.Share
import androidx.compose.material.icons.filled.Shield
import androidx.compose.material.icons.filled.Star
import androidx.compose.material.icons.filled.Visibility
import androidx.compose.material.icons.filled.Warning
import androidx.compose.material.icons.filled.Wifi
import androidx.compose.material3.Icon
import androidx.compose.material3.LocalContentColor
import androidx.compose.runtime.Composable
import androidx.compose.ui.Modifier
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.vector.ImageVector

/**
 * The symbols screens name, as Material draws them. iOS draws the same names with SF Symbols
 * (see `Icons.swift`), and `laranative::view::icon` lists them.
 */
fun namedIcon(name: String): ImageVector? = when (name) {
    "add" -> Icons.Filled.Add
    "back" -> Icons.AutoMirrored.Filled.ArrowBack
    "bolt" -> Icons.Filled.Bolt
    "calendar" -> Icons.Filled.CalendarMonth
    "call" -> Icons.Filled.Call
    "camera" -> Icons.Filled.PhotoCamera
    "check" -> Icons.Filled.Check
    "check-circle" -> Icons.Filled.CheckCircle
    "chevron-right" -> Icons.AutoMirrored.Filled.KeyboardArrowRight
    "clock" -> Icons.Filled.Schedule
    "close" -> Icons.Filled.Close
    "copy" -> Icons.Filled.ContentCopy
    "delete" -> Icons.Filled.Delete
    "edit" -> Icons.Filled.Edit
    "email" -> Icons.Filled.Email
    "explore" -> Icons.Filled.Explore
    "favorite" -> Icons.Filled.Favorite
    "favorite-outline" -> Icons.Filled.FavoriteBorder
    "fingerprint" -> Icons.Filled.Fingerprint
    "forward" -> Icons.AutoMirrored.Filled.ArrowForward
    "home" -> Icons.Filled.Home
    "image" -> Icons.Filled.Image
    "info" -> Icons.Filled.Info
    "list" -> Icons.AutoMirrored.Filled.List
    "location" -> Icons.Filled.LocationOn
    "lock" -> Icons.Filled.Lock
    "lock-open" -> Icons.Filled.LockOpen
    "map" -> Icons.Filled.Map
    "menu" -> Icons.Filled.Menu
    "mic" -> Icons.Filled.Mic
    "more" -> Icons.Filled.MoreVert
    "navigation" -> Icons.Filled.Navigation
    "note" -> Icons.AutoMirrored.Filled.Notes
    "notifications" -> Icons.Filled.Notifications
    "person" -> Icons.Filled.Person
    "phone" -> Icons.Filled.PhoneAndroid
    "pin" -> Icons.Filled.PushPin
    "place" -> Icons.Filled.Place
    "qr" -> Icons.Filled.QrCodeScanner
    "refresh" -> Icons.Filled.Refresh
    "search" -> Icons.Filled.Search
    "send" -> Icons.AutoMirrored.Filled.Send
    "settings" -> Icons.Filled.Settings
    "share" -> Icons.Filled.Share
    "shield" -> Icons.Filled.Shield
    "star" -> Icons.Filled.Star
    "visibility" -> Icons.Filled.Visibility
    "warning" -> Icons.Filled.Warning
    "wifi" -> Icons.Filled.Wifi
    else -> null
}

/** The symbol `name`, or nothing for a name it doesn't know. */
@Composable
fun NamedIcon(
    name: String,
    description: String?,
    modifier: Modifier = Modifier,
    tint: Color = LocalContentColor.current,
) {
    val vector = namedIcon(name) ?: return
    Icon(vector, contentDescription = description, modifier = modifier, tint = tint)
}
