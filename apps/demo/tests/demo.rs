//! The demo's screens, as a phone gets them, and what its taps do.

use app::models::{Book, SHELF};
use laranative::testing::AssertScreen;
use laravel::testing::prelude::*;

#[laravel::test]
async fn it_starts_with_books_to_swipe(app: Application) -> laravel::Result<()> {
    let hobbit = Book::query().filter(Book::title.eq("The Hobbit")).first_or_fail().await?;

    app.get("/").await.assert_ok().assert_screen(|screen| {
        screen
            .title("Reading list")
            .sees("The Hobbit")
            .sees("To read")
            .sees("Dune")
            .taps("Mark read", &format!("/books/{}/read", hobbit.id))
            .opens_sheet("Add a book", "/books/create");
    });
    Ok(())
}

#[laravel::test]
async fn a_swipe_marks_a_book_read_and_back(app: Application) -> laravel::Result<()> {
    let emma = Book::query().filter(Book::title.eq("Emma")).first_or_fail().await?;
    let path = format!("/books/{}/read", emma.id);

    let marked = app.post(&path).json(json!({})).await;
    marked.assert_redirect_to("/");
    assert!(Book::find_or_fail(emma.id).await?.read_at.is_some());
    app.get("/").with_cookies_from(&marked).await.assert_screen(|screen| {
        screen.message("Marked “Emma” as read");
    });

    app.delete(&path).await.assert_redirect_to("/");
    assert!(Book::find_or_fail(emma.id).await?.read_at.is_none());
    Ok(())
}

#[laravel::test]
async fn a_book_is_added_from_the_shelf_once(app: Application) -> laravel::Result<()> {
    let place = SHELF.iter().position(|(title, _)| *title == "Kindred").expect("it's on the shelf");

    app.get("/books/create").await.assert_screen(|screen| {
        // Only what isn't on the list yet...
        screen.sees("Kindred").doesnt_see("Emma").taps("Add", "/books");
    });
    for _ in 0..2 {
        app.post("/books").json(json!({ "book": place.to_string() })).await.assert_redirect_to("/");
    }
    assert_eq!(Book::query().filter(Book::title.eq("Kindred")).count().await?, 1);
    Ok(())
}

#[laravel::test]
async fn nothing_typed_reaches_the_list(app: Application) -> laravel::Result<()> {
    let before = Book::query().count().await?;

    app.post("/books").json(json!({ "book": "999" })).await.assert_not_found();
    app.post("/books").json(json!({ "book": "My own title" })).await.assert_status(422);
    app.post("/books").json(json!({ "title": "My own title", "author": "Me" })).await.assert_status(422);

    assert_eq!(Book::query().count().await?, before);
    Ok(())
}

#[laravel::test]
async fn a_book_can_be_removed(app: Application) -> laravel::Result<()> {
    let emma = Book::query().filter(Book::title.eq("Emma")).first_or_fail().await?;

    app.get(format!("/books/{}", emma.id)).await.assert_screen(|screen| {
        screen.title("Emma").sees("Jane Austen").taps("Mark read", &format!("/books/{}/read", emma.id));
    });
    app.delete(format!("/books/{}", emma.id)).await.assert_redirect_to("/");
    app.get(format!("/books/{}", emma.id)).await.assert_not_found();
    Ok(())
}

#[laravel::test]
async fn no_screen_has_anywhere_to_type(app: Application) {
    for path in ["/", "/books/create", "/books/1", "/phone"] {
        app.get(path).await.assert_ok().assert_screen(|screen| {
            screen.count("field", 0).count("richtext", 0);
        });
    }
}

#[laravel::test]
async fn the_phone_tab_says_when_a_phone_cant(app: Application) {
    app.get("/phone").await.assert_screen(|screen| {
        screen
            .title("Your phone")
            .taps("Success", "/phone/feel/success")
            .taps("Check it's you", "/phone/confirm")
            .taps("Remind me in 10 seconds", "/phone/remind")
            .taps("Share LaraNative", "/phone/share");
    });

    // There's no phone in a test...
    let felt = app.post("/phone/feel/success").json(json!({})).await;
    felt.assert_redirect_to("/phone");
    app.get("/phone").with_cookies_from(&felt).await.assert_screen(|screen| {
        screen.message("This phone couldn't do that");
    });
    app.post("/phone/feel/tickle").json(json!({})).await.assert_not_found();
}
