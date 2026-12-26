# Gallery

Every part a native screen can have, a screen for each kind, built with Laravel Rust and
LaraNative. Each is drawn by Jetpack Compose on Android and SwiftUI on iOS, with no WebView.

- **Text**: fields for a name, an email, a phone number, a link, a number, a password and a
  secret, several lines, and the rich text editor, each with the phone's keyboard for it.
- **Inputs**: a picker, a checkbox, a slider, a stepper, and dates and times with the phone's own
  pickers.
- **Choices**: radio buttons, chips, and a segmented control.
- **Feedback**: a bar and a ring that slide to each new value, and a number that counts to it.
- **Panes**: tabs, disclosures and pages, which switch, open and swipe on the phone, with no
  request.
- **Out and about**: the phone's own features while the app's in hand: following where it goes, how
  long the owner was away, the torch, the privacy screen, a PDF in the phone's viewer, and a
  reminder every day or every week.
- **Gestures**: rows swiped from the right for their actions, pressed and held for a menu, and,
  keyed, animated in, out and to the top as the screen loads again.

Each screen's **Send** sends its values to `/echo`, which shows them back on the screen, as the
app gets them. The screens are templates, as pages' views are, in `resources/views/gallery`,
sharing the layout `resources/views/layouts/screen.html`; their routes are
`src/http/handlers/gallery.rs`, and `outside.rs` for Out and about.

## Try it

Run `laranative dev` here and connect LaraNative Dev, or `laranative run android --native-only`
(or `run ios --native-only` on a Mac). [First-time setup](../../README.md#get-started)

The walk-throughs in `.maestro/` tap through every screen and check what each sent, on Android and
iOS alike: `maestro test .maestro/inputs.yaml`, or all of them, on a new build, with
`scripts/e2e-gallery` from the repository's root.
