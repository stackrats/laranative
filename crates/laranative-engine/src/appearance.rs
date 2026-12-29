//! How the app looks before its first screen: its icon, made from one image in every size each
//! phone wants, and its splash screen's colour.
//!
//! The icon's image is kept in `native/app-icon.png` (or `.svg`): square, and best at 1024 pixels.
//! `laranative icon` puts it there, and each build makes the icons from it again when it's changed,
//! or the Android or Xcode project is new. iOS icons can't be see-through: `NATIVE_ICON_BACKGROUND`
//! is the colour behind it there. An app without an image has the icons in `native/icons`, from when
//! its Android or Xcode project is made: LaraNative's, until it has its own.
//!
//! The splash screen is a colour, in the app's `.env`, which Android 12 and later show with the
//! icon in the middle, and iOS shows by itself:
//!
//! | Key | What it is |
//! | --- | --- |
//! | `NATIVE_SPLASH_BACKGROUND` | The splash screen's colour, as `#1b1b18` |
//! | `NATIVE_SPLASH_BACKGROUND_DARK` | Its colour in dark mode: the other's, if it isn't set |
//! | `NATIVE_ICON_BACKGROUND` | The colour behind the icon on iOS: white, if it isn't set |
//!
//! Without a splash colour, the phones' own show: white, or black in dark mode.

use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};

use crate::config::parse_env;
use crate::events::{Event, Reporter};
use crate::project::Project;
use crate::updates::Platform;
use crate::{Error, process};

pub const SPLASH: &str = "NATIVE_SPLASH_BACKGROUND";
pub const SPLASH_DARK: &str = "NATIVE_SPLASH_BACKGROUND_DARK";
pub const ICON_BACKGROUND: &str = "NATIVE_ICON_BACKGROUND";

/// The icon's image, in `native/`, by its kind.
const ICON_FILES: [&str; 2] = ["app-icon.png", "app-icon.svg"];

/// What the icons were last made from, so a build makes them again only when that changes.
const ICON_STAMP: &str = "gen/.laranative-icons";

const BEGIN_SPLASH: &str = "<!-- LaraNative: the splash screen, from NATIVE_SPLASH_BACKGROUND -->";
const END_SPLASH: &str = "<!-- LaraNative: end of the splash screen -->";

/// The iOS launch screen's colour, in the Xcode project's assets.
const LAUNCH_COLOUR: &str = "LaunchBackground";

/// A colour, as `#rgb` or `#rrggbb`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Colour(pub u8, pub u8, pub u8);

impl Colour {
    /// # Errors
    ///
    /// Says what a colour looks like, when `text` isn't one.
    pub fn parse(text: &str) -> Result<Self, String> {
        let hex = text.trim().trim_start_matches('#');
        let digits: Vec<u8> = hex
            .chars()
            .map(|c| c.to_digit(16).and_then(|digit| u8::try_from(digit).ok()))
            .collect::<Option<_>>()
            .ok_or_else(|| format!("\"{text}\" isn't a colour: write it as #1b1b18"))?;
        match digits[..] {
            [r, g, b] => Ok(Self(r * 17, g * 17, b * 17)),
            [r1, r2, g1, g2, b1, b2] => Ok(Self(r1 * 16 + r2, g1 * 16 + g2, b1 * 16 + b2)),
            _ => Err(format!("\"{text}\" isn't a colour: write it as #1b1b18")),
        }
    }

    pub fn hex(self) -> String {
        format!("#{:02x}{:02x}{:02x}", self.0, self.1, self.2)
    }
}

/// The app's appearance settings, from the environment, then its `.env`.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
struct Settings {
    splash: Option<Colour>,
    splash_dark: Option<Colour>,
    icon_background: Option<Colour>,
}

impl Settings {
    fn of(project: &Project) -> Result<Self, Error> {
        let path = project.dir.join(".env");
        let file = parse_env(&std::fs::read_to_string(&path).unwrap_or_default());
        let get = |key: &str| -> Result<Option<Colour>, Error> {
            let value = std::env::var(key).ok().or_else(|| file.get(key).cloned());
            match value.map(|value| value.trim().to_owned()).filter(|value| !value.is_empty()) {
                None => Ok(None),
                Some(value) => Colour::parse(&value)
                    .map(Some)
                    .map_err(|message| Error::Manifest { path: path.clone(), message: format!("{key}: {message}") }),
            }
        };
        Ok(Self { splash: get(SPLASH)?, splash_dark: get(SPLASH_DARK)?, icon_background: get(ICON_BACKGROUND)? })
    }

    /// The colour behind the icon on iOS.
    fn behind_icon(&self) -> Colour {
        self.icon_background.unwrap_or(Colour(255, 255, 255))
    }
}

/// Bring the Android and Xcode projects, those there are, up to date with the icon's image and
/// the splash screen's colours.
///
/// # Errors
///
/// Returns an error for a colour that isn't one, when the icons can't be made, or when a file
/// can't be read or written.
pub fn sync(project: &Project, reporter: &dyn Reporter) -> Result<(), Error> {
    let settings = Settings::of(project)?;
    sync_icons(project, &settings, reporter)?;
    sync_android_splash(project, &settings, reporter)?;
    sync_ios_splash(project, &settings, reporter)
}

/// The icon's image the app keeps, if it has one.
pub fn icon_source(project: &Project) -> Option<PathBuf> {
    ICON_FILES.iter().map(|name| project.native_dir().join(name)).find(|path| path.is_file())
}

/// A PNG's width and height, from its header.
fn png_size(bytes: &[u8]) -> Option<(u32, u32)> {
    if bytes.len() < 24 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" || &bytes[12..16] != b"IHDR" {
        return None;
    }
    let number = |at: usize| u32::from_be_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]);
    Some((number(16), number(20)))
}

/// Make `image` the app's icon: kept in `native/`, and made in every size for the Android and
/// Xcode projects there are, with `background` behind it on iOS. Returns where it's kept.
///
/// # Errors
///
/// Returns an error when the image isn't a square PNG or an SVG, or the icons can't be made.
pub fn set_icon(
    project: &Project,
    image: &Path,
    background: Option<&str>,
    reporter: &dyn Reporter,
) -> Result<PathBuf, Error> {
    if !project.is_installed() {
        return Err(Error::NotInstalled);
    }
    let extension = image.extension().and_then(|extension| extension.to_str()).map(str::to_ascii_lowercase);
    let bytes = std::fs::read(image).map_err(|source| Error::Read { path: image.to_owned(), source })?;
    let kept = match extension.as_deref() {
        Some("png") => {
            let (width, height) = png_size(&bytes)
                .ok_or_else(|| Error::Manifest { path: image.to_owned(), message: "it isn't a PNG".to_owned() })?;
            if width != height {
                return Err(Error::Manifest {
                    path: image.to_owned(),
                    message: format!("an icon is square, and this is {width} by {height} pixels"),
                });
            }
            if width < 1024 {
                reporter.report(Event::Warning {
                    message: format!(
                        "the image is {width} pixels: the App Store's icon is 1024, so it'll look soft there"
                    ),
                });
            }
            "app-icon.png"
        }
        Some("svg") => "app-icon.svg",
        _ => {
            return Err(Error::Manifest {
                path: image.to_owned(),
                message: "an icon is a square PNG, best at 1024 pixels, or an SVG".to_owned(),
            });
        }
    };
    if let Some(background) = background {
        let colour =
            Colour::parse(background).map_err(|message| Error::Manifest { path: project.dir.join(".env"), message })?;
        set_env(project, ICON_BACKGROUND, &colour.hex(), reporter)?;
    }
    for name in ICON_FILES {
        let path = project.native_dir().join(name);
        if name != kept && path.is_file() {
            std::fs::remove_file(&path).map_err(|source| Error::Write { path, source })?;
        }
    }
    let path = project.native_dir().join(kept);
    std::fs::write(&path, &bytes).map_err(|source| Error::Write { path: path.clone(), source })?;
    reporter.report(Event::Updated { path: path.clone(), change: "the app's icon".to_owned() });
    // ...and the icons, made now, whatever was made before...
    let _ = std::fs::remove_file(project.native_dir().join(ICON_STAMP));
    sync_icons(project, &Settings::of(project)?, reporter)?;
    Ok(path)
}

/// What the icons are made from, and for which projects: they're made again when it changes.
fn icon_stamp(project: &Project, source: &Path, settings: &Settings) -> Option<String> {
    let bytes = std::fs::read(source).ok()?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    bytes.hash(&mut hasher);
    let made_for: Vec<&str> =
        ["gen/android", "gen/apple"].into_iter().filter(|dir| project.native_dir().join(dir).is_dir()).collect();
    // (`opaque`: from 0.4.1, iOS's have no alpha channel, so an app's from before are made again.)
    Some(format!("{:016x} {} {} opaque\n", hasher.finish(), settings.behind_icon().hex(), made_for.join(",")))
}

/// Give the project Tauri has just made for `platform` the icons in `native/icons`, in place of
/// Tauri's own: LaraNative's, until the app has others. The app's image, if it keeps one, makes
/// them again after ([`sync`]).
///
/// # Errors
///
/// Returns an error for a colour that isn't one, or when an icon can't be read or written.
pub fn place_icons(project: &Project, platform: Platform) -> Result<(), Error> {
    let native = project.native_dir();
    match platform {
        Platform::Android => copy_files(&native.join("icons/android"), &native.join("gen/android/app/src/main/res")),
        Platform::Ios => {
            let icons = native.join("gen/apple/Assets.xcassets/AppIcon.appiconset");
            copy_files(&native.join("icons/ios"), &icons)?;
            without_alpha(&icons, Settings::of(project)?.behind_icon())
        }
    }
}

/// Copy what's in the folder `from`, if there is one, into `to`, over what's there.
fn copy_files(from: &Path, to: &Path) -> Result<(), Error> {
    let Ok(entries) = std::fs::read_dir(from) else { return Ok(()) };
    std::fs::create_dir_all(to).map_err(|source| Error::Write { path: to.to_owned(), source })?;
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        let Some(name) = path.file_name() else { continue };
        let copy = to.join(name);
        if path.is_dir() {
            copy_files(&path, &copy)?;
        } else {
            std::fs::copy(&path, &copy).map_err(|source| Error::Write { path: copy, source })?;
        }
    }
    Ok(())
}

/// Write the PNGs in `folder` again with no alpha channel, over `background`. Tauri gives iOS's
/// icons one, with every pixel opaque; App Store Connect refuses a large icon that has one at all.
fn without_alpha(folder: &Path, background: Colour) -> Result<(), Error> {
    let Ok(entries) = std::fs::read_dir(folder) else { return Ok(()) };
    for path in entries.filter_map(Result::ok).map(|entry| entry.path()) {
        if path.extension().is_none_or(|extension| extension != "png") {
            continue;
        }
        let bytes = std::fs::read(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
        let opaque = opaque_png(&bytes, background)
            .map_err(|error| Error::Manifest { path: path.clone(), message: format!("it isn't a PNG: {error}") })?;
        if let Some(opaque) = opaque {
            std::fs::write(&path, opaque).map_err(|source| Error::Write { path, source })?;
        }
    }
    Ok(())
}

/// The RGBA PNG `bytes` as RGB, over `background`; none when it's another kind, as Tauri makes
/// only these.
fn opaque_png(bytes: &[u8], background: Colour) -> Result<Option<Vec<u8>>, png::DecodingError> {
    let mut reader = png::Decoder::new(std::io::Cursor::new(bytes)).read_info()?;
    if reader.output_color_type() != (png::ColorType::Rgba, png::BitDepth::Eight) {
        return Ok(None);
    }
    let mut pixels = vec![0; reader.output_buffer_size().ok_or(png::DecodingError::LimitsExceeded)?];
    let frame = reader.next_frame(&mut pixels)?;
    let over = |colour: u8, behind: u8, alpha: u8| {
        let (colour, behind, alpha) = (u32::from(colour), u32::from(behind), u32::from(alpha));
        u8::try_from((colour * alpha + behind * (255 - alpha) + 127) / 255).unwrap_or(u8::MAX)
    };
    let opaque: Vec<u8> = pixels[..frame.buffer_size()]
        .as_chunks::<4>()
        .0
        .iter()
        .flat_map(|[red, green, blue, alpha]| {
            [over(*red, background.0, *alpha), over(*green, background.1, *alpha), over(*blue, background.2, *alpha)]
        })
        .collect();

    let mut made = Vec::new();
    let mut encoder = png::Encoder::new(&mut made, frame.width, frame.height);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    encoder.set_compression(png::Compression::High);
    let written = encoder.write_header().and_then(|mut writer| {
        writer.write_image_data(&opaque)?;
        writer.finish()
    });
    // Into memory, of the size it said: nothing to go wrong.
    written.map_err(|error| png::DecodingError::IoError(std::io::Error::other(error)))?;
    Ok(Some(made))
}

fn sync_icons(project: &Project, settings: &Settings, reporter: &dyn Reporter) -> Result<(), Error> {
    let Some(source) = icon_source(project) else { return Ok(()) };
    let Some(stamp) = icon_stamp(project, &source, settings) else { return Ok(()) };
    let stamp_path = project.native_dir().join(ICON_STAMP);
    if std::fs::read_to_string(&stamp_path).is_ok_and(|kept| kept == stamp) {
        return Ok(());
    }
    reporter.report(Event::Step { title: "Making the app's icons".to_owned() });
    let name = source.file_name().and_then(|name| name.to_str()).unwrap_or("app-icon.png");
    let background = settings.behind_icon();
    process::run(
        "cargo",
        &["tauri", "icon", name, "--ios-color", &background.hex()],
        &project.native_dir(),
        &[],
        reporter,
    )?;
    for icons in ["gen/apple/Assets.xcassets/AppIcon.appiconset", "icons/ios"] {
        without_alpha(&project.native_dir().join(icons), background)?;
    }
    if let Some(parent) = stamp_path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
    }
    std::fs::write(&stamp_path, stamp).map_err(|source| Error::Write { path: stamp_path, source })
}

/// `text` without the block between `begin` and `end`, and the line each is on.
fn without_block(text: &str, begin: &str, end: &str) -> String {
    let Some(start) = text.find(begin) else { return text.to_owned() };
    let Some(finish) = text[start..].find(end).map(|at| start + at + end.len()) else { return text.to_owned() };
    let line_start = text[..start].rfind('\n').map_or(0, |at| at + 1);
    let line_end = text[finish..].find('\n').map_or(text.len(), |at| finish + at + 1);
    format!("{}{}", &text[..line_start], &text[line_end..])
}

fn write_if_changed(path: &Path, text: &str, change: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    if std::fs::read_to_string(path).is_ok_and(|kept| kept == text) {
        return Ok(());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
    }
    std::fs::write(path, text).map_err(|source| Error::Write { path: path.to_owned(), source })?;
    reporter.report(Event::Updated { path: path.to_owned(), change: change.to_owned() });
    Ok(())
}

fn remove_if_there(path: &Path, change: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    if path.exists() {
        if path.is_dir() { std::fs::remove_dir_all(path) } else { std::fs::remove_file(path) }
            .map_err(|source| Error::Write { path: path.to_owned(), source })?;
        reporter.report(Event::Updated { path: path.to_owned(), change: change.to_owned() });
    }
    Ok(())
}

/// The splash screen on Android: the theme's window background, which Android 11 and earlier show
/// as the app starts, and its splash screen background, which Android 12 and later show with the
/// icon; in colour resources of their own, for light and dark.
fn sync_android_splash(project: &Project, settings: &Settings, reporter: &dyn Reporter) -> Result<(), Error> {
    let res = project.native_dir().join("gen/android/app/src/main/res");
    if !res.is_dir() {
        return Ok(());
    }
    for (folder, colour) in [("values", settings.splash), ("values-night", settings.splash_dark.or(settings.splash))] {
        let colours = res.join(folder).join("laranative_splash.xml");
        let themes = res.join(folder).join("themes.xml");
        match colour {
            Some(colour) => write_if_changed(
                &colours,
                &format!(
                    "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<!-- LaraNative: the splash screen's colour, from {} -->\n<resources>\n    <color name=\"laranative_splash\">{}</color>\n</resources>\n",
                    if folder == "values" { SPLASH } else { SPLASH_DARK },
                    colour.hex()
                ),
                "the splash screen's colour",
                reporter,
            )?,
            None => remove_if_there(&colours, "no splash colour", reporter)?,
        }
        let Ok(text) = std::fs::read_to_string(&themes) else { continue };
        let plain = without_block(&text, BEGIN_SPLASH, END_SPLASH);
        let updated = match colour {
            None => plain,
            Some(_) => {
                // Inside the app's theme, before it closes...
                let Some(at) = plain.find("</style>") else { continue };
                let line_start = plain[..at].rfind('\n').map_or(0, |at| at + 1);
                let block = format!(
                    "        {BEGIN_SPLASH}\n        <item name=\"android:windowBackground\">@color/laranative_splash</item>\n        <item name=\"android:windowSplashScreenBackground\" tools:targetApi=\"31\">@color/laranative_splash</item>\n        {END_SPLASH}\n"
                );
                let mut updated = format!("{}{block}{}", &plain[..line_start], &plain[line_start..]);
                if !updated.contains("xmlns:tools=") {
                    updated = updated.replacen(
                        "<resources>",
                        "<resources xmlns:tools=\"http://schemas.android.com/tools\">",
                        1,
                    );
                }
                updated
            }
        };
        if updated != text {
            write_if_changed(&themes, &updated, "the splash screen", reporter)?;
        }
    }
    Ok(())
}

/// A colour set's entry for `colour`, as Xcode writes it.
fn colour_entry(colour: Colour, dark: bool) -> String {
    let component = |value: u8| format!("0x{value:02X}");
    let appearance = if dark {
        "\n      \"appearances\" : [\n        {\n          \"appearance\" : \"luminosity\",\n          \"value\" : \"dark\"\n        }\n      ],"
    } else {
        ""
    };
    format!(
        "    {{{appearance}\n      \"color\" : {{\n        \"color-space\" : \"srgb\",\n        \"components\" : {{\n          \"alpha\" : \"1.000\",\n          \"blue\" : \"{}\",\n          \"green\" : \"{}\",\n          \"red\" : \"{}\"\n        }}\n      }},\n      \"idiom\" : \"universal\"\n    }}",
        component(colour.2),
        component(colour.1),
        component(colour.0)
    )
}

/// The splash screen on iOS: the launch screen's background, as a colour in the Xcode project's
/// assets, with its dark mode colour.
fn sync_ios_splash(project: &Project, settings: &Settings, reporter: &dyn Reporter) -> Result<(), Error> {
    let apple = project.native_dir().join("gen/apple");
    let storyboard = apple.join("LaunchScreen.storyboard");
    let Ok(text) = std::fs::read_to_string(&storyboard) else { return Ok(()) };
    let colour_set = apple.join(format!("Assets.xcassets/{LAUNCH_COLOUR}.colorset"));
    let system = "<color key=\"backgroundColor\" systemColor=\"systemBackgroundColor\"/>";
    let named = format!("<color key=\"backgroundColor\" name=\"{LAUNCH_COLOUR}\"/>");
    let resource_start = format!("<namedColor name=\"{LAUNCH_COLOUR}\">");

    let updated = match settings.splash {
        Some(light) => {
            let dark = settings.splash_dark.unwrap_or(light);
            write_if_changed(
                &colour_set.join("Contents.json"),
                &format!(
                    "{{\n  \"colors\" : [\n{},\n{}\n  ],\n  \"info\" : {{\n    \"author\" : \"xcode\",\n    \"version\" : 1\n  }}\n}}\n",
                    colour_entry(light, false),
                    colour_entry(dark, true)
                ),
                "the launch screen's colour",
                reporter,
            )?;
            let mut updated = text.replace(system, &named);
            // Storyboards list the named colours they use, with a fallback...
            if !updated.contains(&resource_start)
                && let Some(at) = updated.find("<resources>")
            {
                let fallback = format!(
                    "\n        {resource_start}\n            <color red=\"{:.3}\" green=\"{:.3}\" blue=\"{:.3}\" alpha=\"1\" colorSpace=\"custom\" customColorSpace=\"sRGB\"/>\n        </namedColor>",
                    f32::from(light.0) / 255.0,
                    f32::from(light.1) / 255.0,
                    f32::from(light.2) / 255.0
                );
                updated.insert_str(at + "<resources>".len(), &fallback);
            }
            updated
        }
        None => {
            remove_if_there(&colour_set, "no launch screen colour", reporter)?;
            let mut updated = text.replace(&named, system);
            if let Some(start) = updated.find(&resource_start)
                && let Some(end) = updated[start..].find("</namedColor>").map(|at| start + at + "</namedColor>".len())
            {
                let line_start = updated[..start].rfind('\n').unwrap_or(start);
                updated.replace_range(line_start..end, "");
            }
            updated
        }
    };
    if updated != text {
        write_if_changed(&storyboard, &updated, "the launch screen", reporter)?;
    }
    Ok(())
}

/// Set `key` to `value` in the app's `.env`: in place, where it's set already, or at the end.
///
/// # Errors
///
/// Returns an error when `.env` can't be written.
pub fn set_env(project: &Project, key: &str, value: &str, reporter: &dyn Reporter) -> Result<(), Error> {
    let path = project.dir.join(".env");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let line = format!("{key}={value}");
    let mut found = false;
    let mut lines: Vec<String> = text
        .lines()
        .map(|existing| {
            let bare = existing.trim_start().strip_prefix("export ").unwrap_or(existing.trim_start());
            if !found && bare.split_once('=').is_some_and(|(name, _)| name.trim() == key) {
                found = true;
                line.clone()
            } else {
                existing.to_owned()
            }
        })
        .collect();
    if !found {
        lines.push(line);
    }
    let updated = format!("{}\n", lines.join("\n"));
    if updated != text {
        std::fs::write(&path, updated).map_err(|source| Error::Write { path: path.clone(), source })?;
        reporter.report(Event::Updated { path, change: format!("{key}={value}") });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUIET: fn(Event) = |_| {};

    /// An installed app with Android and Xcode projects as Tauri makes them, and `env` as its `.env`.
    fn app(env: &str) -> (tempfile::TempDir, Project) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::write(
            root.join("Cargo.toml"),
            "[package]\nname = \"demo\"\nversion = \"0.1.0\"\n[lib]\nname = \"app\"\n[dependencies]\nlaravel-rust = \"0.7\"\n",
        )
        .unwrap();
        let native = root.join("native");
        std::fs::create_dir_all(&native).unwrap();
        std::fs::write(native.join("Cargo.toml"), "[package]\nname = \"demo-native\"\n").unwrap();
        std::fs::write(native.join("tauri.conf.json"), r#"{"identifier": "com.example.demo"}"#).unwrap();
        let theme = "<resources xmlns:tools=\"http://schemas.android.com/tools\">\n    <!-- Base application theme. -->\n    <style name=\"Theme.demo_native\" parent=\"Theme.MaterialComponents.DayNight.NoActionBar\">\n        <!-- Customize your theme here. -->\n    </style>\n</resources>\n";
        for folder in ["values", "values-night"] {
            let res = native.join("gen/android/app/src/main/res").join(folder);
            std::fs::create_dir_all(&res).unwrap();
            std::fs::write(res.join("themes.xml"), theme).unwrap();
        }
        let apple = native.join("gen/apple");
        std::fs::create_dir_all(apple.join("Assets.xcassets")).unwrap();
        std::fs::write(apple.join("LaunchScreen.storyboard"), STORYBOARD).unwrap();
        std::fs::write(root.join(".env"), env).unwrap();
        let project = Project::find(root).unwrap();
        (dir, project)
    }

    const STORYBOARD: &str = "<document>\n    <scenes>\n        <view key=\"view\">\n                        <color key=\"backgroundColor\" systemColor=\"systemBackgroundColor\"/>\n        </view>\n    </scenes>\n    <resources>\n        <systemColor name=\"systemBackgroundColor\">\n            <color white=\"1\" alpha=\"1\"/>\n        </systemColor>\n    </resources>\n</document>\n";

    fn read(dir: &tempfile::TempDir, path: &str) -> String {
        std::fs::read_to_string(dir.path().join("native").join(path)).unwrap_or_default()
    }

    #[test]
    fn colours_read_as_css_writes_them() {
        assert_eq!(Colour::parse("#1b1b18"), Ok(Colour(0x1b, 0x1b, 0x18)));
        assert_eq!(Colour::parse("F53"), Ok(Colour(0xff, 0x55, 0x33)));
        assert!(Colour::parse("red").is_err());
        assert!(Colour::parse("#12345").is_err());
        assert_eq!(Colour(0xf5, 0x30, 0x03).hex(), "#f53003");
    }

    #[test]
    fn the_splash_colour_goes_into_both_phones_projects_and_comes_out_again() {
        let (dir, project) =
            app("APP_NAME=Demo\nNATIVE_SPLASH_BACKGROUND=#f53003\nNATIVE_SPLASH_BACKGROUND_DARK=#1b1b18\n");
        sync(&project, &QUIET).unwrap();

        let res = "gen/android/app/src/main/res";
        assert!(
            read(&dir, &format!("{res}/values/laranative_splash.xml"))
                .contains("<color name=\"laranative_splash\">#f53003</color>")
        );
        assert!(read(&dir, &format!("{res}/values-night/laranative_splash.xml")).contains(">#1b1b18<"));
        let theme = read(&dir, &format!("{res}/values/themes.xml"));
        assert!(theme.contains("<item name=\"android:windowSplashScreenBackground\" tools:targetApi=\"31\">@color/laranative_splash</item>"), "{theme}");
        assert!(theme.find(BEGIN_SPLASH) < theme.find("</style>"), "inside the theme: {theme}");

        let storyboard = read(&dir, "gen/apple/LaunchScreen.storyboard");
        assert!(storyboard.contains("<color key=\"backgroundColor\" name=\"LaunchBackground\"/>"), "{storyboard}");
        assert!(storyboard.contains("<namedColor name=\"LaunchBackground\">"), "{storyboard}");
        let colours = read(&dir, "gen/apple/Assets.xcassets/LaunchBackground.colorset/Contents.json");
        let colours: serde_json::Value = serde_json::from_str(&colours).unwrap();
        assert_eq!(colours["colors"][0]["color"]["components"]["red"], "0xF5");
        assert_eq!(colours["colors"][1]["appearances"][0]["value"], "dark");
        assert_eq!(colours["colors"][1]["color"]["components"]["red"], "0x1B");

        // Again, and nothing changes...
        let before = (theme.clone(), storyboard.clone());
        sync(&project, &QUIET).unwrap();
        assert_eq!(
            (read(&dir, &format!("{res}/values/themes.xml")), read(&dir, "gen/apple/LaunchScreen.storyboard")),
            before
        );

        // ...and without it, the projects are as Tauri made them.
        std::fs::write(dir.path().join(".env"), "APP_NAME=Demo\n").unwrap();
        sync(&project, &QUIET).unwrap();
        assert!(!read(&dir, &format!("{res}/values/themes.xml")).contains("LaraNative"));
        assert!(!dir.path().join(format!("native/{res}/values/laranative_splash.xml")).exists());
        assert_eq!(read(&dir, "gen/apple/LaunchScreen.storyboard"), STORYBOARD);
        assert!(!dir.path().join("native/gen/apple/Assets.xcassets/LaunchBackground.colorset").exists());
    }

    #[test]
    fn a_colour_that_isnt_one_says_where() {
        let (_dir, project) = app("NATIVE_SPLASH_BACKGROUND=orangeish\n");
        let error = sync(&project, &QUIET).unwrap_err().to_string();
        assert!(error.contains("NATIVE_SPLASH_BACKGROUND") && error.contains("#1b1b18"), "{error}");
    }

    #[test]
    fn an_icon_is_a_square_png_or_an_svg() {
        let (dir, project) = app("");
        let wide = dir.path().join("wide.png");
        let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        png.extend_from_slice(&200u32.to_be_bytes());
        png.extend_from_slice(&100u32.to_be_bytes());
        std::fs::write(&wide, &png).unwrap();
        let error = set_icon(&project, &wide, None, &QUIET).unwrap_err().to_string();
        assert!(error.contains("200 by 100"), "{error}");
        std::fs::write(dir.path().join("icon.jpg"), b"jpeg").unwrap();
        assert!(set_icon(&project, &dir.path().join("icon.jpg"), None, &QUIET).is_err());
        assert_eq!(png_size(&png), Some((200, 100)));
    }

    #[test]
    fn env_settings_are_set_in_place_or_added() {
        let (dir, project) = app("APP_NAME=Demo\n# NATIVE_ICON_BACKGROUND=#000\nNATIVE_APP_VERSION=1.0.0\n");
        set_env(&project, "NATIVE_APP_VERSION", "1.1.0", &QUIET).unwrap();
        set_env(&project, ICON_BACKGROUND, "#ffffff", &QUIET).unwrap();
        assert_eq!(
            std::fs::read_to_string(dir.path().join(".env")).unwrap(),
            "APP_NAME=Demo\n# NATIVE_ICON_BACKGROUND=#000\nNATIVE_APP_VERSION=1.1.0\nNATIVE_ICON_BACKGROUND=#ffffff\n"
        );
    }

    /// A 2 by 1 PNG: an opaque orange pixel, and one of black that's a fifth there.
    fn see_through() -> Vec<u8> {
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header().unwrap().write_image_data(&[245, 48, 3, 255, 0, 0, 0, 51]).unwrap();
        bytes
    }

    fn pixels(png: &[u8]) -> (png::ColorType, Vec<u8>) {
        let mut reader = png::Decoder::new(std::io::Cursor::new(png)).read_info().unwrap();
        let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
        reader.next_frame(&mut pixels).unwrap();
        (reader.output_color_type().0, pixels)
    }

    #[test]
    fn a_new_project_has_the_apps_own_icons_and_no_alpha_channel_on_ios() {
        let (dir, project) = app("NATIVE_ICON_BACKGROUND=#ffffff\n");
        let native = dir.path().join("native");
        let ios = "gen/apple/Assets.xcassets/AppIcon.appiconset";
        for (path, bytes) in [
            ("icons/ios/AppIcon-512@2x.png", see_through()),
            ("icons/android/mipmap-hdpi/ic_launcher.png", see_through()),
            // What Tauri makes the projects with...
            ("gen/apple/Assets.xcassets/AppIcon.appiconset/AppIcon-512@2x.png", b"Tauri's".to_vec()),
            ("gen/apple/Assets.xcassets/AppIcon.appiconset/Contents.json", b"{}".to_vec()),
            ("gen/android/app/src/main/res/mipmap-hdpi/ic_launcher.png", b"Tauri's".to_vec()),
        ] {
            let path = native.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, bytes).unwrap();
        }

        place_icons(&project, Platform::Ios).unwrap();
        place_icons(&project, Platform::Android).unwrap();

        let icon = std::fs::read(native.join(ios).join("AppIcon-512@2x.png")).unwrap();
        assert_eq!(pixels(&icon), (png::ColorType::Rgb, vec![245, 48, 3, 204, 204, 204]));
        assert_eq!(std::fs::read(native.join(ios).join("Contents.json")).unwrap(), b"{}");
        // Android's can be see-through...
        let android = native.join("gen/android/app/src/main/res/mipmap-hdpi/ic_launcher.png");
        assert_eq!(std::fs::read(android).unwrap(), see_through());
        // ...and an icon with no alpha channel is left as it is.
        assert_eq!(opaque_png(&icon, Colour(0, 0, 0)).unwrap(), None);
    }
}
