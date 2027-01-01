use laravel::model::update;
use laravel::prelude::*;

use super::books;
use crate::models::Book;

pub async fn store(mut book: Book, session: Session) -> laravel::Result<Redirect> {
    update!(book { read_at: laravel::now() }).await?;
    session.flash("status", format!("Marked “{}” as read", book.title));
    Ok(redirect!(books::index))
}

pub async fn destroy(mut book: Book, session: Session) -> laravel::Result<Redirect> {
    update!(book { read_at: None }).await?;
    session.flash("status", format!("“{}” is back on your list", book.title));
    Ok(redirect!(books::index))
}
