use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::path::Path;

use include_dir::{Dir, DirEntry};

/// The files a Laravel application reads while it runs, compiled into the app.
///
/// A deployed Laravel binary reads `public/`, `resources/views/` and `lang/` from disk. A phone has
/// no deploy step, so the app carries them and installs them into its data directory, again only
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
    translations: Option<&'static Dir<'static>>,
}

impl Bundle {
    pub const fn new(public: &'static Dir<'static>, views: &'static Dir<'static>) -> Self {
        Self { public, views, translations: None }
    }

    /// The app's language files too, its `lang/` folder.
    #[must_use]
    pub const fn translations(mut self, translations: &'static Dir<'static>) -> Self {
        self.translations = Some(translations);
        self
    }

    /// Install the files into `base_path`, unless the same files are already there.
    ///
    /// # Errors
    ///
    /// Returns an error when the files can't be written.
    pub fn install(&self, base_path: &Path) -> io::Result<()> {
        let fingerprint = self.fingerprint();
        if installed(base_path).is_some_and(|installed| installed == fingerprint) {
            return Ok(());
        }

        begin(base_path)?;
        for folder in FOLDERS {
            self.extract(folder, base_path)?;
        }
        finish(base_path, &fingerprint)
    }

    /// Put `folder`'s files, one of [`FOLDERS`], in place of those in `base_path`.
    pub(crate) fn extract(&self, folder: &str, base_path: &Path) -> io::Result<()> {
        let target = clear(folder, base_path)?;
        if folder == VIEWS {
            return self.views.extract(&target);
        }
        if folder == LANG {
            return self.translations.map_or(Ok(()), |translations| translations.extract(&target));
        }
        self.public.extract(&target)?;
        // Vite's dev server writes `public/hot` while it runs on the laptop. Built into the app,
        // it would send the phone to the laptop for its scripts and styles...
        match std::fs::remove_file(target.join("hot")) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
            _ => Ok(()),
        }
    }

    /// What tells these files from another build's.
    pub(crate) fn fingerprint(&self) -> String {
        let mut hasher = DefaultHasher::new();
        hash_dir(self.public, &mut hasher);
        hash_dir(self.views, &mut hasher);
        if let Some(translations) = self.translations {
            hash_dir(translations, &mut hasher);
        }
        format!("{:016x}", hasher.finish())
    }
}

/// The folders of an app's base path its bundle fills.
pub(crate) const PUBLIC: &str = "public";
pub(crate) const VIEWS: &str = "resources/views";
pub(crate) const LANG: &str = "lang";
pub(crate) const FOLDERS: [&str; 3] = [PUBLIC, VIEWS, LANG];

/// Says which files are installed, beside them.
const STAMP: &str = ".bundle";

/// Which files are installed in `base_path`, once they all are.
pub(crate) fn installed(base_path: &Path) -> Option<String> {
    std::fs::read_to_string(base_path.join(STAMP)).ok()
}

/// Start installing other files: until [`finish`], `base_path` has none that can be counted on, so
/// an install that's interrupted starts again when the app does.
pub(crate) fn begin(base_path: &Path) -> io::Result<()> {
    match std::fs::remove_file(base_path.join(STAMP)) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

pub(crate) fn finish(base_path: &Path, installed: &str) -> io::Result<()> {
    std::fs::write(base_path.join(STAMP), installed)
}

/// `folder` in `base_path`, empty.
pub(crate) fn clear(folder: &str, base_path: &Path) -> io::Result<std::path::PathBuf> {
    let target = base_path.join(folder);
    match std::fs::remove_dir_all(&target) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
        _ => {}
    }
    std::fs::create_dir_all(&target)?;
    Ok(target)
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
