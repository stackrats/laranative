//! Native screens written as markup, as a view is: a template in `resources/views` that renders
//! to a `<screen>`, whose elements are the builders' nodes and whose attributes are their methods.
//!
//! ```html
//! <screen title="Quests" accent="#7c3aed" refreshable>
//!     <action icon="qr" label="Scan to join" submit="/join/scan"/>
//!     <text muted>Find the checkpoints before time runs out.</text>
//!     <section title="Your quests">
//!         {% for quest in quests %}
//!         <item key="quest-{{ quest.id }}" icon="map" subtitle="{{ quest.found }} found"
//!               visit="/quests/{{ quest.id }}">{{ quest.name }}</item>
//!         {% endfor %}
//!     </section>
//!     <button icon="add" full-width submit="/quests">Start a quest</button>
//! </screen>
//! ```
//!
//! A node's text, between its tags, is what it says: a text's words, a button's label, an item's
//! title. Attributes without a value, such as `muted` or `refreshable`, are switches; `="true"` and
//! `="false"` say so too, as `checked="{{ user.digest }}"` renders. An attribute left empty, as
//! `detail="{{ 'Pinned' if row.pinned }}"` is for a row that isn't, isn't there. A tap's
//! action is an attribute too: `visit`, `submit` or `open` with a URL, or `back` or `reload`, with
//! `method`, `replace`, `push`, `refresh-parent`, `sheet`, `tab`, and `confirm` (its question),
//! `confirm-message`, `confirm-button` and `destructive` to ask first. Any node takes a `key`, as
//! [`keyed`] gives one. A screen's top bar buttons are `<action>`s, its floating button a
//! `<floating>`, and its tab bar a `<tab-bar>` of `<tab-item icon="map" url="/">Quests</tab-item>`s.
//!
//! Each node is made with its builder, so markup and code make the same screen. An element or
//! attribute that isn't one is an error, naming it and its line, rather than something left out.

use std::fmt;
use std::str::FromStr;

use serde_json::Value;

use super::controls::{Choice, MenuItem, Tab};
use super::{
    Action, Node, Screen, TabItem, Tone, back, badge, button, card, checkbox, chips, choice, column, countdown, date,
    disclosure, divider, empty, field, grid, icon, image, item, keyed, map, menu, menu_item, open, pager, pin,
    progress, prompt, radio, reload, rich_text, row, search, section, segmented, select, slider, spacer, spinner,
    stepper, stopwatch, submit, tab, tab_item, tabs, text, toggle, video, visit,
};

/// What's wrong with a screen's markup, and where.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MarkupError {
    line: usize,
    message: String,
}

impl MarkupError {
    fn new(line: usize, message: impl Into<String>) -> Self {
        Self { line, message: message.into() }
    }

    /// The line it's on, from 1.
    pub const fn line(&self) -> usize {
        self.line
    }
}

impl fmt::Display for MarkupError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for MarkupError {}

type Result<T> = std::result::Result<T, MarkupError>;

/// The deepest element nesting allowed in screen markup, preventing stack overflow on deeply
/// nested input.
const MAX_DEPTH: usize = 64;

/// An element, as written.
#[derive(Debug)]
struct Element {
    name: String,
    line: usize,
    attributes: Vec<(String, Option<String>)>,
    children: Vec<Content>,
}

#[derive(Debug)]
enum Content {
    Element(Element),
    Text(String),
    /// `<br/>`, in text.
    Break,
}

/// The screen `markup` describes.
pub(super) fn screen(markup: &str) -> Result<Screen> {
    let root = parse(markup)?;
    if root.name != "screen" {
        return Err(MarkupError::new(root.line, format!("a screen's markup is a <screen>, not a <{}>", root.name)));
    }
    let mut attributes = Attributes::of(&root);
    let mut screen = Screen::new(attributes.string("title").unwrap_or_default());
    if let Some(accent) = attributes.string("accent") {
        screen = screen.accent(accent);
    }
    if let Some(background) = attributes.string("background") {
        screen = screen.background(background);
    }
    if let Some(message) = attributes.string("message") {
        screen = screen.message(message);
    }
    if attributes.flag("refreshable")? {
        screen = screen.refreshable();
    }
    if attributes.flag("dark")? {
        screen = screen.dark();
    }
    if attributes.flag("light")? {
        screen = screen.light();
    }
    attributes.done()?;

    for child in elements(&root)? {
        match child.name.as_str() {
            "action" | "floating" => {
                let mut attributes = Attributes::of(child);
                let icon = attributes.required("icon")?;
                let label = attributes.required("label")?;
                let on = attributes.required_action()?;
                attributes.done()?;
                screen = if child.name == "action" {
                    screen.action(icon, label, on)
                } else {
                    screen.floating(icon, label, on)
                };
            }
            "reload-on" => {
                let mut attributes = Attributes::of(child);
                screen = screen.reload_on(attributes.required("event")?);
                attributes.done()?;
            }
            "tab-bar" => {
                Attributes::of(child).done()?;
                screen = screen.tab_bar(tab_items(child)?);
            }
            "message-action" => {
                let mut attributes = Attributes::of(child);
                let label = attributes.string("label").unwrap_or_else(|| words(child));
                let on = attributes.required_action()?;
                attributes.done()?;
                screen = screen.message_action(label, on);
            }
            "search" => {
                let mut attributes = Attributes::of(child);
                let mut field = search(attributes.required("name")?);
                if let Some(placeholder) = attributes.string("placeholder") {
                    field = field.placeholder(placeholder);
                }
                if let Some(value) = attributes.string("value") {
                    field = field.value(value);
                }
                attributes.done()?;
                screen = screen.search(field);
            }
            _ => screen = screen.child(node(child, 1)?),
        }
    }
    Ok(screen)
}

/// The node an element is, made with its builder.
fn node(element: &Element, depth: usize) -> Result<Node> {
    if depth > MAX_DEPTH {
        return Err(MarkupError::new(element.line, format!("markup is nested deeper than {MAX_DEPTH} elements")));
    }
    let mut attributes = Attributes::of(element);
    let key = attributes.string("key");
    let content = || words(element);
    let node: Node = match element.name.as_str() {
        "text" => {
            let mut node = text(content());
            node = match attributes.style()? {
                Some("title") => node.title(),
                Some("headline") => node.headline(),
                Some("caption") => node.caption(),
                _ => node,
            };
            if let Some(tone) = attributes.tone()? {
                node = node.tone(tone);
            }
            if attributes.flag("center")? {
                node = node.center();
            }
            if attributes.flag("bold")? {
                node = node.bold();
            }
            if let Some(lines) = attributes.number("lines")? {
                node = node.lines(lines);
            }
            if attributes.flag("animated")? {
                node = node.animated();
            }
            if attributes.flag("markdown")? {
                node = node.markdown();
            }
            node.into()
        }
        "countdown" | "stopwatch" => {
            let mut node = if element.name == "countdown" {
                countdown(attributes.required_number("until")?)
            } else {
                stopwatch(attributes.required_number("since")?)
            };
            if let Some(done) = attributes.string("done") {
                node = node.done(done);
            }
            node = match attributes.style()? {
                Some("title") => node.title(),
                Some("headline") => node.headline(),
                Some("caption") => node.caption(),
                _ => node,
            };
            if let Some(tone) = attributes.tone()? {
                node = node.tone(tone);
            }
            if attributes.flag("center")? {
                node = node.center();
            }
            if attributes.flag("bold")? {
                node = node.bold();
            }
            node.into()
        }
        "image" => {
            let mut node = image_node(&mut attributes)?;
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "map" => {
            let mut node = map();
            match (attributes.number("latitude")?, attributes.number("longitude")?) {
                (Some(latitude), Some(longitude)) => node = node.center(latitude, longitude),
                (None, None) => {}
                _ => return Err(attributes.error("needs both `latitude` and `longitude` to be centred")),
            }
            if let Some(zoom) = attributes.number("zoom")? {
                node = node.zoom(zoom);
            }
            if let Some(height) = attributes.number("height")? {
                node = node.height(height);
            }
            for child in elements(element)? {
                if child.name != "pin" {
                    return Err(unexpected(child, &child.name, "<pin>s"));
                }
                let mut pinned = Attributes::of(child);
                let mut marker = pin(pinned.required_number("latitude")?, pinned.required_number("longitude")?);
                if let Some(title) =
                    pinned.string("title").or_else(|| Some(words(child)).filter(|words| !words.is_empty()))
                {
                    marker = marker.title(title);
                }
                if let Some(subtitle) = pinned.string("subtitle") {
                    marker = marker.subtitle(subtitle);
                }
                if let Some(on) = pinned.action()? {
                    marker = marker.on(on);
                }
                pinned.done()?;
                node = node.pin(marker);
            }
            node.into()
        }
        "video" => {
            let mut node = video(attributes.required("src")?);
            if let Some(aspect) = attributes.number("aspect")? {
                node = node.aspect(aspect);
            }
            if attributes.flag("autoplay")? {
                node = node.autoplay();
            }
            if attributes.flag("muted")? {
                node = node.muted();
            }
            if attributes.flag("loop")? {
                node = node.loops();
            }
            node.into()
        }
        "grid" => {
            let mut node = grid(nodes(element, depth)?);
            if let Some(columns) = attributes.number("columns")? {
                node = node.columns(columns);
            }
            if let Some(spacing) = attributes.number("spacing")? {
                node = node.spacing(spacing);
            }
            node.into()
        }
        "icon" => icon_node(&mut attributes)?.into(),
        "row" => {
            let mut node = row(nodes(element, depth)?);
            if let Some(spacing) = attributes.number("spacing")? {
                node = node.spacing(spacing);
            }
            if attributes.flag("top")? {
                node = node.top();
            }
            node.into()
        }
        "column" => {
            let mut node = column(nodes(element, depth)?);
            if let Some(spacing) = attributes.number("spacing")? {
                node = node.spacing(spacing);
            }
            if attributes.flag("center")? {
                node = node.center();
            }
            if let Some(padding) = attributes.number("padding")? {
                node = node.padding(padding);
            }
            node.into()
        }
        "card" => {
            let mut node = card(nodes(element, depth)?);
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "section" => {
            let mut node = section(nodes(element, depth)?);
            if let Some(title) = attributes.string("title") {
                node = node.title(title);
            }
            if let Some(footer) = attributes.string("footer") {
                node = node.footer(footer);
            }
            if let Some(more) = attributes.string("more") {
                node = node.more(more);
            }
            node.into()
        }
        "item" => {
            let mut node = item(attributes.string("title").unwrap_or_else(content));
            if let Some(subtitle) = attributes.string("subtitle") {
                node = node.subtitle(subtitle);
            }
            if let Some(detail) = attributes.string("detail") {
                node = node.detail(detail);
            }
            if let Some(name) = attributes.string("icon") {
                node = node.icon(name);
            }
            if let Some(chevron) = attributes.boolean("chevron")? {
                node = node.chevron(chevron);
            }
            if attributes.flag("danger")? {
                node = node.danger();
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            for child in parts(element) {
                match child.name.as_str() {
                    "image" => {
                        let mut attributes = Attributes::of(child);
                        node = node.image(image_node(&mut attributes)?);
                        attributes.done()?;
                    }
                    "icon" => {
                        let mut attributes = Attributes::of(child);
                        node = node.icon(attributes.required("name")?);
                        attributes.done()?;
                    }
                    "menu" => {
                        Attributes::of(child).done()?;
                        node = node.menu(menu_items(child)?);
                    }
                    "swipe" => {
                        Attributes::of(child).done()?;
                        node = node.swipe(menu_items(child)?);
                    }
                    other => return Err(unexpected(child, other, "an <image>, <icon>, <menu> or <swipe>")),
                }
            }
            node.into()
        }
        "button" => button_node(element, &mut attributes)?.into(),
        "field" => {
            let mut node = field(attributes.required("name")?);
            if let Some(label) = attributes.string("label") {
                node = node.label(label);
            }
            if let Some(value) = attributes.string("value") {
                node = node.value(value);
            }
            if let Some(placeholder) = attributes.string("placeholder") {
                node = node.placeholder(placeholder);
            }
            if let Some(error) = attributes.string("error") {
                node = node.error(error);
            }
            if attributes.flag("email")? {
                node = node.email();
            }
            if attributes.flag("number")? {
                node = node.number();
            }
            if attributes.flag("password")? {
                node = node.password();
            }
            if attributes.flag("secret")? {
                node = node.secret();
            }
            if attributes.flag("multiline")? {
                node = node.multiline();
            }
            if attributes.flag("url")? {
                node = node.url();
            }
            if attributes.flag("phone")? {
                node = node.phone();
            }
            node.into()
        }
        "richtext" => {
            let mut node = rich_text(attributes.required("name")?);
            if let Some(value) = attributes.string("value") {
                let delta: Value = serde_json::from_str(&value).map_err(|error| {
                    MarkupError::new(element.line, format!("<richtext>'s value isn't a delta's JSON: {error}"))
                })?;
                node = node.value(delta);
            }
            if let Some(placeholder) = attributes.string("placeholder") {
                node = node.placeholder(placeholder);
            }
            if let Some(error) = attributes.string("error") {
                node = node.error(error);
            }
            if let Some(save) = attributes.action()? {
                node = node.save(save);
            }
            node.into()
        }
        "toggle" => {
            let name = attributes.required("name")?;
            let label = attributes.string("label").unwrap_or_else(content);
            let mut node = toggle(name, label, attributes.flag("checked")?);
            if let Some(subtitle) = attributes.string("subtitle") {
                node = node.subtitle(subtitle);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "spacer" => {
            let mut node = spacer();
            if let Some(size) = attributes.number("size")? {
                node = node.size(size);
            }
            node.into()
        }
        "divider" => divider().into(),
        "badge" => {
            let mut node = badge(content());
            if let Some(tone) = attributes.tone()? {
                node = node.tone(tone);
            }
            node.into()
        }
        "empty" => {
            let mut node = empty(attributes.string("title").unwrap_or_else(content));
            if let Some(name) = attributes.string("icon") {
                node = node.icon(name);
            }
            if let Some(message) = attributes.string("message") {
                node = node.message(message);
            }
            for child in parts(element) {
                if child.name != "button" {
                    return Err(unexpected(child, &child.name, "a <button>"));
                }
                let mut attributes = Attributes::of(child);
                node = node.button(button_node(child, &mut attributes)?);
                attributes.done()?;
            }
            node.into()
        }
        "select" => {
            let mut node = select(attributes.required("name")?, choices(element)?);
            if let Some(label) = attributes.string("label") {
                node = node.label(label);
            }
            if let Some(value) = attributes.string("value") {
                node = node.value(value);
            }
            if let Some(placeholder) = attributes.string("placeholder") {
                node = node.placeholder(placeholder);
            }
            if let Some(error) = attributes.string("error") {
                node = node.error(error);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "segmented" => {
            let mut node = segmented(attributes.required("name")?, choices(element)?);
            if let Some(value) = attributes.string("value") {
                node = node.value(value);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "checkbox" => {
            let name = attributes.required("name")?;
            let label = attributes.string("label").unwrap_or_else(content);
            let mut node = checkbox(name, label, attributes.flag("checked")?);
            if let Some(subtitle) = attributes.string("subtitle") {
                node = node.subtitle(subtitle);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "radio" => {
            let mut node = radio(attributes.required("name")?, choices(element)?);
            if let Some(value) = attributes.string("value") {
                node = node.value(value);
            }
            if let Some(error) = attributes.string("error") {
                node = node.error(error);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "slider" => {
            let mut node = slider(
                attributes.required("name")?,
                attributes.required_number("min")?,
                attributes.required_number("max")?,
            );
            if let Some(value) = attributes.number("value")? {
                node = node.value(value);
            }
            if let Some(step) = attributes.number("step")? {
                node = node.step(step);
            }
            if let Some(label) = attributes.string("label") {
                node = node.label(label);
            }
            if let Some(unit) = attributes.string("unit") {
                node = node.unit(unit);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "stepper" => {
            let name = attributes.required("name")?;
            let label = attributes.string("label").unwrap_or_else(content);
            let mut node = stepper(name, label, attributes.number("value")?.unwrap_or(0));
            match (attributes.number("min")?, attributes.number("max")?) {
                (Some(min), Some(max)) => node = node.range(min, max),
                (None, None) => {}
                _ => return Err(MarkupError::new(element.line, "<stepper> takes `min` and `max` together")),
            }
            if let Some(step) = attributes.number("step")? {
                node = node.step(step);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "date" => {
            let mut node = date(attributes.required("name")?);
            if attributes.flag("time")? {
                node = node.time();
            }
            if attributes.flag("date-time")? {
                node = node.date_time();
            }
            if let Some(label) = attributes.string("label") {
                node = node.label(label);
            }
            if let Some(value) = attributes.string("value") {
                node = node.value(value);
            }
            if let Some(min) = attributes.string("min") {
                node = node.min(min);
            }
            if let Some(max) = attributes.string("max") {
                node = node.max(max);
            }
            if let Some(error) = attributes.string("error") {
                node = node.error(error);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "chips" => {
            let mut node = chips(attributes.required("name")?, choices(element)?);
            if let Some(selected) = attributes.string("selected") {
                node = node.selected(selected.split(',').map(str::trim).filter(|value| !value.is_empty()));
            }
            if attributes.flag("single")? {
                node = node.single();
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "progress" | "spinner" => {
            let mut node =
                if element.name == "spinner" { spinner() } else { progress(attributes.required_number("value")?) };
            if let Some(label) =
                attributes.string("label").or_else(|| Some(content()).filter(|label| !label.is_empty()))
            {
                node = node.label(label);
            }
            if attributes.flag("circle")? {
                node = node.circle();
            }
            if let Some(tone) = attributes.tone()? {
                node = node.tone(tone);
            }
            node.into()
        }
        "disclosure" => {
            let mut node = disclosure(attributes.required("title")?, nodes(element, depth)?);
            if let Some(subtitle) = attributes.string("subtitle") {
                node = node.subtitle(subtitle);
            }
            if attributes.flag("open")? {
                node = node.open();
            }
            node.into()
        }
        "tabs" => {
            let mut panes = Vec::new();
            for child in elements(element)? {
                if child.name != "tab" {
                    return Err(unexpected(child, &child.name, "a <tab>"));
                }
                panes.push(tab_of(child, depth)?);
            }
            let mut node = tabs(panes);
            if let Some(name) = attributes.string("name") {
                node = node.name(name);
            }
            if let Some(value) = attributes.string("value") {
                node = node.value(value);
            }
            if let Some(on) = attributes.action()? {
                node = node.on(on);
            }
            node.into()
        }
        "pager" => {
            let mut node = pager(nodes(element, depth)?);
            if let Some(name) = attributes.string("name") {
                node = node.name(name);
            }
            if let Some(page) = attributes.number("value")? {
                node = node.value(page);
            }
            if let Some(height) = attributes.number("height")? {
                node = node.height(height);
            }
            node.into()
        }
        "menu" => {
            let mut node = menu(attributes.string("label").unwrap_or_default(), menu_items(element)?);
            if let Some(name) = attributes.string("icon") {
                node = node.icon(name);
            }
            node.into()
        }
        other => {
            return Err(MarkupError::new(element.line, format!("there's no <{other}>: {}", known_nodes())));
        }
    };
    attributes.done()?;
    Ok(match key {
        Some(key) => keyed(key, node),
        None => node,
    })
}

fn known_nodes() -> &'static str {
    "a screen holds <text>, <countdown>, <stopwatch>, <image>, <icon>, <row>, <column>, <card>, <section>, \
     <grid>, <item>, <button>, <field>, <richtext>, <toggle>, <spacer>, <divider>, <badge>, <empty>, \
     <select>, <segmented>, <checkbox>, <radio>, <slider>, <stepper>, <date>, <chips>, <progress>, \
     <spinner>, <disclosure>, <tabs>, <pager>, <menu>, <map> and <video>, and <action>, <floating>, \
     <reload-on>, <search>, <tab-bar> and <message-action> for itself"
}

fn unexpected(element: &Element, name: &str, wanted: &str) -> MarkupError {
    MarkupError::new(element.line, format!("<{name}> can't be here: this takes {wanted}"))
}

fn image_node(attributes: &mut Attributes<'_>) -> Result<super::Image> {
    let mut node = image(attributes.required("src")?);
    if let Some(height) = attributes.number("height")? {
        node = node.height(height);
    }
    if let Some(aspect) = attributes.number("aspect")? {
        node = node.aspect(aspect);
    }
    if attributes.flag("contain")? {
        node = node.contain();
    }
    if let Some(corner) = attributes.number("corner")? {
        node = node.corner(corner);
    }
    if attributes.flag("circle")? {
        node = node.circle();
    }
    if let Some(alt) = attributes.string("alt") {
        node = node.alt(alt);
    }
    Ok(node)
}

fn icon_node(attributes: &mut Attributes<'_>) -> Result<super::Icon> {
    let mut node = icon(attributes.required("name")?);
    if let Some(size) = attributes.number("size")? {
        node = node.size(size);
    }
    if let Some(tone) = attributes.tone()? {
        node = node.tone(tone);
    }
    if let Some(label) = attributes.string("label") {
        node = node.label(label);
    }
    Ok(node)
}

fn button_node(element: &Element, attributes: &mut Attributes<'_>) -> Result<super::Button> {
    let label = attributes.string("label").unwrap_or_else(|| words(element));
    let mut node = button(label, attributes.required_action()?);
    if let Some(name) = attributes.string("icon") {
        node = node.icon(name);
    }
    if attributes.flag("tonal")? {
        node = node.tonal();
    }
    if attributes.flag("outlined")? {
        node = node.outlined();
    }
    if attributes.flag("plain")? {
        node = node.plain();
    }
    if attributes.flag("danger")? {
        node = node.danger();
    }
    if attributes.flag("full-width")? {
        node = node.full_width();
    }
    Ok(node)
}

fn choices(element: &Element) -> Result<Vec<Choice>> {
    let mut found = Vec::new();
    for child in elements(element)? {
        if child.name != "choice" {
            return Err(unexpected(child, &child.name, "<choice>s"));
        }
        let mut attributes = Attributes::of(child);
        let value = attributes.required("value")?;
        let mut option = choice(value, attributes.string("label").unwrap_or_else(|| words(child)));
        if let Some(subtitle) = attributes.string("subtitle") {
            option = option.subtitle(subtitle);
        }
        if let Some(name) = attributes.string("icon") {
            option = option.icon(name);
        }
        attributes.done()?;
        found.push(option);
    }
    Ok(found)
}

fn tab_of(element: &Element, depth: usize) -> Result<Tab> {
    let mut attributes = Attributes::of(element);
    let value = attributes.required("value")?;
    let label = attributes.required("label")?;
    let mut pane = tab(value, label, nodes(element, depth)?);
    if let Some(name) = attributes.string("icon") {
        pane = pane.icon(name);
    }
    attributes.done()?;
    Ok(pane)
}

/// A `<tab-bar>`'s tabs: `<tab-item icon="map" url="/">Quests</tab-item>`.
fn tab_items(element: &Element) -> Result<Vec<TabItem>> {
    let mut found = Vec::new();
    for child in elements(element)? {
        if child.name != "tab-item" {
            return Err(unexpected(child, &child.name, "<tab-item>s"));
        }
        let mut attributes = Attributes::of(child);
        let label = attributes.string("label").unwrap_or_else(|| words(child));
        let mut tab = tab_item(attributes.required("icon")?, label, attributes.required("url")?);
        if let Some(badge) = attributes.string("badge") {
            tab = tab.badge(badge);
        }
        if attributes.flag("selected")? {
            tab = tab.selected();
        }
        attributes.done()?;
        found.push(tab);
    }
    Ok(found)
}

fn menu_items(element: &Element) -> Result<Vec<MenuItem>> {
    let mut found = Vec::new();
    for child in elements(element)? {
        if child.name != "menu-item" {
            return Err(unexpected(child, &child.name, "<menu-item>s"));
        }
        let mut attributes = Attributes::of(child);
        let label = attributes.string("label").unwrap_or_else(|| words(child));
        let mut entry = menu_item(label, attributes.required_action()?);
        if let Some(name) = attributes.string("icon") {
            entry = entry.icon(name);
        }
        if attributes.flag("danger")? {
            entry = entry.danger();
        }
        attributes.done()?;
        found.push(entry);
    }
    Ok(found)
}

/// The nodes `element` holds.
fn nodes(element: &Element, depth: usize) -> Result<Vec<Node>> {
    elements(element)?.into_iter().map(|child| node(child, depth + 1)).collect()
}

/// The elements `element` holds, beside its words: an item's menu, say, beside its title.
fn parts(element: &Element) -> impl Iterator<Item = &Element> {
    element.children.iter().filter_map(|child| match child {
        Content::Element(child) => Some(child),
        _ => None,
    })
}

/// The elements `element` holds; text between them is a mistake, as there's nowhere for it.
fn elements(element: &Element) -> Result<Vec<&Element>> {
    let mut found = Vec::new();
    for child in &element.children {
        match child {
            Content::Element(child) => found.push(child),
            Content::Text(text) if text.trim().is_empty() => {}
            Content::Text(text) => {
                return Err(MarkupError::new(
                    element.line,
                    format!("<{}> holds other parts, so its text \"{}\" goes in a <text>", element.name, text.trim()),
                ));
            }
            Content::Break => {}
        }
    }
    Ok(found)
}

/// What `element` says, between its tags: its text, each run of spaces and line breaks one space,
/// as HTML has it, and `<br/>` a new line.
fn words(element: &Element) -> String {
    let mut out = String::new();
    for child in &element.children {
        match child {
            Content::Text(text) => {
                for (index, word) in text.split_whitespace().enumerate() {
                    let starts_with_space = index == 0 && text.starts_with(char::is_whitespace);
                    if (index > 0 || starts_with_space) && !out.is_empty() && !out.ends_with(['\n', ' ']) {
                        out.push(' ');
                    }
                    out.push_str(word);
                }
                if text.ends_with(char::is_whitespace) && !out.is_empty() && !out.ends_with(['\n', ' ']) {
                    out.push(' ');
                }
            }
            Content::Break => {
                while out.ends_with(' ') {
                    out.pop();
                }
                out.push('\n');
            }
            Content::Element(_) => {}
        }
    }
    out.trim().to_owned()
}

/// What says how an action goes, so isn't anything without one.
const MODIFIERS: [&str; 16] = [
    "method",
    "replace",
    "push",
    "refresh-parent",
    "sheet",
    "tab",
    "prompt",
    "prompt-name",
    "prompt-message",
    "prompt-placeholder",
    "prompt-value",
    "prompt-button",
    "confirm",
    "confirm-message",
    "confirm-button",
    "destructive",
];

/// An element's attributes, taken as they're read; any left over weren't its.
struct Attributes<'a> {
    element: &'a Element,
    taken: Vec<bool>,
}

impl<'a> Attributes<'a> {
    fn of(element: &'a Element) -> Self {
        Self { element, taken: vec![false; element.attributes.len()] }
    }

    fn error(&self, message: impl Into<String>) -> MarkupError {
        MarkupError::new(self.element.line, format!("<{}> {}", self.element.name, message.into()))
    }

    /// The attribute `name`'s value, if it has one; `None` for a switch, as `<text muted>`.
    fn take(&mut self, name: &str) -> Option<Option<String>> {
        let index = self.element.attributes.iter().position(|(attribute, _)| attribute == name)?;
        self.taken[index] = true;
        Some(self.element.attributes[index].1.clone())
    }

    /// The attribute `name`'s text. Left empty, it's as if it weren't there, as a template writes
    /// `detail="{{ 'Pinned' if row.pinned }}"` for a row that isn't.
    fn string(&mut self, name: &str) -> Option<String> {
        self.take(name).flatten().filter(|value| !value.is_empty())
    }

    fn required(&mut self, name: &str) -> Result<String> {
        self.string(name).ok_or_else(|| self.error(format!("needs a `{name}`")))
    }

    /// A switch: there, or `="true"`, is on; `="false"`, or not there, is off.
    fn flag(&mut self, name: &str) -> Result<bool> {
        Ok(self.boolean(name)?.unwrap_or(false))
    }

    fn boolean(&mut self, name: &str) -> Result<Option<bool>> {
        match self.take(name) {
            None => Ok(None),
            Some(None) => Ok(Some(true)),
            Some(Some(value)) => match value.as_str() {
                "" | "true" => Ok(Some(true)),
                "false" => Ok(Some(false)),
                other => Err(self.error(format!("`{name}` is true or false, not \"{other}\""))),
            },
        }
    }

    fn number<T: FromStr>(&mut self, name: &str) -> Result<Option<T>> {
        let Some(value) = self.string(name) else { return Ok(None) };
        value.trim().parse().map(Some).map_err(|_| self.error(format!("`{name}` is a number, not \"{value}\"")))
    }

    fn required_number<T: FromStr>(&mut self, name: &str) -> Result<T> {
        self.number(name)?.ok_or_else(|| self.error(format!("needs a `{name}`")))
    }

    /// A text's style: one of `title`, `headline` and `caption`, written as switches.
    fn style(&mut self) -> Result<Option<&'static str>> {
        let mut style = None;
        for name in ["title", "headline", "caption"] {
            if self.flag(name)? {
                style = Some(name);
            }
        }
        Ok(style)
    }

    /// `tone="accent"`, or `muted` as a switch.
    fn tone(&mut self) -> Result<Option<Tone>> {
        let muted = self.flag("muted")?;
        let Some(tone) = self.string("tone") else { return Ok(muted.then_some(Tone::Muted)) };
        if muted {
            return Err(self.error("is `muted` and has a `tone`: one or the other"));
        }
        Ok(Some(match tone.as_str() {
            "default" => Tone::Default,
            "muted" => Tone::Muted,
            "accent" => Tone::Accent,
            "danger" => Tone::Danger,
            "success" => Tone::Success,
            "warning" => Tone::Warning,
            other => {
                return Err(self
                    .error(format!("`tone` is default, muted, accent, danger, success or warning, not \"{other}\"")));
            }
        }))
    }

    /// What a tap does: `visit`, `submit` or `open` a URL, or `back` or `reload`, and how.
    fn action(&mut self) -> Result<Option<Action>> {
        let mut found = Vec::new();
        for (name, make) in [("visit", visit as fn(String) -> Action), ("submit", submit), ("open", open)] {
            if let Some(url) = self.take(name) {
                found.push(make(url.unwrap_or_default()));
            }
        }
        for (name, make) in [("back", back as fn() -> Action), ("reload", reload)] {
            if self.flag(name)? {
                found.push(make());
            }
        }
        let mut action = match found.len() {
            0 => {
                for modifier in MODIFIERS {
                    if self.take(modifier).is_some() {
                        return Err(
                            self.error(format!("has `{modifier}` but no action: visit, submit, open, back or reload"))
                        );
                    }
                }
                return Ok(None);
            }
            1 => found.remove(0),
            _ => return Err(self.error("has two actions: one of visit, submit, open, back or reload")),
        };
        if let Some(method) = self.string("method") {
            action = action.method(method);
        }
        if self.flag("replace")? {
            action = action.replace();
        }
        if self.flag("push")? {
            action = action.push();
        }
        if self.flag("refresh-parent")? {
            action = action.refresh_parent();
        }
        if self.flag("sheet")? {
            action = action.sheet();
        }
        if self.flag("tab")? {
            action = action.tab();
        }
        // An answer in words, first: `prompt` asks, and `prompt-name` names the answer...
        match (self.string("prompt"), self.string("prompt-name")) {
            (Some(title), Some(name)) => {
                let mut asked = prompt(title, name);
                if let Some(message) = self.string("prompt-message") {
                    asked = asked.message(message);
                }
                if let Some(placeholder) = self.string("prompt-placeholder") {
                    asked = asked.placeholder(placeholder);
                }
                if let Some(value) = self.string("prompt-value") {
                    asked = asked.value(value);
                }
                if let Some(button) = self.string("prompt-button") {
                    asked = asked.button(button);
                }
                action = action.prompt(asked);
            }
            (Some(_), None) => {
                return Err(self.error("has a `prompt` but no `prompt-name`, which the answer is sent as"));
            }
            (None, _) => {
                for option in ["prompt-name", "prompt-message", "prompt-placeholder", "prompt-value", "prompt-button"] {
                    if self.take(option).is_some() {
                        return Err(self.error(format!("has `{option}` but no `prompt`, the question it asks")));
                    }
                }
            }
        }
        let destructive = self.flag("destructive")?;
        let Some(title) = self.string("confirm") else {
            for option in ["confirm-message", "confirm-button"] {
                if self.take(option).is_some() {
                    return Err(self.error(format!("has `{option}` but no `confirm`, the question it asks")));
                }
            }
            if destructive {
                return Err(self.error("is `destructive` but has no `confirm`, the question it asks"));
            }
            return Ok(Some(action));
        };
        // Without a `confirm-button`, the phone's "OK", in its language...
        let button = self.string("confirm-button");
        let message = self.string("confirm-message");
        match (&message, destructive) {
            (Some(_), false) => Err(self.error("has a `confirm-message`, which only a `destructive` question has")),
            (None, true) => Err(self.error("is `destructive`: it needs a `confirm-message` to say what's lost")),
            _ => Ok(Some(Action { confirm: Some(super::Confirm { title, message, button, destructive }), ..action })),
        }
    }

    fn required_action(&mut self) -> Result<Action> {
        self.action()?.ok_or_else(|| self.error("needs an action: visit, submit, open, back or reload"))
    }

    /// Fail on an attribute nothing took: a mistake, as `subtitel`, rather than something left out.
    fn done(&self) -> Result<()> {
        let left: Vec<&str> = self
            .element
            .attributes
            .iter()
            .zip(&self.taken)
            .filter(|(_, taken)| !**taken)
            .map(|((name, _), _)| name.as_str())
            .collect();
        match left.as_slice() {
            [] => Ok(()),
            [one] => Err(self.error(format!("has no `{one}`"))),
            many => Err(self.error(format!(
                "has no {}",
                many.iter().map(|name| format!("`{name}`")).collect::<Vec<_>>().join(", ")
            ))),
        }
    }
}

/// The element `markup` is: its first, outside comments and whitespace.
fn parse(markup: &str) -> Result<Element> {
    let mut parser = Parser { source: markup, at: 0 };
    let mut stack: Vec<Element> = Vec::new();
    let mut root: Option<Element> = None;

    while parser.at < markup.len() && root.is_none() {
        let rest = &markup[parser.at..];
        if rest.starts_with("<!--") {
            let end = rest.find("-->").ok_or_else(|| parser.error("a comment that doesn't end"))?;
            parser.at += end + 3;
        } else if rest.starts_with("</") {
            let line = parser.line();
            parser.at += 2;
            let name = parser.name()?;
            parser.skip_space();
            parser.expect('>')?;
            let Some(element) = stack.pop() else {
                return Err(MarkupError::new(line, format!("</{name}> closes nothing")));
            };
            if element.name != name {
                return Err(MarkupError::new(
                    line,
                    format!("</{name}> closes <{}>, from line {}", element.name, element.line),
                ));
            }
            match stack.last_mut() {
                Some(parent) => parent.children.push(Content::Element(element)),
                None => root = Some(element),
            }
        } else if rest.starts_with('<') {
            let line = parser.line();
            parser.at += 1;
            let name = parser.name()?;
            let mut attributes = Vec::new();
            loop {
                parser.skip_space();
                let rest = &markup[parser.at..];
                if rest.starts_with("/>") {
                    parser.at += 2;
                    let element = Element { name, line, attributes, children: Vec::new() };
                    if element.name == "br" {
                        if let Some(parent) = stack.last_mut() {
                            parent.children.push(Content::Break);
                        }
                    } else {
                        match stack.last_mut() {
                            Some(parent) => parent.children.push(Content::Element(element)),
                            None => root = Some(element),
                        }
                    }
                    break;
                }
                if rest.starts_with('>') {
                    parser.at += 1;
                    if name == "br" {
                        if let Some(parent) = stack.last_mut() {
                            parent.children.push(Content::Break);
                        }
                    } else {
                        if stack.len() >= MAX_DEPTH {
                            return Err(MarkupError::new(
                                line,
                                format!("markup is nested deeper than {MAX_DEPTH} elements"),
                            ));
                        }
                        stack.push(Element { name, line, attributes, children: Vec::new() });
                    }
                    break;
                }
                if rest.is_empty() {
                    return Err(MarkupError::new(line, format!("<{name}> doesn't end")));
                }
                let attribute = parser.name()?;
                parser.skip_space();
                let value = if markup[parser.at..].starts_with('=') {
                    parser.at += 1;
                    parser.skip_space();
                    Some(parser.quoted()?)
                } else {
                    None
                };
                if attributes.iter().any(|(existing, _)| *existing == attribute) {
                    return Err(MarkupError::new(line, format!("<{name}> has `{attribute}` twice")));
                }
                attributes.push((attribute, value));
            }
        } else {
            let end = rest.find('<').unwrap_or(rest.len());
            let raw = &rest[..end];
            let text = parser.unescape(raw);
            parser.at += end;
            match stack.last_mut() {
                Some(parent) => parent.children.push(Content::Text(text)),
                None if raw.trim().is_empty() => {}
                None => return Err(parser.error("text outside the <screen>")),
            }
        }
    }
    if let Some(open) = stack.pop() {
        return Err(MarkupError::new(open.line, format!("<{}> isn't closed", open.name)));
    }
    let rest = markup[parser.at..].trim();
    if !rest.is_empty() && !rest.starts_with("<!--") {
        return Err(parser.error("something after the <screen>"));
    }
    root.ok_or_else(|| MarkupError::new(1, "there's no <screen>"))
}

struct Parser<'a> {
    source: &'a str,
    at: usize,
}

impl Parser<'_> {
    fn line(&self) -> usize {
        self.source[..self.at].matches('\n').count() + 1
    }

    fn error(&self, message: impl Into<String>) -> MarkupError {
        MarkupError::new(self.line(), message)
    }

    fn skip_space(&mut self) {
        let rest = &self.source[self.at..];
        self.at += rest.len() - rest.trim_start().len();
    }

    fn expect(&mut self, wanted: char) -> Result<()> {
        if self.source[self.at..].starts_with(wanted) {
            self.at += wanted.len_utf8();
            Ok(())
        } else {
            Err(self.error(format!("expected `{wanted}`")))
        }
    }

    /// A name: of an element or an attribute, as `menu-item` or `full-width`.
    fn name(&mut self) -> Result<String> {
        let rest = &self.source[self.at..];
        let end = rest
            .find(|character: char| {
                !(character.is_ascii_alphanumeric() || character == '-' || character == '_' || character == ':')
            })
            .unwrap_or(rest.len());
        if end == 0 {
            return Err(self.error(format!("expected a name, not {:?}", rest.chars().next().unwrap_or(' '))));
        }
        self.at += end;
        Ok(rest[..end].to_owned())
    }

    /// An attribute's value, in double or single quotes.
    fn quoted(&mut self) -> Result<String> {
        let rest = &self.source[self.at..];
        let quote = rest.chars().next().filter(|quote| *quote == '"' || *quote == '\'');
        let Some(quote) = quote else { return Err(self.error("an attribute's value goes in quotes")) };
        let end = rest[1..].find(quote).ok_or_else(|| self.error("an attribute's value that doesn't end"))?;
        let value = self.unescape(&rest[1..=end]);
        self.at += end + 2;
        Ok(value)
    }

    /// `text`, with its entities, as a template escapes what it's given, read back. An `&` that
    /// isn't one is itself, as HTML has it.
    fn unescape(&self, text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut rest = text;
        while let Some(start) = rest.find('&') {
            out.push_str(&rest[..start]);
            rest = &rest[start..];
            let entity = rest[1..].find(';').filter(|end| *end <= 10).map(|end| &rest[1..=end]);
            let character = entity.and_then(|entity| match entity {
                "amp" => Some('&'),
                "lt" => Some('<'),
                "gt" => Some('>'),
                "quot" => Some('"'),
                "apos" => Some('\''),
                "nbsp" => Some('\u{a0}'),
                _ => {
                    let number = entity.strip_prefix('#')?;
                    let code = match number.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                        None => number.parse().ok()?,
                    };
                    char::from_u32(code)
                }
            });
            match (character, entity) {
                (Some(character), Some(entity)) => {
                    out.push(character);
                    rest = &rest[entity.len() + 2..];
                }
                _ => {
                    out.push('&');
                    rest = &rest[1..];
                }
            }
        }
        out.push_str(rest);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn markup_makes_the_builders_screen() {
        let markup = r#"
            <!-- The places nearby -->
            <screen title="Places" refreshable>
                <action icon="add" label="Drop a waypoint" submit="/waypoints"/>
                <text muted>Where you&#x27;ve
                    been.</text>
                <section title="Nearby">
                    <item subtitle="1.2 km north" visit="/waypoints/1">The waterfall</item>
                    <item key="lookout" subtitle="3 km east" visit="/waypoints/2">The lookout</item>
                </section>
            </screen>
        "#;
        let made = screen(markup).unwrap().to_json();
        let built = Screen::new("Places")
            .action("add", "Drop a waypoint", submit("/waypoints"))
            .refreshable()
            .child(text("Where you've been.").muted())
            .child(
                section([
                    item("The waterfall").subtitle("1.2 km north").on(visit("/waypoints/1")).into(),
                    keyed("lookout", item("The lookout").subtitle("3 km east").on(visit("/waypoints/2"))),
                ])
                .title("Nearby"),
            )
            .to_json();
        assert_eq!(made, built);
    }

    #[test]
    fn words_are_spaced_as_html_spaces_them() {
        let made = screen("<screen><text> One  two\n three <br/> four</text><button reload>Go\n  on</button></screen>")
            .unwrap()
            .to_json();
        assert_eq!(made["body"][0]["text"], "One two three\nfour");
        assert_eq!(made["body"][1]["label"], "Go on");
    }

    #[test]
    fn mistakes_are_named_with_their_lines() {
        let error = |markup: &str| screen(markup).unwrap_err().to_string();
        assert_eq!(error("<screen>\n<item subtitel=\"x\">A</item>\n</screen>"), "line 2: <item> has no `subtitel`");
        assert_eq!(error("<screen>\n\n<stack/></screen>").split(':').next(), Some("line 3"));
        assert!(error("<screen><button>Go</button></screen>").contains("needs an action"));
        assert!(error("<screen><section>Hi</section></screen>").contains("goes in a <text>"));
        assert!(error("<screen><text>Hi</screen>").contains("</screen> closes <text>"));
        assert!(error("<screen><slider name=\"a\" min=\"0\" max=\"ten\"/></screen>").contains("is a number"));
        assert!(error("<screen><button reload destructive>Go</button></screen>").contains("no `confirm`"));
        assert!(error("<page/>").contains("is a <screen>"));
    }

    #[test]
    fn actions_and_their_questions() {
        let made = screen(
            r#"<screen>
                <button submit="/delete" method="delete" confirm="Delete?" confirm-message="It's gone." confirm-button="Delete" destructive refresh-parent plain danger>Delete</button>
                <button visit="/next" replace confirm="Leave?" confirm-button="Leave">Next</button>
            </screen>"#,
        )
        .unwrap()
        .to_json();
        assert_eq!(
            made["body"][0]["on"],
            json!({ "type": "submit", "url": "/delete", "method": "DELETE", "refresh_parent": true,
                    "confirm": { "title": "Delete?", "message": "It's gone.", "button": "Delete", "destructive": true } })
        );
        assert_eq!(made["body"][1]["on"]["confirm"], json!({ "title": "Leave?", "button": "Leave" }));
    }

    #[test]
    fn deeply_nested_markup_is_rejected() {
        let open = "<column>".repeat(MAX_DEPTH + 10);
        let close = "</column>".repeat(MAX_DEPTH + 10);
        let markup = format!("<screen>{open}<text>hi</text>{close}</screen>");
        let error = screen(&markup).unwrap_err().to_string();
        assert!(error.contains("nested deeper"), "{error}");
    }
}
