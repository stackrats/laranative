# Components

Every part a native screen can hold, each with its builder and its template, which make the same thing. Gallery, in LaraNative's `examples/`, shows them all on a phone.

The builders are in `laranative::view`: `use laranative::view::{Screen, item, section, text, visit};`. In Go they're in `laranative.com/go/view`, named in Go's way: `view.Item("The lookout").Subtitle("3 km east")`.

## Text

```rust
text("Your Laravel app, on your phone").headline()
text("Where you've been.").muted()
text("Quest complete").title().center().bold()
text("A long note that goes on and on").lines(2)
text("Saved").tone(Tone::Success)
```

```html
<text headline>Your Laravel app, on your phone</text>
<text muted>Where you've been.</text>
<text title center bold>Quest complete</text>
<text lines="2">A long note that goes on and on</text>
<text tone="success">Saved</text>
```

- Styles: `title` (large), `headline` (a little larger than body text), `caption` (small). Body text without one.
- `lines` is the most it shows, then an ellipsis.
- `animated` counts a number to its new value as the screen loads again: [Keys and animation](native-screens.md#keys-and-animation).

### Markdown

```rust
text("Read **the guide** at [laranative.com](https://laranative.com), or [the lists](/lists).").markdown()
```

```html
<text markdown>Read **the guide** at [laranative.com](https://laranative.com), or [the lists](/lists).</text>
```

Markdown within a line: bold, italic, `code` and links. A link to one of the app's paths opens its screen, and a website's opens the browser.

### Clocks

```rust
countdown(ends_at).title().bold().done("Time's up")
stopwatch(started_at).caption().muted()
```

```html
<countdown until="{{ ends_at }}" title bold done="Time's up"/>
<stopwatch since="{{ started_at }}" caption muted/>
```

The phone keeps a clock ticking, second by second, with nothing sent from the app: the time left until a moment, or the time since one, as `12:04` or `1:02:03`. Times are seconds since 1970. A countdown says `done` once it reaches zero, rather than `0:00`. Clocks take the same styles and tones as text.

### Badges

```rust
badge("New")
badge("Draft").tone(Tone::Muted)
```

```html
<badge>New</badge>
<badge muted>Draft</badge>
```

A short label in a pill, such as a status: in the accent colour unless it says.

## Images and icons

### Images

```rust
image("/photos/1.jpg").aspect(1.5).corner(12.0).alt("The lookout")
image("/people/ada.jpg").circle()
image("/maps/park.png").height(180.0).contain()
image("/photos/3.png").aspect(1.0).alt("Photo 3").on(visit("/photos/3"))
```

```html
<image src="/photos/1.jpg" aspect="1.5" corner="12" alt="The lookout"/>
<image src="/people/ada.jpg" circle/>
<image src="/maps/park.png" height="180" contain/>
<image src="/photos/3.png" aspect="1" alt="Photo 3" visit="/photos/3"/>
```

An image is as wide as there's room for. `src` is one of the app's paths, or a website's image.

| Option | What it does |
| --- | --- |
| `height` | This tall, in points |
| `aspect` | Width over height, such as `1.5` |
| `contain` | All of it shows, rather than filling its frame and cropping what's over |
| `corner` | Rounded corners, of this many points |
| `circle` | Cropped to a circle, as a person's picture |
| `alt` | What screen readers say for it |
| An action | What tapping it does, such as opening the photo |

### Icons

```rust
icon("star").size(24.0).tone(Tone::Accent).label("Favourite")
```

```html
<icon name="star" size="24" tone="accent" label="Favourite"/>
```

One name, drawn by Material's symbols on Android and SF Symbols on iOS. An icon on its own is decoration, which screen readers skip: give one that means something a `label`.

The names: `add`, `back`, `bolt`, `calendar`, `call`, `camera`, `check`, `check-circle`, `chevron-right`, `clock`, `close`, `copy`, `delete`, `edit`, `email`, `explore`, `favorite`, `favorite-outline`, `fingerprint`, `forward`, `home`, `image`, `info`, `list`, `location`, `lock`, `lock-open`, `map`, `menu`, `mic`, `more`, `navigation`, `note`, `notifications`, `person`, `phone`, `pin`, `place`, `qr`, `refresh`, `search`, `send`, `settings`, `share`, `shield`, `star`, `visibility`, `warning` and `wifi`. Icons elsewhere, on items, buttons and tabs, take the same names.

## Layout

### Rows and columns

```rust
row([text("Left"), text("Right")]).spacing(8.0).top()
column([text("One"), text("Two")]).spacing(4.0).center().padding(16.0)
```

```html
<row spacing="8" top>
    <text>Left</text>
    <text>Right</text>
</row>
<column spacing="4" center padding="16">
    <text>One</text>
    <text>Two</text>
</column>
```

A row lines its parts up side by side, at their middles unless it's `top`. A column stacks them, at the start of each line unless it's `center`. Spacing and padding are in points.

Parts of different kinds go into a builder's list as `Node`s:

```rust
row::<Node>([text("4 found").bold().into(), spacer().into(), badge("New").into()])
```

### Cards

```rust
card([text("Starter Quest").headline(), text("4 checkpoints · 15 minutes").muted()]).on(visit("/quests/1"))
```

```html
<card visit="/quests/1">
    <text headline>Starter Quest</text>
    <text muted>4 checkpoints · 15 minutes</text>
</card>
```

Parts on a raised surface, which can be tapped.

### Spacers and dividers

```rust
spacer().size(24.0)
divider()
```

```html
<spacer size="24"/>
<divider/>
```

A spacer is empty space: between parts, this many points, or, in a row, all there is, pushing what follows to the end. A divider is a thin line across.

### Grids

```rust
grid([image("/photos/1.png").aspect(1.0), image("/photos/2.png").aspect(1.0)]).columns(3).spacing(4.0)
```

```html
<grid columns="3" spacing="4">
    <image src="/photos/1.png" aspect="1"/>
    <image src="/photos/2.png" aspect="1"/>
</grid>
```

Parts in a grid, two across unless it says: [Lists and search](lists.md#grids).

## Lists

### Sections and items

```rust
section([
    item("The waterfall").subtitle("1.2 km north").icon("place").on(visit("/waypoints/1")),
    item("Groceries").detail("Pinned"),
])
.title("Nearby")
.footer("Within 5 km of you")
```

```html
<section title="Nearby" footer="Within 5 km of you">
    <item subtitle="1.2 km north" icon="place" visit="/waypoints/1">The waterfall</item>
    <item detail="Pinned">Groceries</item>
</section>
```

A section groups items, switches and fields, as a settings screen does, with a heading above and a note below. An item is a list's row:

| Option | What it does |
| --- | --- |
| `subtitle` | A second line, below the title |
| `detail` | A short value at the end of the row, such as a count or a setting |
| `icon` | An icon at the start of the row |
| An `<image>` inside it | An image at the start of the row, such as a thumbnail |
| `chevron` | Whether to show `›` at the end. Rows that visit somewhere show it unless they say `false` |
| `danger` | In red, as a row that deletes something |
| An action | What tapping it does |
| A `<menu>` and a `<swipe>` inside it | Actions for pressing and holding it, and for swiping it: [Lists and search](lists.md#swipe-actions) |

A thumbnail goes in as an image:

```rust
item("Ada Lovelace").subtitle("Organiser").image(image("/people/ada.jpg").circle())
```

```html
<item subtitle="Organiser">
    Ada Lovelace
    <image src="/people/ada.jpg" circle/>
</item>
```

A section's `more` loads its next rows as it's scrolled to its end: [More as you scroll](lists.md#more-as-you-scroll).

### Empty states

```rust
empty("Nothing to do").icon("check").message("Tap + to add a task.")
empty("No notes yet").button(button("Write one", submit("/notes")))
```

```html
<empty icon="check" title="Nothing to do" message="Tap + to add a task."/>
<empty title="No notes yet">
    <button submit="/notes">Write one</button>
</empty>
```

What a screen with nothing to show says instead, with a button to add the first, if you like.

## Buttons and menus

### Buttons

```rust
button("Save", submit("/settings")).icon("check").full_width()
button("Later", back()).tonal()
button("Details", visit("/quests/1/details")).outlined()
button("Delete", submit("/notes/1").method("delete")).plain().danger()
```

```html
<button icon="check" full-width submit="/settings">Save</button>
<button tonal back>Later</button>
<button outlined visit="/quests/1/details">Details</button>
<button plain danger submit="/notes/1" method="delete">Delete</button>
```

A button is filled unless it says: `tonal` is a softer fill, for a secondary action; `outlined` is just an outline; `plain` is just its label, the least prominent. `danger` makes it red, and `full-width` as wide as the screen. Every button has an action.

### Menus

```rust
menu("More", [
    menu_item("Rename", visit("/notes/1/rename")).icon("edit"),
    menu_item("Delete", submit("/notes/1").method("delete")).danger(),
])
.icon("more")
```

```html
<menu label="More" icon="more">
    <menu-item icon="edit" visit="/notes/1/rename">Rename</menu-item>
    <menu-item danger submit="/notes/1" method="delete">Delete</menu-item>
</menu>
```

A button that opens a menu of actions. With an empty label and an icon, it's just the icon, as a "more" button is.

## Inputs

Inputs send their values with a submit, by their names. [Forms](forms.md) has each, and what it sends.

| Builder | Template | What it is |
| --- | --- | --- |
| `field("email").label("Email").email()` | `<field name="email" label="Email" email/>` | A text field, of any kind |
| `rich_text("body")` | `<richtext name="body"/>` | Rich text, with a toolbar |
| `toggle("digest", "Weekly digest", true)` | `<toggle name="digest" checked>Weekly digest</toggle>` | A switch |
| `checkbox("terms", "I agree", false)` | `<checkbox name="terms">I agree</checkbox>` | A box to tick |
| `select("size", [choice("s", "Small"), choice("m", "Medium")])` | `<select name="size">` with `<choice>`s | A picker |
| `segmented("range", [...])` | `<segmented name="range">` with `<choice>`s | A few choices side by side |
| `radio("plan", [...])` | `<radio name="plan">` with `<choice>`s | One of a list, each a row |
| `chips("tags", [...])` | `<chips name="tags">` with `<choice>`s | Chips, to filter by |
| `slider("distance", 0.0, 50.0)` | `<slider name="distance" min="0" max="50"/>` | A slider |
| `stepper("guests", "Guests", 2)` | `<stepper name="guests" value="2">Guests</stepper>` | A whole number, with − and + |
| `date("day")` | `<date name="day"/>` | A date, a time or both, with the phone's pickers |

## Progress

```rust
progress(0.4).label("Uploading")
progress(1.0).circle().tone(Tone::Success)
spinner().label("Under way")
```

```html
<progress value="0.4">Uploading</progress>
<progress value="1" circle tone="success"/>
<spinner>Under way</spinner>
```

How far along something is, from 0 to 1, as a bar, or a ring with `circle`. A new value slides to its place: give the bar a key, so the phone knows it's the same one when the screen loads again. A spinner says something's under way, for as long as it takes.

## On the phone alone

These switch, open and swipe on the phone, with no request, and keep where they were when the screen loads again.

### Tabs

```rust
tabs([
    tab("list", "List", [text("The waterfall")]).icon("list"),
    tab("map", "Map", [text("A map would be here.")]).icon("map"),
])
.name("view")
.value("map")
```

```html
<tabs name="view" value="map">
    <tab value="list" label="List" icon="list">
        <text>The waterfall</text>
    </tab>
    <tab value="map" label="Map" icon="map">
        <text>A map would be here.</text>
    </tab>
</tabs>
```

Panes, one showing at a time, with a segmented control above them. `value` is the one showing to start with, the first unless it says. Named, a submit sends the value of the one showing. With an action, choosing another runs it. (A tab bar, along the bottom of the app, is something else: [Tabs](navigation.md#tabs).)

### Disclosures

```rust
disclosure("What's this?", [text("It opens and closes on the phone.").muted()]).subtitle("Tap to open")
```

```html
<disclosure title="What's this?" subtitle="Tap to open">
    <text muted>It opens and closes on the phone.</text>
</disclosure>
```

A heading that opens to show what's under it, and closes again. `open` opens it to start with.

### Pagers

```rust
pager([text("One").title(), text("Two").title(), text("Three").title()]).name("page").height(160.0)
```

```html
<pager name="page" height="160">
    <text title>One</text>
    <text title>Two</text>
    <text title>Three</text>
</pager>
```

Pages side by side, swiped between, with a dot for each. They're 240 points tall unless it says. Named, a submit sends the number of the page showing, from 0, and `value` is the page to start on.

## Maps and video

### Maps

```rust
map()
    .zoom(14.0)
    .pin(pin(-36.8485, 174.7622).title("The Sky Tower").subtitle("328 m up").on(visit("/places/1")))
    .pin(pin(-36.8763, 174.7643).title("Maungawhau"))
```

```html
<map zoom="14">
    <pin latitude="-36.8485" longitude="174.7622" subtitle="328 m up" visit="/places/1">The Sky Tower</pin>
    <pin latitude="-36.8763" longitude="174.7643">Maungawhau</pin>
</map>
```

A map with pins, showing them all, unless it's centred somewhere: `.center(-36.8485, 174.7633)` in Rust, or `latitude` and `longitude` on the `<map>`. `zoom` goes from 0, the world, to 20, a building: about 14 shows a neighbourhood. It's 240 points tall unless `height` says. A pin's title shows as it's tapped, and tapping the title runs its action.

iOS draws maps with MapKit, in every app. Android draws them with MapLibre, with OpenFreeMap's maps, which need no key, once the app includes the `maps` module: `laranative plugin add maps`. Without it, the map says how to add it.

### Video

```rust
video("https://example.com/intro.mp4").aspect(1.78).muted()
video(recorded.path.clone()).autoplay().loops()
```

```html
<video src="https://example.com/intro.mp4" aspect="1.78" muted/>
<video src="{{ recorded }}" autoplay loop/>
```

A video, with the phone's own player: a website's, or a file on the phone, such as one the camera recorded. It's 16:9 unless `aspect` says, and plays when it's tapped unless it's `autoplay`. `muted` starts it with no sound, and `loop` (`loops()` in Rust) plays it again from the start when it ends.

iOS plays video with AVKit, in every app. Android plays it with Media3's ExoPlayer, once the app includes the `video` module: `laranative plugin add video`.

## Tones

Text, clocks, icons, badges and progress take a tone: `default`, `muted`, `accent`, `danger`, `success` or `warning`. In a template it's `tone="success"`, or `muted` as a switch; in Rust, `.tone(Tone::Success)`, or `.muted()`. Items, buttons and menu items have `danger`, for what deletes something.
