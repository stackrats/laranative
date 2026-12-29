# Languages

A screen's words are your app's, and LaraNative says its own in the phone's language. This page covers translating your screens, the words LaraNative adds, changing them, and right-to-left languages.

## Your screens' words

Your routes write your screens, so their words are yours to translate, as in any Laravel app: with your language files and Laravel's localisation. The phone app carries `lang/`, as it does your views, and `APP_LOCALE` and `APP_FALLBACK_LOCALE` from your `.env`:

```json title="lang/es.json"
{
    "Your places": "Tus lugares"
}
```

```rust
use laravel::lang;

Screen::new(lang::get!("Your places"))
```

An app with no `lang/` folder is carried without one. Add the folder and build again, and the app has it: there's nothing to turn on. In Laravel Go, `lang/lang.go` builds the files into your app, on the phone as on a server.

Each tap on a native screen tells your app the phone's languages, as a browser does, in the `Accept-Language` header, so the locale middleware you'd use for a website works for the phone too. Pages in the WebView send it as well.

## LaraNative's own words

Where a screen leaves a word out, LaraNative says it, in the phone's language:

- a confirmation's and a prompt's buttons, and an alert's OK;
- a search field's placeholder, a sheet's close button, the date pickers' buttons;
- what the screen reader says for LaraNative's own controls: back, clear the search, a stepper's buttons, the editor's tools, a menu with no label;
- its own messages: a tap the app never answered, a failure your app said nothing about, a screen that couldn't open, with Try again;
- its plugins' words: biometrics' prompt, the scanner's Cancel, the reminders' notification channel.

There are eleven languages: English, Spanish, French, German, Portuguese (Brazil), Italian, Dutch, Japanese, Simplified Chinese, Korean and Arabic. A phone in any other language gets English. The words follow each platform's own apps, so a word may differ between them: Dutch iOS cancels with "Annuleer", Android with "Annuleren".

## Changing a word

Each word has a name, `laranative_…`, the same on both platforms. To say one differently, give that name your own word.

On Android, in a string resource of the app's own, which wins over LaraNative's:

```xml title="native/gen/android/app/src/main/res/values-de/laranative.xml"
<resources>
    <string name="laranative_cancel">Zurück</string>
</resources>
```

On iOS, in a `LaraNative.strings` in that language's folder of the Xcode project:

```text title="native/gen/apple/<app>_iOS/de.lproj/LaraNative.strings"
"laranative_cancel" = "Zurück";
```

Giving every name in a language LaraNative doesn't have adds that language. The English names and where each shows are in the bridge's `values/strings.xml`, in LaraNative's repository.

## Right to left

In Arabic, the screens are mirrored, as Compose and SwiftUI lay them out: from the right, with the back arrow and the chevrons the other way round, and new screens sliding in from the left. Android does it in every app. iOS does it when the app's own language is right to left, so an app in Arabic or Hebrew lists its languages in `CFBundleLocalizations`, in `native/Info.ios.plist`:

```xml title="native/Info.ios.plist"
<key>CFBundleLocalizations</key>
<array>
    <string>en</string>
    <string>ar</string>
</array>
```

That puts iOS's own controls, such as a search's Cancel, in the phone's language too.
