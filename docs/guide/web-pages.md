# Web pages

Native screens come first, but an app can have web pages too: Vue or React, through Inertia, in the phone's WebView. This page says when you'd want them, and how they fit with screens.

## When you'd want them

- **A chart**, or a layout the screens' parts don't have.
- **A page you already have**, in an app you're bringing to the phone.
- **A website from the same app.** Quest's website, where organisers make quests and see the leaderboard, is Vue, while the app is native screens.

## An app with pages

```sh
laranative new my-app --vue       # or --react
```

The app has Inertia, with Vue (or React) pages in `resources/js/pages`, and the phone app opens on its first page. Building it needs Node.js. `laranative run android` builds the frontend when what it's built from has changed, and the phone app carries `public/`, its build included.

A `--native-only` build has no WebView, so an app that has pages builds with one.

## Screens and pages together

- **They link to each other.** A screen's visit to a route that answers with a page opens the page in the WebView. A page's link to a route that answers with a screen shows the screen, Inertia visits included.
- **Back goes back through both**: through the screens, then to the page before them.
- **One session.** A screen's taps go through the same bridge as the WebView's requests, with the same cookies, so signing in on a page signs in the screens too.

## The phone's features from a page

A page's routes call the phone's features as any handler does. Notes toasts when a note's saved:

```rust title="src/http/handlers/notes.rs"
pub async fn store(Valid(form): Valid<StoreNote>) -> laravel::Result<Redirect> {
    create!(Note { ..form }).await?;

    if laranative::is_available() {
        laranative::dialog::toast("Note saved").await?;
    }

    Ok(Redirect::to("/"))
}
```

What the phone reports later, such as an alert's button, reaches the app's [listeners](events.md) first, and then the page, as a `native-event` DOM event. Notes reloads its props on it:

```ts title="resources/js/pages/Notes.vue"
const reload = () => router.reload();

onMounted(() => document.addEventListener('native-event', reload));
onBeforeUnmount(() => document.removeEventListener('native-event', reload));
```

## What the app does for its pages

- **The status bar follows the page**: light icons when its `<meta name="color-scheme">` says `dark`, or its `theme-color` is dark; dark icons when it says `light`; the system's choice otherwise.
- **Streamed responses work**, such as Laravel's `useStream` and an `EventSource`, from Laravel inside the app.
- **Forms work as they do in a browser**, Inertia's and plain HTML ones, with the app's CSRF check.

## Hot reload

`laranative dev` starts Vite for the phone, so an edit in `resources/` updates the page on the phone as you save, without reloading it. Stop a Vite you started yourself (`npm run dev`) first, as it would send phones to `localhost`. `laranative dev --no-hot` builds the frontend instead, and again before each restart. [Dev mode](dev-mode.md)

## Changing a page once it's out

A new page, or a fix to one, can reach the phones that have the app without a build from the stores: [Updates over the air](updates.md).

## Inspecting a page

The dev console opens Chrome's DevTools on an Android phone's WebView, with its Elements, Console, Network and Sources: [The dev console](dev-console.md#devices).
