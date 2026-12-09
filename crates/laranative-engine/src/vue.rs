//! A new app's frontend in Vue, when it's asked for one (`--vue`): a new app starts on native
//! screens otherwise (`crate::native`). Laravel Rust's and Laravel Go's skeletons come with
//! Inertia and React; for Vue, `laranative new` swaps React out: the entry point, the pages, Vite's
//! plugin, the packages, the type check, the root view, and the guidance for coding agents.

use std::path::Path;

use include_dir::{Dir, include_dir};
use serde_json::Value;

use crate::Error;
use crate::events::{Event, Reporter};
use crate::project::Language;

static VUE: Dir = include_dir!("$CARGO_MANIFEST_DIR/templates/vue");

/// The frontend a new app starts with.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Frontend {
    /// None: native screens, which the phone draws with Jetpack Compose and SwiftUI.
    #[default]
    Native,
    /// Inertia and Vue, in the phone's WebView, beside native screens.
    Vue,
    /// Inertia and React, in the phone's WebView, as Laravel's skeletons come.
    React,
}

/// The packages React needs, and the skeleton's welcome artwork, which goes with React's pages;
/// and Vue's in their place, at the versions it was made with.
const REACT_PACKAGES: [&str; 8] = [
    "@inertiajs/react",
    "@types/react",
    "@types/react-dom",
    "@vitejs/plugin-react",
    "react",
    "react-dom",
    "vgpu",
    "@vgpu/wgsl",
];
const VUE_PACKAGES: [(&str, &str); 3] =
    [("@inertiajs/vue3", "^3.11.0"), ("@vitejs/plugin-vue", "^6.1.1"), ("vue", "^3.5.47")];
// (Vite+ accepts vue-tsc 3.2 and 3.3.)
const VUE_DEV_PACKAGES: [(&str, &str); 1] = [("vue-tsc", "~3.3.0")];

/// Swap the skeleton's React for Vue in the app in `dir`, a Laravel app in `language` as its
/// skeleton made it.
///
/// # Errors
///
/// Returns an error when a file can't be read or written, or the skeleton's frontend isn't the
/// one this knows: its React entry point, page or Vite plugin isn't where it was.
pub fn use_vue(dir: &Path, language: Language, reporter: &dyn Reporter) -> Result<(), Error> {
    reporter.report(Event::Step { title: "Making the frontend Vue".to_owned() });
    let (framework, docs) = match language {
        Language::Rust => ("Laravel Rust", "https://laravel.com/rust/docs"),
        Language::Go => ("Laravel for Go", "https://laravel.com/go/docs"),
    };

    // The pages and entry point, in place of all of React's...
    if !dir.join("resources/js/app.tsx").is_file() {
        return Err(unknown(dir, "resources/js/app.tsx"));
    }
    let js = dir.join("resources/js");
    std::fs::remove_dir_all(&js).map_err(|source| Error::Write { path: js, source })?;
    write_dir(&VUE, dir, &|text| text.replace("LARANATIVE_FRAMEWORK", framework).replace("LARANATIVE_DOCS", docs))?;

    // ...Vite's plugin for Vue...
    edit(dir, "vite.config.ts", &|text| {
        let edited = text
            .replace("import react from '@vitejs/plugin-react';", "import vue from '@vitejs/plugin-vue';")
            .replace("        react(),\n", "        vue(),\n")
            .replace("resources/js/app.tsx", "resources/js/app.ts")
            // (The welcome artwork's shaders, gone with it.)
            .replace("import { wgslVitePlugin } from '@vgpu/wgsl/loader-vite';\n", "")
            .replace("        wgslVitePlugin(),\n", "");
        (edited.contains("plugin-vue") && edited.contains("vue(),")).then_some(edited)
    })?;
    // ...its packages, and its type check...
    edit(dir, "package.json", &|text| vue_packages(text).ok())?;
    edit(dir, "tsconfig.json", &|text| {
        let edited = text
            .replace("\"jsx\": \"react-jsx\"", "\"jsx\": \"preserve\"")
            .replace("\"resources/js/**/*.tsx\"", "\"resources/js/**/*.vue\"")
            .replace(", \"@vgpu/wgsl/wgsl-types\"", "");
        (!edited.contains("react")).then_some(edited)
    })?;
    // ...the root view, which loads the page's component...
    edit(dir, "resources/views/app.html", &|text| {
        let edited: String = text
            .lines()
            .filter(|line| !line.contains("vite_react_refresh") && !line.contains("viteReactRefresh"))
            .map(|line| format!("{line}\n"))
            .collect();
        let edited = edited.replace("resources/js/app.tsx", "resources/js/app.ts").replace("\".tsx\"", "\".vue\"");
        edited.contains(".vue").then_some(edited)
    })?;
    // ...and what coding agents read about it.
    for file in ["AGENTS.md", "CLAUDE.md", ".agents/skills/inertia-frontend/SKILL.md"] {
        if dir.join(file).is_file() {
            edit(dir, file, &|text| Some(vue_guidance(text)))?;
        }
    }
    Ok(())
}

/// `package.json`, with Vue's packages in place of React's, and Vue's type check.
fn vue_packages(text: &str) -> Result<String, serde_json::Error> {
    let mut package: Value = serde_json::from_str(text)?;
    for section in ["dependencies", "devDependencies"] {
        if let Some(packages) = package[section].as_object_mut() {
            for name in REACT_PACKAGES {
                packages.shift_remove(name);
            }
        }
    }
    let add = |package: &mut Value, section: &str, added: &[(&str, &str)]| {
        if let Some(packages) = package[section].as_object_mut() {
            for (name, version) in added {
                packages.insert((*name).to_owned(), Value::from(*version));
            }
            packages.sort_keys();
        }
    };
    add(&mut package, "dependencies", &VUE_PACKAGES);
    add(&mut package, "devDependencies", &VUE_DEV_PACKAGES);
    if let Some(check) = package["scripts"].get_mut("types:check") {
        *check = Value::from("vue-tsc --noEmit");
    }

    // Written as npm writes it: four spaces, and a newline at the end...
    let mut written = Vec::new();
    let formatter = serde_json::ser::PrettyFormatter::with_indent(b"    ");
    let mut serializer = serde_json::Serializer::with_formatter(&mut written, formatter);
    serde::Serialize::serialize(&package, &mut serializer)?;
    Ok(String::from_utf8_lossy(&written).into_owned() + "\n")
}

/// The skeleton's guidance for coding agents, about Vue rather than React.
fn vue_guidance(text: &str) -> String {
    [
        ("Inertia + React + TypeScript", "Inertia + Vue + TypeScript"),
        ("Inertia v3 + React + TypeScript", "Inertia v3 + Vue + TypeScript"),
        ("Inertia v3, React, TypeScript", "Inertia v3, Vue, TypeScript"),
        ("(React + TypeScript + Vite Plus)", "(Vue + TypeScript + Vite Plus)"),
        ("Inertia React page components", "Inertia Vue page components"),
        ("## React, Inertia v3 & Tailwind v4 Conventions", "## Vue, Inertia v3 & Tailwind v4 Conventions"),
        ("@inertiajs/react", "@inertiajs/vue3"),
        ("resources/js/app.tsx", "resources/js/app.ts"),
        ("Index.tsx", "Index.vue"),
        ("Error.tsx", "Error.vue"),
        (
            "Type every page component's props explicitly",
            "Type every page's props explicitly, with `defineProps<{ ... }>()`,",
        ),
        ("inside `useEffect`", "in `onMounted`"),
        ("(tsc --noEmit)", "(vue-tsc --noEmit)"),
    ]
    .iter()
    .fold(text.to_owned(), |text, (react, vue)| text.replace(react, vue))
}

fn unknown(dir: &Path, file: &str) -> Error {
    Error::Manifest {
        path: dir.join(file),
        message: "the skeleton's frontend isn't the one LaraNative knows, so it's left as it came: pass --react, or \
                  nothing for native screens"
            .to_owned(),
    }
}

/// Change `file` in `dir` with `change`, which returns `None` when the file isn't as expected.
fn edit(dir: &Path, file: &str, change: &dyn Fn(&str) -> Option<String>) -> Result<(), Error> {
    let path = dir.join(file);
    let text = std::fs::read_to_string(&path).map_err(|source| Error::Read { path: path.clone(), source })?;
    let changed = change(&text).ok_or_else(|| unknown(dir, file))?;
    std::fs::write(&path, changed).map_err(|source| Error::Write { path, source })
}

/// Write `template`'s files under `dir`, through `fill`.
fn write_dir(template: &Dir, dir: &Path, fill: &dyn Fn(&str) -> String) -> Result<(), Error> {
    for file in template.files() {
        let path = dir.join(file.path());
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| Error::Write { path: parent.to_owned(), source })?;
        }
        let text = fill(file.contents_utf8().unwrap_or_default());
        std::fs::write(&path, text).map_err(|source| Error::Write { path, source })?;
    }
    for sub in template.dirs() {
        write_dir(sub, dir, fill)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A skeleton's frontend, as Laravel Rust's comes.
    fn skeleton(dir: &Path) {
        for (file, text) in [
            ("resources/js/app.tsx", "import { createInertiaApp } from '@inertiajs/react';\n"),
            ("resources/js/pages/Welcome.tsx", "export default function Welcome() {}\n"),
            ("resources/js/welcome/artwork.tsx", "export function Artwork() {}\n"),
            (
                "vite.config.ts",
                "import react from '@vitejs/plugin-react';\n\nplugins: [\n        laravel({ input: 'resources/js/app.tsx' }),\n        react(),\n]\n",
            ),
            (
                "package.json",
                "{\n    \"scripts\": {\n        \"types:check\": \"tsc --noEmit\"\n    },\n    \"dependencies\": {\n        \"@inertiajs/react\": \"^3.8.0\",\n        \"react\": \"^19.3.0\",\n        \"tailwindcss\": \"^4.3.3\"\n    },\n    \"devDependencies\": {\n        \"vite-plus\": \"1.8.0\"\n    }\n}\n",
            ),
            ("tsconfig.json", "{ \"jsx\": \"react-jsx\", \"include\": [\"resources/js/**/*.tsx\"] }\n"),
            (
                "resources/views/app.html",
                "<head>\n        {{ vite_react_refresh() }}\n        {{ vite(\"resources/js/app.tsx\", \"resources/js/pages/\" ~ page.component ~ \".tsx\") }}\n</head>\n",
            ),
            ("AGENTS.md", "An Inertia + React + TypeScript + Tailwind frontend.\n"),
        ] {
            std::fs::create_dir_all(dir.join(file).parent().unwrap()).unwrap();
            std::fs::write(dir.join(file), text).unwrap();
        }
    }

    #[test]
    fn a_skeletons_react_becomes_vue() {
        let dir = tempfile::tempdir().unwrap();
        let dir = dir.path();
        skeleton(dir);

        use_vue(dir, Language::Rust, &crate::events::ignore()).unwrap();

        let read = |file: &str| std::fs::read_to_string(dir.join(file)).unwrap();
        assert!(!dir.join("resources/js/app.tsx").exists() && !dir.join("resources/js/welcome").exists());
        assert!(read("resources/js/app.ts").contains("@inertiajs/vue3"));
        assert!(read("resources/js/pages/Welcome.vue").contains("'Laravel Rust'"));
        assert!(dir.join("resources/js/pages/Error.vue").is_file());
        assert_eq!(
            read("vite.config.ts"),
            "import vue from '@vitejs/plugin-vue';\n\nplugins: [\n        laravel({ input: 'resources/js/app.ts' }),\n        vue(),\n]\n"
        );
        let package: Value = serde_json::from_str(&read("package.json")).unwrap();
        assert_eq!(
            package["dependencies"].as_object().unwrap().keys().collect::<Vec<_>>(),
            ["@inertiajs/vue3", "@vitejs/plugin-vue", "tailwindcss", "vue"]
        );
        assert_eq!(package["devDependencies"]["vue-tsc"], "~3.3.0");
        assert_eq!(package["scripts"]["types:check"], "vue-tsc --noEmit");
        assert!(read("package.json").starts_with("{\n    \"scripts\""));
        assert_eq!(read("tsconfig.json"), "{ \"jsx\": \"preserve\", \"include\": [\"resources/js/**/*.vue\"] }\n");
        assert_eq!(
            read("resources/views/app.html"),
            "<head>\n        {{ vite(\"resources/js/app.ts\", \"resources/js/pages/\" ~ page.component ~ \".vue\") }}\n</head>\n"
        );
        assert_eq!(read("AGENTS.md"), "An Inertia + Vue + TypeScript + Tailwind frontend.\n");
    }

    #[test]
    fn a_frontend_it_doesnt_know_is_left_alone() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(dir.path().join("resources/js")).unwrap();
        std::fs::write(dir.path().join("resources/js/app.ts"), "").unwrap();
        let error = use_vue(dir.path(), Language::Go, &crate::events::ignore()).unwrap_err();
        assert!(error.to_string().contains("--react"), "{error}");
        assert!(dir.path().join("resources/js/app.ts").exists());
    }
}
