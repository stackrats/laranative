//! Assertions on native screens, for an app's tests, as Laravel's are on its pages:
//!
//! ```no_run
//! use laranative::testing::AssertScreen;
//! use laravel::testing::prelude::*;
//!
//! #[laravel::test]
//! async fn the_gallery_lists_its_screens(app: Application) -> laravel::Result<()> {
//!     app.get("/").await.assert_screen(|screen| {
//!         screen.title("Gallery").sees("Every part of a native screen").taps("Inputs", "/inputs");
//!     });
//!     app.get("/inputs").await.assert_screen(|screen| {
//!         screen.has("slider").value("size", "m").value("distance", 25.0);
//!     });
//!     Ok(())
//! }
//! ```
//!
//! Each assertion fails with what the screen has instead, and the screen itself.

use serde::Serialize;
use serde_json::Value;

/// The keys whose text a person sees.
const VISIBLE: [&str; 11] =
    ["title", "text", "label", "subtitle", "detail", "placeholder", "footer", "message", "error", "done", "alt"];

/// [`assert_screen`](AssertScreen::assert_screen), for Laravel Rust's test responses.
pub trait AssertScreen {
    /// Assert the response is a native screen, and check it with `check`.
    #[track_caller]
    fn assert_screen(&self, check: impl FnOnce(&TestScreen)) -> &Self;
}

impl AssertScreen for laravel::testing::TestResponse {
    #[track_caller]
    fn assert_screen(&self, check: impl FnOnce(&TestScreen)) -> &Self {
        let kind = self.header("content-type").unwrap_or_default();
        assert!(
            kind.starts_with(crate::view::CONTENT_TYPE),
            "the response isn't a native screen: it's `{kind}`, not `{}`:\n{}",
            crate::view::CONTENT_TYPE,
            self.text().chars().take(2000).collect::<String>(),
        );
        check(&TestScreen::new(self.json()));
        self
    }
}

/// A native screen, as a test checks it.
#[derive(Debug, Clone)]
pub struct TestScreen {
    json: Value,
}

impl TestScreen {
    /// The screen in `json`, as the phone gets it, such as [`Screen::to_json`](crate::view::Screen::to_json) gives.
    pub const fn new(json: Value) -> Self {
        Self { json }
    }

    /// The screen as the phone gets it.
    pub const fn json(&self) -> &Value {
        &self.json
    }

    #[track_caller]
    fn fail(&self, message: &str) -> ! {
        panic!("{message}, on this screen:\n{}", serde_json::to_string_pretty(&self.json).unwrap_or_default())
    }

    /// Assert the screen's title is `title`.
    #[track_caller]
    pub fn title(&self, title: &str) -> &Self {
        let found = self.json["title"].as_str().unwrap_or_default();
        if found != title {
            self.fail(&format!("the screen's title is \"{found}\", not \"{title}\""));
        }
        self
    }

    /// Assert the screen shows `message` as it appears, such as a status flashed to the session.
    #[track_caller]
    pub fn message(&self, message: &str) -> &Self {
        match self.json["message"].as_str() {
            Some(found) if found == message => self,
            Some(found) => self.fail(&format!("the screen's message is \"{found}\", not \"{message}\"")),
            None => self.fail(&format!("the screen has no message, not \"{message}\"")),
        }
    }

    /// Assert the screen shows no message.
    #[track_caller]
    pub fn no_message(&self) -> &Self {
        if let Some(found) = self.json["message"].as_str() {
            self.fail(&format!("the screen's message is \"{found}\""));
        }
        self
    }

    /// Assert `text` is somewhere a person sees it: a text, a title, a label, a subtitle, an error.
    #[track_caller]
    pub fn sees(&self, text: &str) -> &Self {
        if !self.visible().iter().any(|found| found.contains(text)) {
            self.fail(&format!("\"{text}\" isn't on the screen"));
        }
        self
    }

    /// Assert `text` is nowhere a person sees it.
    #[track_caller]
    pub fn doesnt_see(&self, text: &str) -> &Self {
        if let Some(found) = self.visible().iter().find(|found| found.contains(text)) {
            self.fail(&format!("\"{text}\" is on the screen, in \"{found}\""));
        }
        self
    }

    /// Assert the screen has a part of the type `kind`, such as `"slider"` or `"item"`.
    #[track_caller]
    pub fn has(&self, kind: &str) -> &Self {
        if self.of_type(kind).is_empty() {
            self.fail(&format!("there's no {kind}"));
        }
        self
    }

    /// Assert the screen has `count` parts of the type `kind`: none, say, or a row for each record.
    #[track_caller]
    pub fn count(&self, kind: &str, count: usize) -> &Self {
        let found = self.of_type(kind).len();
        if found != count {
            self.fail(&format!("there are {found} of {kind}, not {count}"));
        }
        self
    }

    /// Assert the input named `name` (a field, a switch, a picker, a slider...) holds `value`, as it
    /// would send it: `"m"`, `true`, `25.0`, `["home"]`, or `""` with nothing in it.
    #[track_caller]
    pub fn value(&self, name: &str, value: impl Serialize) -> &Self {
        let value = serde_json::to_value(value).unwrap_or_default();
        let input = self.input(name);
        let found = input.get("value").cloned().unwrap_or_else(|| untouched(input));
        // Numbers are numbers, however they were written...
        let same = match (found.as_f64(), value.as_f64()) {
            (Some(found), Some(value)) => (found - value).abs() < f64::EPSILON,
            _ => found == value,
        };
        if !same {
            self.fail(&format!("`{name}` holds {found}, not {value}"));
        }
        self
    }

    /// Assert the input named `name` shows the error `message` under it.
    #[track_caller]
    pub fn error(&self, name: &str, message: &str) -> &Self {
        match self.input(name).get("error").and_then(Value::as_str) {
            Some(found) if found == message => self,
            Some(found) => self.fail(&format!("`{name}`'s error is \"{found}\", not \"{message}\"")),
            None => self.fail(&format!("`{name}` has no error, not \"{message}\"")),
        }
    }

    /// Assert a part that says `label` (a button, an item, a menu's item, a top-bar button, a tab)
    /// leads to `url` when it's tapped, as a visit or a submit.
    #[track_caller]
    pub fn taps(&self, label: &str, url: &str) -> &Self {
        self.leads(label, url, |_| true, "")
    }

    /// Assert a part that says `label` opens the screen at `url` in a sheet, over this one.
    #[track_caller]
    pub fn opens_sheet(&self, label: &str, url: &str) -> &Self {
        self.leads(label, url, |action| action.get("sheet") == Some(&Value::Bool(true)), " in a sheet")
    }

    #[track_caller]
    fn leads(&self, label: &str, url: &str, how: impl Fn(&Value) -> bool, saying: &str) -> &Self {
        let parts = self.labelled(label);
        if parts.is_empty() {
            self.fail(&format!("nothing says \"{label}\""));
        }
        // A tab's URL is its own; anything else's, its action's...
        let urls: Vec<&str> = parts
            .iter()
            .filter_map(|part| part.get("on").or_else(|| part.get("save")).or_else(|| part.get("url").map(|_| *part)))
            .filter(|action| how(action))
            .filter_map(|action| action.get("url").and_then(Value::as_str))
            .collect();
        if !urls.contains(&url) {
            self.fail(&match urls.as_slice() {
                [] => format!("\"{label}\" leads nowhere{saying}, not to {url}"),
                found => format!("\"{label}\" leads to {}{saying}, not {url}", found.join(", ")),
            });
        }
        self
    }

    /// The input named `name`.
    #[track_caller]
    fn input(&self, name: &str) -> &Value {
        let mut parts = Vec::new();
        objects(&self.json, &mut parts);
        // An icon is named too, but holds nothing...
        let named: Vec<&Value> = parts
            .into_iter()
            .filter(|part| part.get("name").is_some() && part.get("type").is_some_and(|kind| kind != "icon"))
            .collect();
        named.iter().copied().find(|part| part["name"] == name).unwrap_or_else(|| {
            let names: Vec<&str> = named.iter().filter_map(|part| part["name"].as_str()).collect();
            self.fail(&format!(
                "there's no input named `{name}`{}",
                if names.is_empty() { String::new() } else { format!(": there's {}", names.join(", ")) }
            ))
        })
    }

    fn of_type(&self, kind: &str) -> Vec<&Value> {
        let mut parts = Vec::new();
        objects(&self.json, &mut parts);
        parts.into_iter().filter(|part| part.get("type").and_then(Value::as_str) == Some(kind)).collect()
    }

    fn labelled(&self, label: &str) -> Vec<&Value> {
        let mut parts = Vec::new();
        objects(&self.json, &mut parts);
        parts
            .into_iter()
            .filter(|part| {
                ["label", "title", "text"].iter().any(|key| part.get(key).and_then(Value::as_str) == Some(label))
            })
            .collect()
    }

    fn visible(&self) -> Vec<&str> {
        let mut parts = Vec::new();
        objects(&self.json, &mut parts);
        parts
            .into_iter()
            .flat_map(|part| VISIBLE.iter().filter_map(|key| part.get(key).and_then(Value::as_str)))
            .collect()
    }
}

/// What an input that wasn't given a value sends: the first of segments, and nothing for others.
fn untouched(input: &Value) -> Value {
    let first = input.pointer("/options/0/value").filter(|_| input["type"] == "segmented");
    first.cloned().unwrap_or_else(|| "".into())
}

/// Every object in `value`, itself included, depth first.
fn objects<'a>(value: &'a Value, found: &mut Vec<&'a Value>) {
    match value {
        Value::Object(object) => {
            found.push(value);
            object.values().for_each(|value| objects(value, found));
        }
        Value::Array(values) => values.iter().for_each(|value| objects(value, found)),
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::{
        Screen, button, chips, choice, field, item, section, segmented, select, submit, text, toggle, visit,
    };

    fn screen() -> TestScreen {
        TestScreen::new(
            Screen::new("Settings")
                .message("Saved")
                .child(text("Your account"))
                .child(section([item("Profile").subtitle("Name and photo").on(visit("/profile"))]))
                .child(field("name").value("Ada").error("Too short"))
                .child(toggle("digest", "Weekly digest", true))
                .child(select("size", [choice("s", "Small"), choice("m", "Medium")]).value("m"))
                .child(button("Save", submit("/settings")))
                .to_json(),
        )
    }

    #[test]
    fn a_screen_is_checked_as_a_person_sees_it() {
        screen()
            .title("Settings")
            .message("Saved")
            .sees("Your account")
            .sees("Name and")
            .sees("Small")
            .doesnt_see("Large")
            .has("toggle")
            .count("item", 1)
            .value("name", "Ada")
            .value("digest", true)
            .value("size", "m")
            .error("name", "Too short")
            .taps("Profile", "/profile")
            .taps("Save", "/settings");
    }

    #[test]
    fn an_input_with_nothing_in_it_holds_nothing() {
        let sizes = || [choice("s", "Small"), choice("m", "Medium")];
        let screen = Screen::new("New")
            .child(field("title").placeholder("What to do"))
            .child(select("size", sizes()))
            .child(segmented("range", sizes()))
            .child(chips("tags", sizes()));
        TestScreen::new(screen.to_json())
            .value("title", "")
            .value("size", "")
            .value("range", "s")
            .value("tags", [(); 0]);
    }

    fn failure(check: impl FnOnce(&TestScreen) + std::panic::UnwindSafe) -> String {
        let error = std::panic::catch_unwind(|| check(&screen())).unwrap_err();
        error.downcast_ref::<String>().cloned().unwrap_or_default()
    }

    #[test]
    fn a_failure_says_what_there_is_instead() {
        assert!(
            failure(|screen| {
                screen.title("Account");
            })
            .starts_with("the screen's title is \"Settings\", not \"Account\", on this screen:\n{")
        );
        assert!(
            failure(|screen| {
                screen.value("email", "a@b.c");
            })
            .starts_with("there's no input named `email`: there's name, digest, size")
        );
        assert!(
            failure(|screen| {
                screen.value("size", "s");
            })
            .starts_with("`size` holds \"m\", not \"s\"")
        );
        assert!(
            failure(|screen| {
                screen.taps("Save", "/elsewhere");
            })
            .starts_with("\"Save\" leads to /settings, not /elsewhere")
        );
        assert!(
            failure(|screen| {
                screen.count("item", 3);
            })
            .starts_with("there are 1 of item, not 3")
        );
    }
}
