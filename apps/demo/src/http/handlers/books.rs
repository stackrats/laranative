use laranative::view::{
    Item, Screen, button, choice, empty, item, keyed, menu_item, radio, section, submit, text, visit,
};
use laravel::model::create;
use laravel::prelude::*;

use super::{screen, source};
use crate::models::{Book, SHELF};

#[laravel::input]
#[validate(anyone)]
pub struct NewBook {
    /// Its place on the shelf: there's nothing to type.
    #[validate(required)]
    pub book: usize,
}

pub async fn index(session: Session) -> laravel::Result<Screen> {
    let unread = Book::unread().await?;
    let read = Book::read().await?;

    let mut screen =
        screen("Reading list", "books.rs", &session).floating("add", "Add a book", visit("/books/create").sheet());

    if unread.is_empty() && read.is_empty() {
        screen = screen.child(empty("No books left").icon("list").message("Tap + to add one."));
    }
    if !unread.is_empty() {
        let rows = unread.iter().map(|book| keyed(row_key(book), unread_row(book)));
        screen = screen.child(keyed("unread", section(rows).title("To read").footer("Swipe a book to mark it read.")));
    }
    if !read.is_empty() {
        let rows = read.iter().map(|book| keyed(row_key(book), read_row(book)));
        screen = screen.child(keyed("read", section(rows).title("Read")));
    }

    Ok(screen.child(
        text("This is a Laravel app, and this copy is only yours. It's deleted soon after you leave.")
            .caption()
            .muted(),
    ))
}

pub async fn create() -> laravel::Result<Screen> {
    let listed: Vec<String> = Book::query().get().await?.into_iter().map(|book| book.title).collect();
    let choices: Vec<_> = SHELF
        .iter()
        .enumerate()
        .filter(|(_, (title, _))| !listed.iter().any(|listed| listed == title))
        .map(|(place, (title, author))| choice(place.to_string(), *title).subtitle(*author))
        .collect();

    let screen = Screen::new("Add a book");
    if choices.is_empty() {
        return Ok(screen.child(empty("That's the whole shelf").icon("check-circle")));
    }
    Ok(screen.child(section([radio("book", choices)])).child(button("Add", submit("/books")).full_width()))
}

pub async fn store(session: Session, Valid(input): Valid<NewBook>) -> laravel::Result<Redirect> {
    let Some((title, author)) = SHELF.get(input.book) else {
        return Err(laravel::abort(404));
    };
    if !Book::query().filter(Book::title.eq(*title)).exists().await? {
        create!(Book { title: *title, author: *author }).await?;
        session.flash("status", format!("Added “{title}”"));
    }
    Ok(redirect!(index))
}

pub async fn show(book: Book) -> Screen {
    let path = format!("/books/{}", book.id);
    let read = format!("{path}/read");
    let (state, mark) = if book.read_at.is_some() {
        ("Read", button("Move back to “To read”", submit(read).method("delete")).full_width())
    } else {
        ("To read", button("Mark read", submit(read)).full_width())
    };

    Screen::new(&book.title)
        .action("visibility", "See this screen's code", source("books.rs"))
        .child(section([item("Author").detail(&book.author), item("On your list as").detail(state)]))
        .child(mark)
        .child(section([item("Remove from the list").danger().on(submit(path).method("delete").confirm_destructive(
            format!("Remove “{}”?", book.title),
            "You can add it again.",
            "Remove",
        ))]))
}

pub async fn destroy(book: Book, session: Session) -> laravel::Result<Redirect> {
    session.flash("status", format!("Removed “{}”", book.title));
    book.delete().await?;
    Ok(redirect!(index))
}

fn unread_row(book: &Book) -> Item {
    row(book).swipe([menu_item("Mark read", submit(format!("/books/{}/read", book.id))).icon("check")])
}

fn read_row(book: &Book) -> Item {
    row(book).swipe([menu_item("To read", submit(format!("/books/{}/read", book.id)).method("delete")).icon("refresh")])
}

fn row(book: &Book) -> Item {
    item(&book.title).subtitle(&book.author).on(visit(format!("/books/{}", book.id)))
}

fn row_key(book: &Book) -> String {
    format!("book-{}", book.id)
}
