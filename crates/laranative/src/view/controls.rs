//! Native controls beyond fields and switches: pickers, choices, sliders, steppers, dates, chips,
//! progress, menus; and parts that hold state on the phone itself, so switching between them
//! needs no request: tabs, disclosures and pages.
//!
//! An input's value goes with the screen's others when a [`submit`](super::submit) sends them, as
//! `name`. One with nothing chosen sends `""`, which Laravel's `ConvertEmptyStringsToNull`
//! middleware makes `null`, as it does a blank field's, so read it as an `Option`; `on` runs an action as soon as it changes, as a [`Toggle`](super::Toggle)'s does (a
//! slider's when the person lets go). Whatever moves with a finger (a slider, a page, a swipe)
//! moves on the phone, frame by frame, and the app hears only where it ended.

use serde::Serialize;

use super::{Action, Node, Tone, nodes, tagged};

/// One of the choices a [`select`], [`segmented`], [`radio`] or [`chips`] offers: the value it
/// sends, and what it says.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Choice {
    value: String,
    label: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

/// A choice that sends `value`, labelled `label`.
pub fn choice(value: impl Into<String>, label: impl Into<String>) -> Choice {
    Choice { value: value.into(), label: label.into(), subtitle: None, icon: None }
}

impl Choice {
    /// A second line, below the label, where there's room for one (a [`radio`]'s).
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// An icon beside the label.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

fn choices(options: impl IntoIterator<Item = Choice>) -> Vec<Choice> {
    options.into_iter().collect()
}

/// A picker: one of a list, shown as a menu. Sends the chosen choice's value, or nothing (`null`).
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Select {
    name: String,
    options: Vec<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    placeholder: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn select(name: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Select {
    Select {
        name: name.into(),
        options: choices(options),
        label: None,
        value: None,
        placeholder: None,
        error: None,
        on: None,
    }
}

impl Select {
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The choice it starts on, by its value.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// What it says while nothing's chosen.
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.placeholder = Some(placeholder.into());
        self
    }

    /// What's wrong with its value. Failed validation sets this by itself.
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }

    /// Run `action` as soon as a choice is made.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A few choices side by side, one of them on: iOS's segmented control, Android's segmented
/// buttons. Sends the chosen choice's value.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Segmented {
    name: String,
    options: Vec<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn segmented(name: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Segmented {
    Segmented { name: name.into(), options: choices(options), value: None, on: None }
}

impl Segmented {
    /// The choice that's on to start with, by its value: by default, the first.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Run `action` as soon as another choice is made.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A box to tick, with a label: sends `true` or `false`.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Checkbox {
    name: String,
    label: String,
    value: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn checkbox(name: impl Into<String>, label: impl Into<String>, checked: bool) -> Checkbox {
    Checkbox { name: name.into(), label: label.into(), value: checked, subtitle: None, on: None }
}

impl Checkbox {
    /// A second line, below the label.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Run `action` as soon as it's ticked or unticked.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// One of a list, each a row of its own with room to say more: radio buttons on Android, a
/// checkmark on the chosen row on iOS. Sends the chosen choice's value, or nothing (`null`).
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Radio {
    name: String,
    options: Vec<Choice>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn radio(name: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Radio {
    Radio { name: name.into(), options: choices(options), value: None, error: None, on: None }
}

impl Radio {
    /// The choice it starts on, by its value.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// What's wrong with its value. Failed validation sets this by itself.
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }

    /// Run `action` as soon as a choice is made.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A slider between `min` and `max`: sends the number it's at. It moves with the finger on the
/// phone; `on` runs once it's let go.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Slider {
    name: String,
    min: f64,
    max: f64,
    value: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    unit: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn slider(name: impl Into<String>, min: f64, max: f64) -> Slider {
    Slider { name: name.into(), min, max, value: min, step: None, label: None, unit: None, on: None }
}

impl Slider {
    /// Where it starts: by default, at `min`.
    pub const fn value(mut self, value: f64) -> Self {
        self.value = value;
        self
    }

    /// Only multiples of `step` from `min`, such as whole numbers with 1.
    pub const fn step(mut self, step: f64) -> Self {
        self.step = Some(step);
        self
    }

    /// What it sets, shown above it with the number it's at.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// The number's unit, written straight after it as it's given: `%` reads `50%`, and ` km`,
    /// with its space, `5 km`.
    pub fn unit(mut self, unit: impl Into<String>) -> Self {
        self.unit = Some(unit.into());
        self
    }

    /// Run `action` once it's let go.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A whole number, with − and + buttons: sends the number.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Stepper {
    name: String,
    label: String,
    value: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    step: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn stepper(name: impl Into<String>, label: impl Into<String>, value: i64) -> Stepper {
    Stepper { name: name.into(), label: label.into(), value, min: None, max: None, step: None, on: None }
}

impl Stepper {
    /// No lower than `min`, and no higher than `max`.
    pub const fn range(mut self, min: i64, max: i64) -> Self {
        self.min = Some(min);
        self.max = Some(max);
        self
    }

    /// Up and down by `step`: by default, 1.
    pub const fn step(mut self, step: i64) -> Self {
        self.step = Some(step);
        self
    }

    /// Run `action` as soon as it changes.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// A date, a time, or both, with the phone's own picker. Sends it as ISO 8601 text, in the
/// phone's own time: `2026-12-08`, `14:30`, or `2026-12-08T14:30`; nothing (`null`) before one's
/// chosen. Laravel Rust reads them as `jiff::civil::Date`, `Time` and `DateTime`.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct DatePicker {
    name: String,
    mode: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

/// A date: `2026-12-08`.
pub fn date(name: impl Into<String>) -> DatePicker {
    DatePicker {
        name: name.into(),
        mode: "date",
        label: None,
        value: None,
        min: None,
        max: None,
        error: None,
        on: None,
    }
}

impl DatePicker {
    /// A time of day instead: `14:30`.
    pub const fn time(mut self) -> Self {
        self.mode = "time";
        self
    }

    /// A date and a time: `2026-12-08T14:30`.
    pub const fn date_time(mut self) -> Self {
        self.mode = "datetime";
        self
    }

    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// What it starts at, as it sends it.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Nothing earlier than `min`, as it sends it.
    pub fn min(mut self, min: impl Into<String>) -> Self {
        self.min = Some(min.into());
        self
    }

    /// Nothing later than `max`, as it sends it.
    pub fn max(mut self, max: impl Into<String>) -> Self {
        self.max = Some(max.into());
        self
    }

    /// What's wrong with its value. Failed validation sets this by itself.
    pub fn error(mut self, error: impl Into<String>) -> Self {
        self.error = Some(error.into());
        self
    }

    /// Run `action` as soon as one's chosen.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// Choices as chips, to filter by: any number of them on, sending the values of those that are
/// (a list); or with [`Chips::single`], one, sending its value.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Chips {
    name: String,
    options: Vec<Choice>,
    value: Vec<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    single: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

pub fn chips(name: impl Into<String>, options: impl IntoIterator<Item = Choice>) -> Chips {
    Chips { name: name.into(), options: choices(options), value: Vec::new(), single: false, on: None }
}

impl Chips {
    /// Those that are on to start with, by their values.
    pub fn selected<S: Into<String>>(mut self, values: impl IntoIterator<Item = S>) -> Self {
        self.value = values.into_iter().map(Into::into).collect();
        self
    }

    /// One at most, sent as its value, or nothing (`null`).
    pub const fn single(mut self) -> Self {
        self.single = true;
        self
    }

    /// Run `action` as soon as one's switched.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// How far along something is, from 0 to 1, as a bar; or, with [`spinner`], that it's under way.
/// A new value slides to its place.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Progress {
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    style: Option<&'static str>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
}

/// A bar, `value` of the way along: from 0 to 1.
pub fn progress(value: f64) -> Progress {
    Progress { value: Some(value.clamp(0.0, 1.0)), label: None, style: None, tone: Tone::Default }
}

/// That something's under way, for as long as it takes: a spinning circle.
pub fn spinner() -> Progress {
    Progress { value: None, label: None, style: Some("circle"), tone: Tone::Default }
}

impl Progress {
    /// What's under way, shown with it.
    pub fn label(mut self, label: impl Into<String>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// A circle, rather than a bar.
    pub const fn circle(mut self) -> Self {
        self.style = Some("circle");
        self
    }

    pub const fn tone(mut self, tone: Tone) -> Self {
        self.tone = tone;
        self
    }
}

/// A heading that opens to show what's under it, and closes again: on the phone, with no request.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Disclosure {
    title: String,
    children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    subtitle: Option<String>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    open: bool,
}

pub fn disclosure<N: Into<Node>>(title: impl Into<String>, children: impl IntoIterator<Item = N>) -> Disclosure {
    Disclosure { title: title.into(), children: nodes(children), subtitle: None, open: false }
}

impl Disclosure {
    /// A second line, below the title.
    pub fn subtitle(mut self, subtitle: impl Into<String>) -> Self {
        self.subtitle = Some(subtitle.into());
        self
    }

    /// Open to start with.
    pub const fn open(mut self) -> Self {
        self.open = true;
        self
    }
}

/// Panes, one showing at a time, with a segmented control above them to switch: on the phone, with
/// no request. With a name, a [`submit`](super::submit) sends the showing tab's value as it.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Tabs {
    tabs: Vec<Tab>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    on: Option<Action>,
}

/// One of [`tabs`]' panes: its value, its label, and what it shows.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Tab {
    value: String,
    label: String,
    children: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

pub fn tab<N: Into<Node>>(
    value: impl Into<String>,
    label: impl Into<String>,
    children: impl IntoIterator<Item = N>,
) -> Tab {
    Tab { value: value.into(), label: label.into(), children: nodes(children), icon: None }
}

impl Tab {
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

pub fn tabs(tabs: impl IntoIterator<Item = Tab>) -> Tabs {
    Tabs { tabs: tabs.into_iter().collect(), name: None, value: None, on: None }
}

impl Tabs {
    /// Send the showing tab's value as `name`.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The tab showing to start with, by its value: by default, the first.
    pub fn value(mut self, value: impl Into<String>) -> Self {
        self.value = Some(value.into());
        self
    }

    /// Run `action` as soon as another tab's chosen, such as to load what it shows.
    pub fn on(mut self, action: Action) -> Self {
        self.on = Some(action);
        self
    }
}

/// Pages side by side, swiped between with a finger, with a dot for each: on the phone, with no
/// request. With a name, a [`submit`](super::submit) sends the showing page's number, from 0.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Pager {
    pages: Vec<Node>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    value: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    height: Option<f64>,
}

pub fn pager<N: Into<Node>>(pages: impl IntoIterator<Item = N>) -> Pager {
    Pager { pages: nodes(pages), name: None, value: None, height: None }
}

impl Pager {
    /// Send the showing page's number as `name`.
    pub fn name(mut self, name: impl Into<String>) -> Self {
        self.name = Some(name.into());
        self
    }

    /// The page showing to start with, from 0.
    pub const fn value(mut self, page: usize) -> Self {
        self.value = Some(page);
        self
    }

    /// How tall the pages are, in points: by default, 240.
    pub const fn height(mut self, height: f64) -> Self {
        self.height = Some(height);
        self
    }
}

/// A button that opens a menu of actions, or one in an [`Item`](super::Item)'s menu or its swipe
/// actions.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct Menu {
    items: Vec<MenuItem>,
    #[serde(skip_serializing_if = "Option::is_none")]
    label: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
}

/// One of a menu's actions, or an item's swipe action.
#[derive(Debug, Clone, Serialize)]
#[must_use]
pub struct MenuItem {
    label: String,
    on: Action,
    #[serde(skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    #[serde(skip_serializing_if = "Tone::is_default")]
    tone: Tone,
}

pub fn menu_item(label: impl Into<String>, on: Action) -> MenuItem {
    MenuItem { label: label.into(), on, icon: None, tone: Tone::Default }
}

impl MenuItem {
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }

    /// In red, for an action that deletes something.
    pub const fn danger(mut self) -> Self {
        self.tone = Tone::Danger;
        self
    }
}

/// A button labelled `label` that opens a menu of `items`.
pub fn menu(label: impl Into<String>, items: impl IntoIterator<Item = MenuItem>) -> Menu {
    Menu { items: items.into_iter().collect(), label: Some(label.into()), icon: None }
}

impl Menu {
    /// An icon on the button; with an empty label, just the icon, as a "more" button.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon = Some(name.into());
        self
    }
}

pub(super) fn menu_items(items: impl IntoIterator<Item = MenuItem>) -> Vec<MenuItem> {
    items.into_iter().collect()
}

macro_rules! controls {
    ($($kind:literal => $type:ty),* $(,)?) => {$(
        impl From<$type> for Node {
            fn from(value: $type) -> Self {
                tagged($kind, &value)
            }
        }
    )*};
}

controls! {
    "select" => Select,
    "segmented" => Segmented,
    "checkbox" => Checkbox,
    "radio" => Radio,
    "slider" => Slider,
    "stepper" => Stepper,
    "date" => DatePicker,
    "chips" => Chips,
    "progress" => Progress,
    "disclosure" => Disclosure,
    "tabs" => Tabs,
    "pager" => Pager,
    "menu" => Menu,
}
