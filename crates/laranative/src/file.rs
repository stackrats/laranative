//! Picking files with the phone's own picker, showing them in its own viewer, and moving and
//! copying files within the app's storage, by native code.
//!
//! In the app, Laravel's own file functions reach the same storage; these are for files native
//! code works with, such as before sharing them.

use serde::Deserialize;
use serde_json::{Value, json};

use crate::{Error, call};

/// A file the owner picked, copied into the app's storage: it's the app's to keep, move or
/// delete. In dev mode, it's on the laptop.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[non_exhaustive]
pub struct PickedFile {
    /// Where the copy is.
    pub path: String,
    /// Its name, as the owner saw it.
    pub name: String,
    /// What kind of file it is, such as `application/pdf`.
    pub mime_type: String,
    /// How big it is, in bytes.
    pub size: u64,
}

/// The phone's own file picker, which [`picker`] makes: files on the phone, and on the cloud
/// drives it has.
#[derive(Debug, Clone, Default)]
#[must_use]
pub struct Picker {
    types: Vec<String>,
    multiple: bool,
}

/// The phone's own file picker, for any kind of file unless [`types`](Picker::types) says.
///
/// ```no_run
/// # async fn attach() -> Result<(), laranative::Error> {
/// let files = laranative::file::picker().types(["application/pdf"]).pick().await?;
/// # Ok(())
/// # }
/// ```
pub fn picker() -> Picker {
    Picker::default()
}

impl Picker {
    /// Only these kinds, as MIME types: `application/pdf`, or `image/*` for any image.
    pub fn types<T: Into<String>>(mut self, types: impl IntoIterator<Item = T>) -> Self {
        self.types = types.into_iter().map(Into::into).collect();
        self
    }

    /// As many as the owner picks, rather than one.
    pub const fn multiple(mut self) -> Self {
        self.multiple = true;
        self
    }

    /// Ask, and wait for the owner to pick: none, when they don't.
    ///
    /// # Errors
    ///
    /// Fails outside a native app, or when a file can't be copied.
    pub async fn pick(self) -> Result<Vec<PickedFile>, Error> {
        let answer = call("File.Pick", json!({ "types": self.types, "multiple": self.multiple })).await?;
        Ok(answer.get("files").and_then(|files| serde_json::from_value(files.clone()).ok()).unwrap_or_default())
    }
}

/// Show the file at `path`, such as a PDF the app made: on Android in the owner's app for that
/// kind of file, and on iOS in the system's own viewer, over the app, where it can be shared and
/// printed too. The owner comes back to where they were.
///
/// The file is one the app keeps: in `storage/app`, in its temporary folder, or one the owner
/// [picked](picker).
///
/// # Errors
///
/// Fails outside a native app, when there's no such file or it isn't the app's, and with the code
/// `UNAVAILABLE` when nothing on the phone opens that kind of file: offer
/// [`share::file`](crate::share::file) then.
pub async fn open(path: &str) -> Result<(), Error> {
    call("File.Open", json!({ "path": path })).await.map(|_| ())
}

/// Move `from` to `to`.
///
/// # Errors
///
/// Fails outside a native app, or when the move does.
pub async fn move_file(from: &str, to: &str) -> Result<(), Error> {
    checked("File.Move", call("File.Move", json!({ "from": from, "to": to })).await?)
}

/// Copy `from` to `to`.
///
/// # Errors
///
/// Fails outside a native app, or when the copy does.
pub async fn copy(from: &str, to: &str) -> Result<(), Error> {
    checked("File.Copy", call("File.Copy", json!({ "from": from, "to": to })).await?)
}

fn checked(function: &str, answer: Value) -> Result<(), Error> {
    if answer.get("success").and_then(Value::as_bool) == Some(false) {
        let message = answer.get("error").and_then(Value::as_str).unwrap_or("it failed").to_owned();
        return Err(Error::Native { function: function.to_owned(), code: "FILE_FAILED".to_owned(), message });
    }
    Ok(())
}
