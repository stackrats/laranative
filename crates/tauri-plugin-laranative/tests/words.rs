//! LaraNative's own words, in every language it has them in: on Android, the bridge's and each
//! plugin's `res/values*/strings.xml`; on iOS, their `Words` tables (`ios-api`'s
//! `LaraNativeWords.swift`, and a plugin's `*Words.swift`). Each language has every word English
//! has, with the same placeholders, and a word on both platforms is the same in English on both.
//! (Other languages may say it as each platform's own apps do: Dutch iOS says "Annuleer", Android
//! "Annuleren".)

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The languages, as iOS names them, and Android's `values` folder for each.
const LANGUAGES: &[(&str, &str)] = &[
    ("en", "values"),
    ("es", "values-es"),
    ("fr", "values-fr"),
    ("de", "values-de"),
    ("pt-BR", "values-pt-rBR"),
    ("it", "values-it"),
    ("nl", "values-nl"),
    ("ja", "values-ja"),
    ("zh-Hans", "values-zh-rCN"),
    ("ko", "values-ko"),
    ("ar", "values-ar"),
];

/// Words by language, then by name.
type Table = BTreeMap<String, BTreeMap<String, String>>;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The bridge's and the plugins' Android resources and iOS tables, by who has them.
fn packages() -> BTreeMap<String, (Option<PathBuf>, Option<PathBuf>)> {
    let root = root();
    let bridge = root.join("crates/tauri-plugin-laranative");
    let mut packages = BTreeMap::new();
    packages.insert(
        "the bridge".to_owned(),
        (Some(bridge.join("android/src/main/res")), Some(bridge.join("ios-api/Sources/LaraNativeWords.swift"))),
    );
    let mut plugins: Vec<PathBuf> =
        std::fs::read_dir(root.join("plugins")).unwrap().map(|entry| entry.unwrap().path()).collect();
    plugins.sort();
    for plugin in plugins {
        let name = plugin.file_name().unwrap().to_string_lossy().into_owned();
        let res = plugin.join("android/src/main/res");
        let android = res.join("values/strings.xml").is_file().then_some(res);
        let ios = std::fs::read_dir(plugin.join("ios/Sources")).ok().and_then(|files| {
            files.map(|file| file.unwrap().path()).find(|path| path.to_string_lossy().ends_with("Words.swift"))
        });
        if android.is_some() || ios.is_some() {
            packages.insert(format!("the {name} plugin"), (android, ios));
        }
    }
    packages
}

/// An Android string resource as it reads on screen.
fn unescape(text: &str) -> String {
    text.replace("\\'", "'").replace("\\\"", "\"").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

fn android(res: &Path) -> Table {
    let mut table = Table::new();
    for (language, folder) in LANGUAGES {
        let Ok(xml) = std::fs::read_to_string(res.join(folder).join("strings.xml")) else { continue };
        let words = table.entry((*language).to_owned()).or_default();
        for line in xml.lines().map(str::trim).filter(|line| line.starts_with("<string ")) {
            let name = line.split('"').nth(1).unwrap();
            let text = line.split_once('>').unwrap().1.strip_suffix("</string>").unwrap();
            assert!(words.insert(name.to_owned(), unescape(text)).is_none(), "{name} twice in {folder}");
        }
    }
    table
}

/// A Swift table, as `Words.Table` writes it: `"de": [` and its `"name": "words",` lines (the last of
/// them without the comma, where swift-format takes it away).
fn swift(file: &Path) -> Table {
    let mut table = Table::new();
    let mut language = None;
    for line in std::fs::read_to_string(file).unwrap().lines().map(str::trim) {
        if let Some(code) = line.strip_suffix("\": [").and_then(|line| line.strip_prefix('"')) {
            language = Some(code.to_owned());
            table.entry(code.to_owned()).or_default();
        } else if line.starts_with("\"laranative_") {
            let (name, text) = line.split_once("\": \"").unwrap();
            let text =
                text.trim_end_matches(',').strip_suffix('"').unwrap().replace("\\\"", "\"").replace("\\\\", "\\");
            let words = table.get_mut(language.as_ref().unwrap()).unwrap();
            assert!(words.insert(name[1..].to_owned(), text).is_none(), "{name} twice in {language:?}");
        }
    }
    table
}

/// `%1$d`, `%2$s`...: what a word's text puts other text in place of.
fn placeholders(text: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let mut rest = text;
    while let Some(at) = rest.find('%') {
        let tail = &rest[at..];
        let length = tail.find(['d', 's']).map_or(1, |end| end + 1);
        found.insert(tail[..length].to_owned());
        rest = &tail[1..];
    }
    found
}

fn complete(what: &str, table: &Table) {
    let languages: Vec<&str> = table.keys().map(String::as_str).collect();
    let expected: BTreeSet<&str> = LANGUAGES.iter().map(|(language, _)| *language).collect();
    assert_eq!(languages.iter().copied().collect::<BTreeSet<_>>(), expected, "{what}: its languages");
    let english = &table["en"];
    assert!(!english.is_empty(), "{what}: no words");
    for (language, words) in table {
        let names: BTreeSet<&String> = words.keys().collect();
        assert_eq!(names, english.keys().collect(), "{what}, {language}: its words' names");
        for (name, text) in words {
            assert!(name.starts_with("laranative_"), "{what}: {name} isn't named laranative_…");
            assert!(!text.trim().is_empty(), "{what}, {language}: {name} is empty");
            assert_eq!(placeholders(text), placeholders(&english[name]), "{what}, {language}: {name}'s placeholders");
        }
    }
}

#[test]
fn every_language_has_every_word() {
    for (package, (res, table)) in packages() {
        let android = res.map(|res| android(&res));
        let ios = table.map(|table| swift(&table));
        if let Some(android) = &android {
            complete(&format!("{package} on Android"), android);
        }
        if let Some(ios) = &ios {
            complete(&format!("{package} on iOS"), ios);
        }
        if let (Some(android), Some(ios)) = (&android, &ios) {
            for (name, text) in &ios["en"] {
                if let Some(same) = android["en"].get(name) {
                    assert_eq!(text, same, "{package}: {name} in English differs between iOS and Android");
                }
            }
        }
    }
}

#[test]
fn the_bridge_and_its_plugins_have_words() {
    let packages = packages();
    assert!(packages["the bridge"].0.is_some() && packages["the bridge"].1.is_some());
    assert!(packages.contains_key("the biometrics plugin"), "{:?}", packages.keys());
    assert_eq!(placeholders("Page %1$d of %2$d"), BTreeSet::from(["%1$d".to_owned(), "%2$d".to_owned()]));
}
