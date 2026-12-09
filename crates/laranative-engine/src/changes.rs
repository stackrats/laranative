//! A change to several of an app's files, made whole or not at all: each file is read once and
//! changed in memory, and only once all of them are worked out are they written, together. If
//! one can't be written, those written before it go back as they were. `laranative plugin add`
//! and `remove` change the app's `Cargo.toml`s and its Android and iOS projects this way, so one
//! that fails part way, such as on a plugin whose manifest doesn't hold together, leaves every file
//! as it was.

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};

use toml_edit::DocumentMut;

use crate::Error;
use crate::events::{Event, Reporter};

/// The files a change reads and writes, as it has them so far.
#[derive(Default)]
pub(crate) struct Changes {
    files: BTreeMap<PathBuf, File>,
}

struct File {
    /// What's on disk: none when there's no file.
    before: Option<Vec<u8>>,
    /// What the change makes of it: none to take it away.
    after: Option<Vec<u8>>,
    /// What changed, for people.
    changes: Vec<String>,
}

impl Changes {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    fn file(&mut self, path: &Path) -> Result<&mut File, Error> {
        if !self.files.contains_key(path) {
            let before = match std::fs::read(path) {
                Ok(bytes) => Some(bytes),
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => None,
                Err(source) => return Err(Error::Read { path: path.to_owned(), source }),
            };
            self.files.insert(path.to_owned(), File { after: before.clone(), before, changes: Vec::new() });
        }
        Ok(self.files.get_mut(path).expect("just added"))
    }

    /// The file at `path`, as the change has it so far: none when there's no file.
    pub(crate) fn bytes(&mut self, path: &Path) -> Result<Option<Vec<u8>>, Error> {
        Ok(self.file(path)?.after.clone())
    }

    /// The text of the file at `path`, as the change has it so far: none when there's no file.
    pub(crate) fn text(&mut self, path: &Path) -> Result<Option<String>, Error> {
        match self.bytes(path)? {
            None => Ok(None),
            Some(bytes) => String::from_utf8(bytes).map(Some).map_err(|_| Error::Read {
                path: path.to_owned(),
                source: std::io::Error::new(std::io::ErrorKind::InvalidData, "it isn't UTF-8"),
            }),
        }
    }

    /// The `Cargo.toml` at `path`, as the change has it so far.
    pub(crate) fn manifest(&mut self, path: &Path) -> Result<DocumentMut, Error> {
        let text = self.text(path)?.ok_or_else(|| Error::Read {
            path: path.to_owned(),
            source: std::io::Error::new(std::io::ErrorKind::NotFound, "there's no such file"),
        })?;
        text.parse()
            .map_err(|error: toml_edit::TomlError| Error::Toml { path: path.to_owned(), message: error.to_string() })
    }

    /// Make the file at `path` `contents`, for the reason `change`.
    pub(crate) fn write(&mut self, path: &Path, contents: impl Into<Vec<u8>>, change: &str) -> Result<(), Error> {
        let contents = contents.into();
        let file = self.file(path)?;
        if file.after.as_deref() == Some(contents.as_slice()) {
            return Ok(());
        }
        file.after = Some(contents);
        if !file.changes.iter().any(|said| said == change) {
            file.changes.push(change.to_owned());
        }
        Ok(())
    }

    /// Take the file at `path` away, if it's there, for the reason `change`.
    pub(crate) fn remove(&mut self, path: &Path, change: &str) -> Result<(), Error> {
        let file = self.file(path)?;
        if file.after.is_none() {
            return Ok(());
        }
        file.after = None;
        file.changes.push(change.to_owned());
        Ok(())
    }

    /// Write every file the change changed, then say what changed. If one can't be written, those
    /// written before it go back as they were, and nothing is said.
    ///
    /// # Errors
    ///
    /// Returns the error of the file that couldn't be written.
    pub(crate) fn commit(self, reporter: &dyn Reporter) -> Result<(), Error> {
        let changed: Vec<(PathBuf, File)> =
            self.files.into_iter().filter(|(_, file)| file.before != file.after).collect();
        for (done, (path, file)) in changed.iter().enumerate() {
            if let Err(error) = put(path, file.after.as_deref()) {
                for (path, file) in changed.iter().take(done) {
                    if let Err(undo) = put(path, file.before.as_deref()) {
                        reporter.report(Event::Warning {
                            message: format!("{} couldn't be put back as it was: {undo}", path.display()),
                        });
                    }
                }
                return Err(error);
            }
        }
        for (path, file) in changed {
            for change in file.changes {
                reporter.report(Event::Updated { path: path.clone(), change });
            }
        }
        Ok(())
    }
}

/// Make the file at `path` `contents`, or take it away: whole, through a file beside it that takes
/// its place, so it's never left half written.
fn put(path: &Path, contents: Option<&[u8]>) -> Result<(), Error> {
    let failed = |source| Error::Write { path: path.to_owned(), source };
    let Some(contents) = contents else {
        return match std::fs::remove_file(path) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => Err(failed(error)),
            _ => Ok(()),
        };
    };
    let parent = path.parent().filter(|parent| !parent.as_os_str().is_empty()).unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent).map_err(failed)?;
    let mut next = tempfile::NamedTempFile::new_in(parent).map_err(failed)?;
    next.write_all(contents).map_err(failed)?;
    if let Ok(metadata) = std::fs::metadata(path) {
        next.as_file().set_permissions(metadata.permissions()).map_err(failed)?;
    }
    next.persist(path).map_err(|error| failed(error.error))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_change_is_written_whole_or_not_at_all() {
        let dir = tempfile::tempdir().unwrap();
        let (one, two) = (dir.path().join("one.txt"), dir.path().join("two.txt"));
        let sibling = dir.path().join("one.txt.laranative-new");
        std::fs::write(&one, "one").unwrap();
        std::fs::write(&sibling, "unrelated").unwrap();

        let mut changes = Changes::new();
        changes.write(&one, "uno", "Spanish").unwrap();
        changes.write(&two, "dos", "Spanish").unwrap();
        assert_eq!(changes.text(&one).unwrap().as_deref(), Some("uno"));
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "one", "nothing's written until the end");
        changes.commit(&crate::events::ignore()).unwrap();
        assert_eq!(std::fs::read_to_string(&one).unwrap(), "uno");
        assert_eq!(std::fs::read_to_string(&two).unwrap(), "dos");
        assert_eq!(std::fs::read_to_string(&sibling).unwrap(), "unrelated");

        // A file that can't be written (its folder is read-only) puts back those written before it.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;

            let locked = dir.path().join("p-locked");
            std::fs::create_dir(&locked).unwrap();
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o555)).unwrap();
            let mut changes = Changes::new();
            changes.write(&one, "eins", "German").unwrap();
            changes.write(&locked.join("three.txt"), "drei", "German").unwrap();
            changes.remove(&two, "German").unwrap();
            let failed = changes.commit(&crate::events::ignore());
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o755)).unwrap();
            assert!(failed.is_err());
            assert_eq!(std::fs::read_to_string(&one).unwrap(), "uno");
            assert_eq!(std::fs::read_to_string(&two).unwrap(), "dos");
            assert!(!locked.join("three.txt").exists());
        }
    }
}
