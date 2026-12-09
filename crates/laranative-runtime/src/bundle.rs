use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::Path;

use include_dir::{Dir, DirEntry};

/// The files a Laravel application reads while it runs, compiled into the app.
///
/// A deployed Laravel binary reads `public/` and `resources/views/` from disk. A phone has no
/// deploy step, so the app carries them and installs them into its data directory, again only
/// when they change.
///
/// ```ignore
/// static PUBLIC: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../public");
/// static VIEWS: include_dir::Dir = include_dir::include_dir!("$CARGO_MANIFEST_DIR/../resources/views");
///
/// let bundle = laranative_runtime::Bundle::new(&PUBLIC, &VIEWS);
/// ```
#[derive(Debug, Clone, Copy)]
pub struct Bundle {
    public: &'static Dir<'static>,
    views: &'static Dir<'static>,
}

impl Bundle {
    pub const fn new(public: &'static Dir<'static>, views: &'static Dir<'static>) -> Self {
        Self { public, views }
    }

    /// Install the files into `base_path`, unless the same files are already there.
    ///
    /// # Errors
    ///
    /// Returns an error when the files can't be written.
    pub fn install(&self, base_path: &Path) -> io::Result<()> {
        let stamp = base_path.join(".bundle");
        let fingerprint = self.fingerprint();
        if std::fs::read_to_string(&stamp).is_ok_and(|installed| installed == fingerprint) {
            return Ok(());
        }

        for (dir, target) in [(self.public, "public"), (self.views, "resources/views")] {
            let target = base_path.join(target);
            match std::fs::remove_dir_all(&target) {
                Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
            std::fs::create_dir_all(&target)?;
            dir.extract(&target)?;
        }
        // Vite's dev server writes `public/hot` while it runs on the laptop. Built into the app,
        // it would send the phone to the laptop for its scripts and styles...
        match std::fs::remove_file(base_path.join("public/hot")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }

        std::fs::write(stamp, fingerprint)
    }

    fn fingerprint(&self) -> String {
        let mut hasher = DefaultHasher::new();
        hash_dir(self.public, &mut hasher);
        hash_dir(self.views, &mut hasher);
        format!("{:016x}", hasher.finish())
    }
}

fn hash_dir(dir: &Dir<'_>, hasher: &mut DefaultHasher) {
    for entry in dir.entries() {
        match entry {
            DirEntry::Dir(dir) => hash_dir(dir, hasher),
            DirEntry::File(file) => {
                file.path().hash(hasher);
                file.contents().hash(hasher);
            }
        }
    }
}
