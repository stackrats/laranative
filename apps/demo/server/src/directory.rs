//! Where the visitors' copies of the app keep their files, for as long as they're here.

use std::fs::{DirBuilder, File};
use std::io;
use std::path::{Path, PathBuf};

use tempfile::TempDir;

/// Always the same directory, so that what a server left when it was killed goes when the next
/// one starts.
pub(crate) struct Directory {
    path: PathBuf,
    /// Held while the server runs: emptying the directory under another would break its visits.
    _lock: File,
}

impl Directory {
    /// Take `path`, make it if it isn't there, and empty it.
    pub(crate) fn open(path: PathBuf) -> io::Result<Self> {
        make_private(&path)?;
        let lock = File::options().create(true).write(true).truncate(false).open(path.join("lock"))?;
        lock.try_lock().map_err(|_| io::Error::other(format!("Another demo server is using {}.", path.display())))?;
        let directory = Self { path, _lock: lock };
        directory.empty()?;
        Ok(directory)
    }

    fn visitors(&self) -> PathBuf {
        self.path.join("visitors")
    }

    /// A directory for one visitor, deleted when it's dropped.
    pub(crate) fn for_visitor(&self) -> io::Result<TempDir> {
        // Computers clean their temporary directories, so these may have gone...
        make_private(&self.path)?;
        make_private(&self.visitors())?;
        tempfile::Builder::new().prefix("visitor-").tempdir_in(self.visitors())
    }

    pub(crate) fn empty(&self) -> io::Result<()> {
        match std::fs::remove_dir_all(self.visitors()) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }
}

/// Make `path` a directory that only this user can look in. One that's there already has to be
/// that too: anyone on the computer can make one in its temporary directory first.
fn make_private(path: &Path) -> io::Result<()> {
    let mut builder = DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(path) {
        Err(error) if error.kind() != io::ErrorKind::AlreadyExists => return Err(error),
        _ => {}
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;

        let found = std::fs::symlink_metadata(path)?;
        if !found.is_dir() || found.uid() != rustix::process::getuid().as_raw() || found.mode() & 0o077 != 0 {
            return Err(io::Error::other(format!("{} isn't a directory only this user can open.", path.display())));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_killed_server_left_goes_when_the_next_starts() {
        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().join("demo");
        let directory = Directory::open(path.clone()).unwrap();
        let left = directory.for_visitor().unwrap().keep();
        std::fs::write(left.join("app.sqlite"), "books").unwrap();

        // Not while the first is still running...
        assert!(Directory::open(path.clone()).is_err());
        assert!(left.exists());
        drop(directory);
        let next = Directory::open(path.clone()).unwrap();
        assert!(!left.exists());

        // The computer cleans its temporary directory while the server runs...
        std::fs::remove_dir_all(&path).unwrap();
        assert!(next.for_visitor().is_ok());
    }

    #[cfg(unix)]
    #[test]
    fn nobody_else_can_look_in_or_choose_where_it_is() {
        use std::os::unix::fs::{PermissionsExt as _, symlink};

        let parent = tempfile::tempdir().unwrap();
        let path = parent.path().join("demo");
        let directory = Directory::open(path.clone()).unwrap();
        let _visitor = directory.for_visitor().unwrap();
        for path in [&path, &path.join("visitors")] {
            assert_eq!(std::fs::metadata(path).unwrap().permissions().mode() & 0o777, 0o700);
        }

        let elsewhere = parent.path().join("elsewhere");
        symlink(&path, &elsewhere).unwrap();
        assert!(Directory::open(elsewhere).is_err());

        let open = parent.path().join("open");
        std::fs::create_dir(&open).unwrap();
        std::fs::set_permissions(&open, std::fs::Permissions::from_mode(0o777)).unwrap();
        assert!(Directory::open(open).is_err());
    }
}
