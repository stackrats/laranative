//! Native screens: a route answers with a [`Screen`] instead of a page, and the phone draws it
//! with its own toolkit, Jetpack Compose on Android and SwiftUI on iOS, with no webview.
//!
//! ```
//! use laranative::view::{Screen, item, section, submit, text, visit};
//!
//! async fn places() -> Screen {
//!     Screen::new("Places")
//!         .action("add", "Drop a waypoint", submit("/waypoints"))
//!         .refreshable()
//!         .child(text("Where you've been.").muted())
//!         .child(section([
//!             item("The waterfall").subtitle("1.2 km north").on(visit("/waypoints/1")),
//!             item("The lookout").subtitle("3 km east").on(visit("/waypoints/2")),
//!         ]).title("Nearby"))
//! }
//! ```
//!
//! **Templates.** A screen can be a view instead, as a page is: [`screen`] renders one from
//! `resources/views`, written as markup whose elements are these builders' nodes. See [`markup`].
//!
//! **Taps are requests.** A tap's [`Action`] goes to the app's routes, as a link or a form would:
//! [`visit`] a screen and it slides in; [`submit`] a screen's fields and their values go as JSON,
//! and the redirect that follows shows where it leads. A route that answers with a page instead
//! shows the page, so native screens and web pages link to each other freely. Failed validation
//! puts its messages under the fields.
//!
//! **Cookies are the app's.** The requests go through the same bridge as the webview's, with the
//! same session, so signing in on a page signs in the native screens too.
//!
//! **Images** from the app's own routes are sent with the screen; others load from the network.
//!
//! In a browser, such as on a computer while developing, a screen shows as a simple page.

use serde::Serialize;
use serde_json::{Value, json};

/// The content type of a screen's JSON.
pub const CONTENT_TYPE: &str = "application/vnd.laranative.screen+json";

/// The header the bridge sends with the requests native screens make, such as a tap's.
pub const SCREEN_REQUEST_HEADER: &str = "x-laranative-screen";

/// The native event a tap on a native screen sends, which the bridge turns into a request. Apps
/// don't need to listen for it.
pub const ACTION: &str = "LaraNative\\View\\Action";

mod controls;
pub mod markup;

pub use markup::MarkupError;

/// Say `event` happened, as the phone says a native event has: the app's listeners hear it, with
/// `payload`, and then the screens showing that reload on it ([`Screen::reload_on`]) load again,
/// keeping what's typed into them. For a change the app makes itself, such as data that came from
/// its server.
///
/// # Errors
///
/// Returns an error when a listener fails. Screens that can't be told, outside a native app, are
/// left as they are.
#[cfg(feature = "laravel-rust")]
pub async fn notify(event: &str, payload: Value) -> laravel::Result<()> {
    crate::NativeEvent { name: event.to_owned(), payload }.dispatch().await?;
    let _ = crate::call("View.Event", json!({ "event": event })).await;
    Ok(())
}

pub use controls::{
    Checkbox, Chips, Choice, DatePicker, Disclosure, Menu, MenuItem, Pager, Progress, Radio, Segmented, Select, Slider,
    Stepper, Tab, Tabs, checkbox, chips, choice, date, disclosure, menu, menu_item, pager, progress, radio, segmented,
    select, slider, spinner, stepper, tab, tabs,
};

/// The colours a component takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Tone {
    #[default]
    Default,
    /// Quieter, for secondary text.
    Muted,
    /// The screen's accent colour.
    Accent,
    Danger,
    Success,
    Warning,
}

impl Tone {
    const fn is_default(&self) -> bool {
        matches!(self, Self::Default)
    }
}

/// A part of a screen: text, an image, a list item, a button, a field, or a layout holding more.
#[derive(Debug, Clone, PartialEq)]
pub struct Node(Value);

impl Node {
    /// The node as the phone receives it.
    pub fn to_json(&self) -> Value {
        self.0.clone()
    }
}

impl Serialize for Node {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// `value`'s fields, tagged with its `type`, and without those left unset.
fn tagged(kind: &str, value: &impl Serialize) -> Node {
    let mut object = match serde_json::to_value(value) {
        Ok(Value::Object(object)) => object,
        _ => serde_json::Map::new(),
    };
    object.retain(|_, value| !value.is_null());
    object.insert("type".to_owned(), Value::String(kind.to_owned()));
    Node(Value::Object(object))
}

macro_rules! node {
    ($($kind:literal => $type:ty),* $(,)?) => {$(
        impl From<$type> for Node {
            fn from(value: $type) -> Self {
                tagged($kind, &value)
            }
        }
    )*};
}

node! {
    "text" => Text,
    "image" => Image,
    "icon" => Icon,
    "row" => Row,
    "column" => Column,
    "grid" => Grid,
    "map" => Map,
    "video" => Video,
    "card" => Card,
    "section" => Section,
    "item" => Item,
    "button" => Button,
    "field" => Field,
    "toggle" => Toggle,
    "spacer" => Spacer,
    "divider" => Divider,
    "badge" => Badge,
    "empty" => Empty,
    "clock" => Clock,
    "richtext" => RichText,
}

fn nodes<N: Into<Node>>(children: impl IntoIterator<Item = N>) -> Vec<Node> {
    children.into_iter().map(Into::into).collect()
}

/// `node`, named by `key` from one load of its screen to the next, such as a row by its record's
/// id. When the screen loads again, the phone sees which keyed parts are the same, which are new
/// and which have gone, and animates them: rows slide in and out, rather than the screen being
/// drawn anew. Keys are unique among their siblings.
pub fn keyed(key: impl Into<String>, node: impl Into<Node>) -> Node {
    let mut node = node.into();
    if let Value::Object(object) = &mut node.0 {
        object.insert("key".to_owned(), Value::String(key.into()));
    }
    node
}

/// A native screen: a title, buttons in its top bar, and a scrolling body.
///
/// Return it from a route, as a page would be.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Screen {
    title: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    actions: Vec<ToolbarButton>,
    body: Vec<Node>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    refreshable: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    floating: Option<ToolbarButton>,
    #[serde(skip_serializing_if = "Option::is_none")]
    scheme: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    accent: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    background: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    reload_on: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    tab_bar: Vec<TabItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    search: Option<Search>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message_action: Option<MessageAction>,
}

/// A button in a screen's top bar, or its floating button.
#[derive(Debug, Clone, Serialize)]
struct ToolbarButton {
    icon: String,
    label: String,
    on: Action,
}

/// The button on a screen's message.
#[derive(Debug, Clone, Serialize)]
struct MessageAction {
    label: String,
    on: Action,
}

/// A screen's [search field](Screen::search), which [`search`] makes.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Search {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
}

/// A [search field](Screen::search), whose text the screen gets in its query string as `name`,
/// such as `q`.
pub fn search(name: impl Into<String>) -> Search {
    Search { name: name.into(), placeholder: None, value: None }
}

impl Search {
    /// What it says while it's empty, such as "Find a quest".
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// What's in it as the screen opens: what was searched for, from the query string.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        let value = value.into();
        self.value = (!value.is_empty()).then_some(value);
        self
    }
}

/// One of a [tab bar](Screen::tab_bar)'s tabs, which [`tab_item`] makes.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct TabItem {
    icon: String,
    label: String,
    url: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    badge: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    selected: bool,
}

/// A tab of a [tab bar](Screen::tab_bar): its [`icon`], its label, and the URL of its first
/// screen.
pub fn tab_item(icon: impl Into<String>, label: impl Into<String>, url: impl Into<String>) -> TabItem {
    TabItem { icon: icon.into(), label: label.into(), url: url.into(), badge: None, selected: false }
}

impl TabItem {
    /// A badge on its icon, such as how many are new: a number, or a word. Nothing for an empty
    /// one.
    pub fn badge(mut self, badge: impl Into<String>) -> Self {
        let badge = badge.into();
        self.badge = (!badge.is_empty()).then_some(badge);
        self
    }

    /// The tab this screen is part of, where its path doesn't say: a screen at `/quests/3`, say,
    /// that belongs to the tab at `/`.
    pub const fn selected(mut self) -> Self {
        self.selected = true;
        self
    }
}

impl Screen {
    pub fn new(title: impl Into<String>) -> Self {
        Self {
            title: title.into(),
            actions: Vec::new(),
            body: Vec::new(),
            refreshable: false,
            floating: None,
            scheme: None,
            accent: None,
            background: None,
            reload_on: Vec::new(),
            message: None,
            tab_bar: Vec::new(),
            search: None,
            message_action: None,
        }
    }

    /// Add `node` to the body, below what's there.
    pub fn child(mut self, node: impl Into<Node>) -> Self {
        self.body.push(node.into());
        self
    }

    /// Add `nodes` to the body, below what's there.
    pub fn children<N: Into<Node>>(mut self, nodes: impl IntoIterator<Item = N>) -> Self {
        self.body.extend(nodes.into_iter().map(Into::into));
        self
    }

    /// A button in the top bar, drawn as the [`icon`] `icon`; `label` is what screen readers say.
    pub fn action(mut self, icon: impl Into<String>, label: impl Into<String>, on: Action) -> Self {
        self.actions.push(ToolbarButton { icon: icon.into(), label: label.into(), on });
        self
    }

    /// The screen's main action, as a button floating over its corner.
    pub fn floating(mut self, icon: impl Into<String>, label: impl Into<String>, on: Action) -> Self {
        self.floating = Some(ToolbarButton { icon: icon.into(), label: label.into(), on });
        self
    }

    /// The app's tab bar, along the bottom of the screen: its main parts, each a tab with screens
    /// of its own, as the phone's own apps have. A tab keeps its screens, and where they were
    /// scrolled to, while another shows; tapping the one showing goes back to its first screen.
    ///
    /// The bar shows on the screens that have it, so give it to each screen that's part of a tab,
    /// as a template's layout does; a screen without it, such as an editor, covers it. The tab
    /// showing is the one [`selected`](TabItem::selected), or else the one whose URL the screen's
    /// path starts with.
    ///
    /// ```
    /// use laranative::view::{Screen, tab_item};
    ///
    /// Screen::new("Quests").tab_bar([
    ///     tab_item("map", "Quests", "/"),
    ///     tab_item("star", "Leaderboard", "/leaderboard").badge("2"),
    ///     tab_item("settings", "Settings", "/settings"),
    /// ]);
    /// ```
    pub fn tab_bar(mut self, tabs: impl IntoIterator<Item = TabItem>) -> Self {
        self.tab_bar = tabs.into_iter().collect();
        self
    }

    /// A search field at the top, as the phone's own apps have: as the owner types, the screen
    /// loads again, a moment after they stop, with what they typed in its query string, as its
    /// [`name`](search). The screen shows what it finds; what's typed stays as it is.
    ///
    /// ```
    /// use laranative::view::{Screen, search};
    ///
    /// # let query = String::new();
    /// Screen::new("Quests").search(search("q").placeholder("Find a quest").value(query));
    /// ```
    pub fn search(mut self, search: Search) -> Self {
        self.search = Some(search);
        self
    }

    /// Pulling the screen down loads it again.
    pub const fn refreshable(mut self) -> Self {
        self.refreshable = true;
        self
    }

    /// Load the screen again once the app's listeners have handled the native event `event`, such
    /// as [`camera::PHOTO_TAKEN`](crate::camera::PHOTO_TAKEN): what's been typed into it stays.
    pub fn reload_on(mut self, event: impl Into<String>) -> Self {
        self.reload_on.push(event.into());
        self
    }

    /// A short message the screen shows as it appears, such as what just happened: a status the
    /// last request flashed to the session, say. Nothing for an empty one.
    pub fn message(mut self, message: impl Into<String>) -> Self {
        let message = message.into();
        self.message = (!message.is_empty()).then_some(message);
        self
    }

    /// A button on the screen's [`message`](Screen::message), such as Undo after a delete: it
    /// shows a little longer for it. Nothing without a message.
    ///
    /// ```
    /// use laranative::view::{Screen, submit};
    ///
    /// Screen::new("Notes").message("Deleted “Groceries”").message_action("Undo", submit("/notes/1/restore"));
    /// ```
    pub fn message_action(mut self, label: impl Into<String>, on: Action) -> Self {
        self.message_action = Some(MessageAction { label: label.into(), on });
        self
    }

    /// Always dark, whatever the phone's theme.
    pub const fn dark(mut self) -> Self {
        self.scheme = Some("dark");
        self
    }

    /// Always light, whatever the phone's theme.
    pub const fn light(mut self) -> Self {
        self.scheme = Some("light");
        self
    }

    /// The colour of buttons, switches and links, as `#rrggbb`. Without one, Android uses the
    /// phone's own colours and iOS its blue.
    pub fn accent(mut self, color: impl Into<String>) -> Self {
        self.accent = Some(color.into());
        self
    }

    /// The screen's background, as `#rrggbb`, such as the app's web pages use, with its groups and
    /// cards a shade lighter (or darker, on a light one). Without one, the phone's own.
    pub fn background(mut self, color: impl Into<String>) -> Self {
        self.background = Some(color.into());
        self
    }

    /// The screen `markup` describes: a `<screen>`, whose elements are nodes, as [`screen`]
    /// renders from a view. See [the markup](markup) for what it holds.
    ///
    /// # Errors
    ///
    /// Fails on markup that isn't a screen's, naming the line: an element or attribute that isn't
    /// one, a node without what it needs, such as a button without its action, or a tag left open.
    pub fn from_markup(markup: &str) -> Result<Self, MarkupError> {
        markup::screen(markup)
    }

    /// The screen as the phone receives it.
    pub fn to_json(&self) -> Value {
        let mut value = serde_json::to_value(self).unwrap_or_default();
        value["laranative"] = json!("screen");
        value
    }
}

#[cfg(feature = "laravel-rust")]
impl laravel::http::IntoResponse for Screen {
    fn into_response(self) -> laravel::http::Response {
        use laravel::http::header;

        laravel::http::Json(self.to_json())
            .with_headers([(header::CONTENT_TYPE, CONTENT_TYPE), (header::CACHE_CONTROL, "no-store")])
    }
}

/// The screen the view `name` describes, rendered with `data`: a template in `resources/views`, as
/// a page's is, that renders to a `<screen>`.
///
/// ```no_run
/// use laranative::view::{Screen, screen};
/// use laravel::view::data;
///
/// async fn quests() -> laravel::Result<Screen> {
///     let quests = vec!["The waterfall", "The lookout"];
///
///     screen("quests.index", data! { quests })
/// }
/// ```
///
/// `resources/views/quests/index.html`:
///
/// ```html
/// <screen title="Quests" refreshable>
///     <section title="Yours">
///         {% for quest in quests %}
///         <item visit="/quests/{{ loop.index }}">{{ quest }}</item>
///         {% endfor %}
///     </section>
/// </screen>
/// ```
///
/// The markup's elements are the nodes the builders make, named as they are, and their attributes
/// the builders' methods: see [the markup](markup).
///
/// # Errors
///
/// Fails with a `500`, as a page's view does, when the view can't be found or rendered, or what it
/// renders isn't a screen's markup, naming the line that isn't.
#[cfg(feature = "laravel-rust")]
#[track_caller]
pub fn screen(name: &str, data: impl laravel::view::IntoViewData) -> laravel::Result<Screen> {
    let markup = laravel::view::view(name, data).render()?;
    Screen::from_markup(markup.as_str())
        .map_err(|error| laravel::Error::msg(format!("the screen in the view `{name}`, at {error}")))
}

/// What a tap does.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[must_use]
pub struct Action {
    #[serde(rename = "type")]
    kind: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    method: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    replace: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    push: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    refresh_parent: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    sheet: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    tab: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    confirm: Option<Confirm>,
    #[serde(skip_serializing_if = "Option::is_none")]
    prompt: Option<Prompt>,
}

/// A question to answer in words before an action goes ahead, which [`prompt`] makes.
#[derive(Debug, Clone, PartialEq, Serialize)]
#[must_use]
pub struct Prompt {
    title: String,
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    /// The button that goes ahead: without one, the phone's "OK", in its language.
    #[serde(skip_serializing_if = "Option::is_none")]
    button: Option<String>,
}

/// An alert asking `title`, with a field for the answer, which a [`submit`] sends as `name`, with
/// the screen's own values: the new name for a note, say.
///
/// ```
/// use laranative::view::{item, prompt, submit};
///
/// item("Groceries").on(submit("/notes/1/rename").prompt(prompt("Rename the note", "title").value("Groceries").button("Rename")));
/// ```
pub fn prompt(title: impl Into<String>, name: impl Into<String>) -> Prompt {
    Prompt { title: title.into(), name: name.into(), message: None, placeholder: None, value: None, button: None }
}

impl Prompt {
    /// More about what's asked, under the title.
    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// What the field says while it's empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// What's in the field as it's asked: the name as it is, say.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        let value = value.into();
        self.value = (!value.is_empty()).then_some(value);
        self
    }

    /// The button that goes ahead: the phone's "OK", in its language, unless it says.
    pub fn button(mut self, button: impl Into<String>) -> Self {
        self.button = Some(button.into());
        self
    }
}

/// A question to answer before an action goes ahead.
#[derive(Debug, Clone, PartialEq, Serialize)]
struct Confirm {
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    /// The button that goes ahead: without one (from markup), the phone's "OK", in its language.
    #[serde(skip_serializing_if = "Option::is_none")]
    button: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    destructive: bool,
}

impl Action {
    const fn new(kind: &'static str, url: Option<String>) -> Self {
        Self {
            kind,
            url,
            method: None,
            replace: false,
            push: false,
            refresh_parent: false,
            sheet: false,
            tab: false,
            confirm: None,
            prompt: None,
        }
    }

    /// Send the request with `method`, such as `PUT` or `DELETE`, rather than `POST`.
    pub fn method(mut self, method: impl Into<String>) -> Self {
        self.method = Some(method.into().to_uppercase());
        self
    }

    /// Show what it leads to in place of this screen, rather than on top of it.
    pub const fn replace(mut self) -> Self {
        self.replace = true;
        self.push = false;
        self
    }

    /// Open the result on top of the current screen, keeping it in the back stack.
    pub const fn push(mut self) -> Self {
        self.push = true;
        self.replace = false;
        self
    }

    /// Refresh the retained screen below the result after a successful redirect.
    pub const fn refresh_parent(mut self) -> Self {
        self.refresh_parent = true;
        self
    }

    /// Open the screen it leads to in a sheet, over this screen: a form to fill in, say. The sheet
    /// shows at once, and its screen as it comes; screens it leads to open in it too. Swiping it
    /// down, or its Close button, closes it; so does a form in it whose redirect leads to a screen
    /// under it, which shows loaded again, or elsewhere, which opens over this one.
    pub const fn sheet(mut self) -> Self {
        self.sheet = true;
        self.tab = false;
        self
    }

    /// Go to the tab of the [tab bar](Screen::tab_bar) whose first screen is at the URL, as
    /// tapping it does: with its screens as they were left, or its first, loaded.
    pub const fn tab(mut self) -> Self {
        self.tab = true;
        self.sheet = false;
        self
    }

    /// Ask for some words first, in an alert with a field, which a [`submit`] sends with the
    /// screen's values: see [`prompt`].
    pub fn prompt(mut self, prompt: Prompt) -> Self {
        self.prompt = Some(prompt);
        self
    }

    /// Ask first, with `title` and a button that says `button`.
    pub fn confirm(mut self, title: impl Into<String>, button: impl Into<String>) -> Self {
        self.confirm =
            Some(Confirm { title: title.into(), message: None, button: Some(button.into()), destructive: false });
        self
    }

    /// Ask first, with `title` and `message`, and a red button that says `button`: for actions
    /// that can't be undone.
    pub fn confirm_destructive(
        mut self,
        title: impl Into<String>,
        message: impl Into<String>,
        button: impl Into<String>,
    ) -> Self {
        self.confirm = Some(Confirm {
            title: title.into(),
            message: Some(message.into()),
            button: Some(button.into()),
            destructive: true,
        });
        self
    }
}

/// Go to `url`, one of the app's: a screen slides in over this one, a page shows in the webview.
pub fn visit(url: impl Into<String>) -> Action {
    Action::new("visit", Some(url.into()))
}

/// Send the screen's fields and switches to `url` as JSON, with `POST` unless
/// [`method`](Action::method) says otherwise. A redirect to a screen already open goes back to it;
/// a redirect elsewhere shows in place of this screen.
pub fn submit(url: impl Into<String>) -> Action {
    Action::new("submit", Some(url.into()))
}

/// Back to the screen before.
pub fn back() -> Action {
    Action::new("back", None)
}

/// Load this screen again.
pub fn reload() -> Action {
    Action::new("reload", None)
}

/// Open `url`, a website, in the phone's browser.
pub fn open(url: impl Into<String>) -> Action {
    Action::new("open", Some(url.into()))
}

/// Text.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Text {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<&'static str>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
    #[serde(skip_serializing_if = "Option::is_none")]
    align: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    bold: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    lines: Option<u32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    animate: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    markdown: bool,
}

/// Body text.
pub fn text(text: impl Into<String>) -> Text {
    Text {
        text: text.into(),
        style: None,
        tone: Tone::Default,
        align: None,
        bold: false,
        lines: None,
        animate: false,
        markdown: false,
    }
}

impl Text {
    /// Large, for the top of a screen's content.
    pub const fn title(mut self) -> Self {
        self.style = Some("title");
        self
    }

    /// A little larger than body text, for headings.
    pub const fn headline(mut self) -> Self {
        self.style = Some("headline");
        self
    }

    /// Small, for notes and details.
    pub const fn caption(mut self) -> Self {
        self.style = Some("caption");
        self
    }

    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub const fn muted(self) -> Self {
        self.tone(Tone::Muted)
    }

    pub const fn center(mut self) -> Self {
        self.align = Some("center");
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }

    /// At most `lines` lines, then an ellipsis.
    pub const fn lines(mut self, lines: u32) -> Self {
        self.lines = Some(lines);
        self
    }

    /// When the screen loads again with other text here, animate the change: a number counts to
    /// its new value, digit by digit, and other text cross-fades. Give it a [`keyed`] key, so the
    /// phone knows it's the same text.
    pub const fn animated(mut self) -> Self {
        self.animate = true;
        self
    }

    /// Its text is Markdown, within a line: `**bold**`, `*italic*`, `` `code` ``, and
    /// `[links](/terms)`, which open the app's screens or, for a website's, the browser.
    pub const fn markdown(mut self) -> Self {
        self.markdown = true;
        self
    }
}

/// A clock the phone keeps ticking, second by second, with nothing sent from the app: the time
/// left until a moment, or the time since one, as `12:04` or `1:02:03`.
///
/// ```
/// use laranative::view::{countdown, stopwatch};
///
/// let ends_at = 1_767_225_600; // seconds since 1970
/// countdown(ends_at).title().bold().done("Time's up");
/// stopwatch(ends_at - 600).caption().muted();
/// ```
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Clock {
    #[serde(skip_serializing_if = "Option::is_none")]
    until: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    since: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    done: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<&'static str>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
    #[serde(skip_serializing_if = "Option::is_none")]
    align: Option<&'static str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    bold: bool,
}

/// The time left until `until`, in seconds since 1970, counting down to `0:00`.
pub fn countdown(until: i64) -> Clock {
    Clock { until: Some(until), since: None, done: None, style: None, tone: Tone::Default, align: None, bold: false }
}

/// The time since `since`, in seconds since 1970, counting up.
pub fn stopwatch(since: i64) -> Clock {
    Clock { until: None, since: Some(since), done: None, style: None, tone: Tone::Default, align: None, bold: false }
}

impl Clock {
    /// What a [`countdown`] says once it reaches zero, such as "Time's up", rather than `0:00`.
    pub fn done(mut self, text: impl Into<String>) -> Self {
        self.done = Some(text.into());
        self
    }

    /// Large, as [`Text::title`].
    pub const fn title(mut self) -> Self {
        self.style = Some("title");
        self
    }

    /// A little larger than body text, as [`Text::headline`].
    pub const fn headline(mut self) -> Self {
        self.style = Some("headline");
        self
    }

    /// Small, as [`Text::caption`].
    pub const fn caption(mut self) -> Self {
        self.style = Some("caption");
        self
    }

    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }

    pub const fn muted(self) -> Self {
        self.tone(Tone::Muted)
    }

    pub const fn center(mut self) -> Self {
        self.align = Some("center");
        self
    }

    pub const fn bold(mut self) -> Self {
        self.bold = true;
        self
    }
}

/// `seconds` as a clock shows them: `12:04`, or `1:02:03`.
pub fn clock_text(seconds: i64) -> String {
    let seconds = seconds.max(0);
    let (hours, minutes, rest) = (seconds / 3600, seconds / 60 % 60, seconds % 60);
    if hours > 0 { format!("{hours}:{minutes:02}:{rest:02}") } else { format!("{minutes}:{rest:02}") }
}

/// An image, as wide as there's room for.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Image {
    src: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    aspect: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    fit: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    corner: Option<f32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    circle: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    alt: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

/// An image from `src`: one of the app's paths, such as `/photos/3.jpg`, or a website's image.
pub fn image(src: impl Into<String>) -> Image {
    Image { src: src.into(), height: None, aspect: None, fit: None, corner: None, circle: false, alt: None, on: None }
}

impl Image {
    /// What tapping it does, such as opening the photo: give it an [`alt`](Image::alt), which
    /// screen readers say for it.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }

    /// This tall, in points.
    pub const fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// Width over height, such as `16.0 / 9.0`.
    pub const fn aspect(mut self, aspect: f32) -> Self {
        self.aspect = Some(aspect);
        self
    }

    /// All of it, rather than filling its frame and cropping what's over.
    pub const fn contain(mut self) -> Self {
        self.fit = Some("contain");
        self
    }

    /// Rounded corners, of `radius` points.
    pub const fn corner(mut self, radius: f32) -> Self {
        self.corner = Some(radius);
        self
    }

    /// Cropped to a circle, as a person's picture.
    pub const fn circle(mut self) -> Self {
        self.circle = true;
        self
    }

    /// What it shows, for screen readers.
    pub fn alt(mut self, alt: impl Into<String>) -> Self {
        self.alt = Some(alt.into());
        self
    }
}

/// A symbol, by name: Material's on Android and SF Symbols on iOS draw it.
///
/// `add`, `back`, `bolt`, `calendar`, `call`, `camera`, `check`, `check-circle`, `chevron-right`,
/// `clock`, `close`, `copy`, `delete`, `edit`, `email`, `explore`, `favorite`, `favorite-outline`,
/// `fingerprint`, `forward`, `home`, `image`, `info`, `list`, `location`, `lock`, `lock-open`,
/// `map`, `menu`, `mic`, `more`, `navigation`, `note`, `notifications`, `person`, `phone`, `pin`,
/// `place`, `qr`, `refresh`, `search`, `send`, `settings`, `share`, `shield`, `star`,
/// `visibility`, `warning`, `wifi`.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Icon {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<f32>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
}

/// An icon on its own is decoration, which screen readers skip: give one that means something a
/// [`label`](Icon::label).
pub fn icon(name: impl Into<String>) -> Icon {
    Icon { name: name.into(), size: None, tone: Tone::Default, label: None }
}

impl Icon {
    /// What a screen reader says for it, such as "Synced".
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// This big, in points.
    pub const fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }

    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

/// Nodes side by side.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Row {
    children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spacing: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    align: Option<&'static str>,
}

pub fn row<N: Into<Node>>(children: impl IntoIterator<Item = N>) -> Row {
    Row { children: nodes(children), spacing: None, align: None }
}

impl Row {
    /// This much space between them, in points.
    pub const fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = Some(spacing);
        self
    }

    /// Lined up at their tops, rather than their middles.
    pub const fn top(mut self) -> Self {
        self.align = Some("top");
        self
    }
}

/// Nodes one above another.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Column {
    children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    spacing: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    align: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    padding: Option<f32>,
}

pub fn column<N: Into<Node>>(children: impl IntoIterator<Item = N>) -> Column {
    Column { children: nodes(children), spacing: None, align: None, padding: None }
}

impl Column {
    /// This much space between them, in points.
    pub const fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = Some(spacing);
        self
    }

    /// Centred, rather than at the start of each line.
    pub const fn center(mut self) -> Self {
        self.align = Some("center");
        self
    }

    /// This much space around them, in points.
    pub const fn padding(mut self, padding: f32) -> Self {
        self.padding = Some(padding);
        self
    }
}

/// Nodes on a raised surface, which can be tapped.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Card {
    children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn card<N: Into<Node>>(children: impl IntoIterator<Item = N>) -> Card {
    Card { children: nodes(children), on: None }
}

impl Card {
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A group of [`item`]s, [`toggle`]s and [`field`]s, as a settings screen has.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Section {
    children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    footer: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    more: Option<String>,
}

pub fn section<N: Into<Node>>(children: impl IntoIterator<Item = N>) -> Section {
    Section { children: nodes(children), title: None, footer: None, more: None }
}

impl Section {
    /// A heading above it.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// A note below it.
    pub fn footer(mut self, footer: impl Into<String>) -> Self {
        self.footer = Some(footer.into());
        self
    }

    /// Where its next rows are, such as `/quests?page=2`, a paginator's next page: as the owner
    /// scrolls to its end, the phone loads it, and adds the rows of the same section there (the
    /// one with the same [key](keyed), or else in the same place) to these. Nothing for an empty
    /// one, as on the last page.
    pub fn more(mut self, url: impl Into<String>) -> Self {
        let url = url.into();
        self.more = (!url.is_empty()).then_some(url);
        self
    }
}

/// A map, with pins on it: the phone's own, MapKit on iOS, and MapLibre on Android, with
/// OpenFreeMap's maps (no key to get). The `maps` plugin draws it on Android (`laranative plugin
/// add maps`); without it, the map says so.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Map {
    #[serde(skip_serializing_if = "Option::is_none")]
    latitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    longitude: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    zoom: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f32>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pins: Vec<Pin>,
}

/// A map, showing its pins: [`center`](Map::center) says where, otherwise.
///
/// ```
/// use laranative::view::{map, pin, visit};
///
/// map().zoom(14.0).pin(pin(-36.8485, 174.7633).title("The lookout").on(visit("/waypoints/1")));
/// ```
pub fn map() -> Map {
    Map { latitude: None, longitude: None, zoom: None, height: None, pins: Vec::new() }
}

impl Map {
    /// Centred here, rather than on its pins.
    pub const fn center(mut self, latitude: f64, longitude: f64) -> Self {
        self.latitude = Some(latitude);
        self.longitude = Some(longitude);
        self
    }

    /// This close, from 0 (the world) to 20 (a building): about 14 shows a neighbourhood.
    pub const fn zoom(mut self, zoom: f64) -> Self {
        self.zoom = Some(zoom);
        self
    }

    /// This tall, in points: 240 unless it says.
    pub const fn height(mut self, height: f32) -> Self {
        self.height = Some(height);
        self
    }

    /// A pin on it.
    pub fn pin(mut self, pin: Pin) -> Self {
        self.pins.push(pin);
        self
    }

    /// Pins on it.
    pub fn pins(mut self, pins: impl IntoIterator<Item = Pin>) -> Self {
        self.pins.extend(pins);
        self
    }
}

/// A pin on a [`map`], which [`pin`] makes.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Pin {
    latitude: f64,
    longitude: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

/// A pin at `latitude`, `longitude`.
pub const fn pin(latitude: f64, longitude: f64) -> Pin {
    Pin { latitude, longitude, title: None, subtitle: None, on: None }
}

impl Pin {
    /// What it's called, which shows as it's tapped.
    pub fn title(mut self, title: impl Into<String>) -> Self {
        self.title = Some(title.into());
        self
    }

    /// More about it, under its title.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// What tapping its title does, such as opening the place.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A video, with the phone's own player: ExoPlayer on Android, AVKit on iOS. The `video` plugin
/// plays it on Android (`laranative plugin add video`); without it, the video says so.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Video {
    src: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    aspect: Option<f32>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    autoplay: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    muted: bool,
    #[serde(rename = "loop", skip_serializing_if = "std::ops::Not::not")]
    loops: bool,
}

/// The video at `src`: a website's, or a file on the phone, such as one the camera recorded
/// (`camera::VIDEO_RECORDED`'s path).
pub fn video(src: impl Into<String>) -> Video {
    Video { src: src.into(), aspect: None, autoplay: false, muted: false, loops: false }
}

impl Video {
    /// Its width over its height: 16/9 unless it says.
    pub const fn aspect(mut self, aspect: f32) -> Self {
        self.aspect = Some(aspect);
        self
    }

    /// Playing as the screen shows, rather than when it's tapped.
    pub const fn autoplay(mut self) -> Self {
        self.autoplay = true;
        self
    }

    /// With no sound, until it's turned up.
    pub const fn muted(mut self) -> Self {
        self.muted = true;
        self
    }

    /// Playing again from the start when it ends.
    pub const fn loops(mut self) -> Self {
        self.loops = true;
        self
    }
}

/// Nodes in a grid, `columns` across (two, unless it says), filling it a row at a time: photos,
/// say, or cards.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Grid {
    children: Vec<Node>,
    columns: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    spacing: Option<f32>,
}

/// A grid of `children`, two across: [`columns`](Grid::columns) says otherwise.
pub fn grid<N: Into<Node>>(children: impl IntoIterator<Item = N>) -> Grid {
    Grid { children: nodes(children), columns: 2, spacing: None }
}

impl Grid {
    /// How many across, at least one.
    pub const fn columns(mut self, columns: u32) -> Self {
        self.columns = if columns == 0 { 1 } else { columns };
        self
    }

    /// This much space between them, across and down, in points.
    pub const fn spacing(mut self, spacing: f32) -> Self {
        self.spacing = Some(spacing);
        self
    }
}

/// A list's row: a title, and what's known about it.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Item {
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    leading: Option<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chevron: Option<bool>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    menu: Vec<MenuItem>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    swipe: Vec<MenuItem>,
}

pub fn item(title: impl Into<String>) -> Item {
    Item {
        title: title.into(),
        subtitle: None,
        detail: None,
        leading: None,
        chevron: None,
        tone: Tone::Default,
        on: None,
        menu: Vec::new(),
        swipe: Vec::new(),
    }
}

impl Item {
    /// A second line, below the title.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// A short value at the end of the row, such as a count or a setting's value.
    pub fn detail(mut self, detail: impl Into<String>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    /// An [`icon`] at the start of the row.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.leading = Some(icon(name).into());
        self
    }

    /// An [`image`] at the start of the row, such as a thumbnail.
    pub fn image(mut self, image: Image) -> Self {
        self.leading = Some(image.into());
        self
    }

    /// Whether to show `›` at the end: by default, rows that visit somewhere do.
    pub const fn chevron(mut self, chevron: bool) -> Self {
        self.chevron = Some(chevron);
        self
    }

    /// In red, as a row that deletes something.
    pub const fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }

    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }

    /// Actions to choose from by pressing and holding the row: a context menu on iOS, a menu on
    /// Android.
    pub fn menu(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.menu = controls::menu_items(items);
        self
    }

    /// Actions revealed by swiping the row from right to left, as Mail's are; a full swipe runs
    /// the first, as does, on Android, a full swipe the other way runs the second. The row moves
    /// with the finger on the phone; the app hears only the action chosen.
    pub fn swipe(mut self, items: impl IntoIterator<Item = MenuItem>) -> Self {
        self.swipe = controls::menu_items(items);
        self
    }
}

/// A button.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Button {
    label: String,
    on: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<&'static str>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    full: bool,
}

/// A filled button, the most prominent kind.
pub fn button(label: impl Into<String>, on: Action) -> Button {
    Button { label: label.into(), on, icon: None, style: None, tone: Tone::Default, full: false }
}

impl Button {
    /// An [`icon`] before the label.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// A softer fill, for a secondary action.
    pub const fn tonal(mut self) -> Self {
        self.style = Some("tonal");
        self
    }

    /// Just an outline.
    pub const fn outlined(mut self) -> Self {
        self.style = Some("outlined");
        self
    }

    /// Just the label, the least prominent kind.
    pub const fn plain(mut self) -> Self {
        self.style = Some("text");
        self
    }

    /// In red, for an action that deletes something.
    pub const fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }

    /// As wide as the screen.
    pub const fn full_width(mut self) -> Self {
        self.full = true;
        self
    }
}

/// A text field, whose value a [`submit`] sends as `name`.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Field {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    input: Option<&'static str>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn field(name: impl Into<String>) -> Field {
    Field { name: name.into(), label: None, value: None, placeholder: None, input: None, error: None }
}

impl Field {
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What it holds to start with.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Shown while it's empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// An email address, with the keyboard for one.
    pub const fn email(mut self) -> Self {
        self.input = Some("email");
        self
    }

    /// A number, with the number pad.
    pub const fn number(mut self) -> Self {
        self.input = Some("number");
        self
    }

    /// A password, hidden as it's typed, which the phone's password manager may fill and save.
    pub const fn password(mut self) -> Self {
        self.input = Some("password");
        self
    }

    /// A secret that isn't a sign-in password, such as an API token: hidden as it's typed, and not
    /// marked as a password for the phone's password manager to fill. (iOS may still offer to
    /// save any hidden field.)
    pub const fn secret(mut self) -> Self {
        self.input = Some("secret");
        self
    }

    /// Several lines of text.
    pub const fn multiline(mut self) -> Self {
        self.input = Some("multiline");
        self
    }

    /// A web address or link, with the keyboard for one, and no capitals or corrections as it's
    /// typed.
    pub const fn url(mut self) -> Self {
        self.input = Some("url");
        self
    }

    /// A phone number, with the phone's dial pad.
    pub const fn phone(mut self) -> Self {
        self.input = Some("phone");
        self
    }

    /// What's wrong with its value. Failed validation sets this by itself.
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
}

/// Rich text the person writes and formats, with a toolbar: bold, italic, underline and
/// strikethrough, headings and lists. Its value is a delta, Quill's format, as
/// [`sync`](crate::sync) keeps rich text:
/// `[{"insert": "Milk", "attributes": {"bold": true}}, {"insert": "\n", "attributes": {"list": "bullet"}}]`.
/// A [`submit`] sends it as `name`, as the delta's JSON text, which no middleware trims inside:
/// [`sync::Document::edit_rich_text`](crate::sync::Document::edit_rich_text) takes it as it comes.
///
/// With [`RichText::save`], it saves by itself as they type, a moment after they stop, and when
/// the screen loads again (another's edits arriving, say), it keeps what's been typed since it
/// last saved.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct RichText {
    name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    save: Option<Action>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

pub fn rich_text(name: impl Into<String>) -> RichText {
    RichText { name: name.into(), value: None, placeholder: None, save: None, error: None }
}

impl RichText {
    /// What it says, as a delta, such as [`sync::Document::rich_text`](crate::sync::Document::rich_text) gives.
    pub fn value(mut self, delta: Value) -> Self {
        self.value = Some(delta);
        self
    }

    /// What it says while it's empty.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// Save by itself as the person types, a moment after they stop: `action`, a [`submit`],
    /// sends the screen's values, this one's among them.
    pub fn save(mut self, action: Action) -> Self {
        self.save = Some(action);
        self
    }

    /// What's wrong with its value. Failed validation sets this by itself.
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }
}

/// A switch, whose value a [`submit`] sends as `name`: `true` or `false`.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Toggle {
    name: String,
    label: String,
    value: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn toggle(name: impl Into<String>, label: impl Into<String>, value: bool) -> Toggle {
    Toggle { name: name.into(), label: label.into(), value, subtitle: None, on: None }
}

impl Toggle {
    /// A second line, below the label.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Run `action` as soon as it's switched, such as a [`submit`] that saves the setting.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// Empty space.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Spacer {
    #[serde(skip_serializing_if = "Option::is_none")]
    size: Option<f32>,
}

/// Empty space: between rows, or in a [`row`], all there is.
pub fn spacer() -> Spacer {
    Spacer { size: None }
}

impl Spacer {
    /// This much, in points.
    pub const fn size(mut self, size: f32) -> Self {
        self.size = Some(size);
        self
    }
}

/// A thin line across.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Divider {}

pub fn divider() -> Divider {
    Divider {}
}

/// A short label in a pill, such as a status.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Badge {
    text: String,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
}

pub fn badge(text: impl Into<String>) -> Badge {
    Badge { text: text.into(), tone: Tone::Accent }
}

impl Badge {
    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

/// What a screen with nothing to show says instead.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Empty {
    title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    message: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    button: Option<Node>,
}

pub fn empty(title: impl Into<String>) -> Empty {
    Empty { title: title.into(), icon: None, message: None, button: None }
}

impl Empty {
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }

    pub fn message(mut self, message: impl Into<String>) -> Self {
        self.message = Some(message.into());
        self
    }

    /// A button below, such as to add the first one.
    pub fn button(mut self, button: Button) -> Self {
        self.button = Some(button.into());
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_screen_is_json_the_phone_draws() {
        let screen = Screen::new("Places")
            .action("add", "Drop", submit("/waypoints"))
            .refreshable()
            .dark()
            .child(text("Where you've been.").muted())
            .child(
                section([item("The waterfall")
                    .subtitle("1.2 km")
                    .image(image("/thumbs/1.jpg").corner(8.0))
                    .on(visit("/waypoints/1"))])
                .title("Nearby"),
            )
            .child(
                button(
                    "Forget it",
                    submit("/waypoints/1").method("delete").confirm_destructive(
                        "Forget it?",
                        "It can't be undone.",
                        "Forget",
                    ),
                )
                .danger(),
            );

        assert_eq!(
            screen.to_json(),
            json!({
                "laranative": "screen",
                "title": "Places",
                "actions": [{ "icon": "add", "label": "Drop", "on": { "type": "submit", "url": "/waypoints" } }],
                "refreshable": true,
                "scheme": "dark",
                "body": [
                    { "type": "text", "text": "Where you've been.", "tone": "muted" },
                    { "type": "section", "title": "Nearby", "children": [{
                        "type": "item", "title": "The waterfall", "subtitle": "1.2 km",
                        "leading": { "type": "image", "src": "/thumbs/1.jpg", "corner": 8.0 },
                        "on": { "type": "visit", "url": "/waypoints/1" },
                    }] },
                    { "type": "button", "label": "Forget it", "tone": "danger", "on": {
                        "type": "submit", "url": "/waypoints/1", "method": "DELETE",
                        "confirm": { "title": "Forget it?", "message": "It can't be undone.", "button": "Forget", "destructive": true },
                    } },
                ],
            })
        );
    }
}
