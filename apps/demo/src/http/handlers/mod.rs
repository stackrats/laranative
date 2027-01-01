use laranative::view::{Action, Screen, TabItem, open, tab_item};
use laravel::prelude::*;

pub mod books;
pub mod phone;
pub mod read_books;

/// Where this app's code is, for the button on each screen that shows it.
const SOURCE: &str = "https://github.com/stackrats/laranative/blob/main/apps/demo/src/http/handlers";

/// A tab's first screen: the tab bar, the last request's message, and the code that drew it.
fn screen(title: &str, file: &str, session: &Session) -> Screen {
    Screen::new(title).tab_bar(tabs()).message(session.get::<String>("status").unwrap_or_default()).action(
        "visibility",
        "See this screen's code",
        source(file),
    )
}

fn tabs() -> [TabItem; 2] {
    [tab_item("list", "Books", "/"), tab_item("phone", "Phone", "/phone")]
}

fn source(file: &str) -> Action {
    open(format!("{SOURCE}/{file}"))
}
