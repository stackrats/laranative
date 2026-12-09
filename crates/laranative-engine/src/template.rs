//! Writes a directory of templates: `name.tmpl` files have their `{{placeholders}}` filled and
//! lose the suffix, and other files, such as icons, are copied as they are.

use std::path::{Path, PathBuf};

use include_dir::{Dir, DirEntry};

use crate::Error;

/// Write `templates` into `target`, and return the files written, in order.
pub(crate) fn write(templates: &Dir<'_>, target: &Path, values: &[(&str, String)]) -> Result<Vec<PathBuf>, Error> {
    write_except(templates, target, values, &[])
}

/// Write `templates` into `target` but the files at `skip` (as the templates name them, such as
/// `src/lib.rs.tmpl`), and return the files written, in order.
pub(crate) fn write_except(
    templates: &Dir<'_>,
    target: &Path,
    values: &[(&str, String)],
    skip: &[&str],
) -> Result<Vec<PathBuf>, Error> {
    let mut written = Vec::new();
    write_dir(templates, target, values, skip, &mut written)?;
    Ok(written)
}

fn write_dir(
    dir: &Dir<'_>,
    target: &Path,
    values: &[(&str, String)],
    skip: &[&str],
    written: &mut Vec<PathBuf>,
) -> Result<(), Error> {
    for entry in dir.entries() {
        match entry {
            DirEntry::Dir(dir) => write_dir(dir, target, values, skip, written)?,
            DirEntry::File(file) if skip.iter().any(|skipped| file.path() == Path::new(skipped)) => {}
            DirEntry::File(file) => {
                let mut path = target.join(file.path());
                let contents = match path.extension().and_then(|extension| extension.to_str()) {
                    Some("tmpl") => {
                        path.set_extension("");
                        let text = String::from_utf8_lossy(file.contents());
                        fill(&text, values).into_bytes()
                    }
                    _ => file.contents().to_vec(),
                };
                // A template can't be named `.gitignore`, or Git would read it as one...
                if path.file_name().is_some_and(|name| name == "gitignore") {
                    path.set_file_name(".gitignore");
                }

                if let Some(parent) = path.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|source| Error::Write { path: parent.to_owned(), source })?;
                }
                std::fs::write(&path, contents).map_err(|source| Error::Write { path: path.clone(), source })?;
                written.push(path);
            }
        }
    }
    Ok(())
}

fn fill(text: &str, values: &[(&str, String)]) -> String {
    values.iter().fold(text.to_owned(), |text, (name, value)| text.replace(&format!("{{{{{name}}}}}"), value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn placeholders_are_filled() {
        let filled = fill("name = \"{{package}}\" # {{package}}, {{other}}", &[("package", "notes".to_owned())]);
        assert_eq!(filled, "name = \"notes\" # notes, {{other}}");
    }
}
