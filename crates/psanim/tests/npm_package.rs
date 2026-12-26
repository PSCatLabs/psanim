//! The npm package's manifest (#205): `npm/package.json` is the one place
//! the package name lives, its version is the workspace's (scripts/release.sh
//! moves them together), every file its exports name exists in `npm/` or
//! `web/` (scripts/build_npm.sh stages the two as one flat folder), and the
//! docs' `npm install` and import lines use that name. Packing and using the
//! tarball is `scripts/npm_smoke.mjs`, in CI's `wasm-smoke` job.

use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn package() -> serde_json::Value {
    let text = std::fs::read_to_string(root().join("npm/package.json")).expect("npm/package.json");
    serde_json::from_str(&text).expect("npm/package.json is JSON")
}

#[test]
fn the_package_version_is_the_workspace_version() {
    let pkg = package();
    assert_eq!(
        pkg["version"].as_str(),
        Some(env!("CARGO_PKG_VERSION")),
        "npm/package.json moves with Cargo.toml's version (scripts/release.sh)"
    );
}

#[test]
fn the_package_points_at_this_repository() {
    let pkg = package();
    assert!(!pkg["name"].as_str().unwrap_or("").is_empty());
    // npm provenance refuses a repository that is not the one that built it.
    assert_eq!(
        pkg["repository"]["url"].as_str(),
        Some("git+https://github.com/PSCatLabs/psanim.git")
    );
    // player.js and widget.js register their elements when imported.
    let side_effects = pkg["sideEffects"].to_string();
    assert!(side_effects.contains("player.js") && side_effects.contains("widget.js"));
}

#[test]
fn every_file_the_package_exports_exists() {
    let pkg = package();
    let mut files = Vec::new();
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) => out.push(s.clone()),
            serde_json::Value::Object(m) => m.values().for_each(|v| walk(v, out)),
            _ => {}
        }
    }
    walk(&pkg["exports"], &mut files);
    for key in ["main", "module", "types"] {
        files.push(pkg[key].as_str().expect(key).to_string());
    }
    assert!(files.len() > 8, "{files:?}");
    for f in files {
        let name = f.trim_start_matches("./");
        let found = ["npm", "web"]
            .iter()
            .any(|d| root().join(d).join(name).exists());
        // psanim.wasm is built (scripts/build_wasm.sh), not committed.
        assert!(
            found || name == "psanim.wasm",
            "{f} is in neither npm/ nor web/"
        );
    }
}

/// The text of a file that says how to install the package.
const DOCS: [&str; 5] = [
    "README.md",
    "npm/README.md",
    "docs/wasm.md",
    "docs/RELEASING.md",
    "docs/widgets-guide/web.md",
];

#[test]
fn the_docs_install_and_import_the_package_by_its_name() {
    let pkg = package();
    let name = pkg["name"].as_str().unwrap();
    let mut installs = 0;
    for doc in DOCS {
        let text =
            std::fs::read_to_string(root().join(doc)).unwrap_or_else(|e| panic!("{doc}: {e}"));
        for line in text.lines() {
            // `npm install psanim`, not `npm install ./x.tgz`, a URL or a flag.
            if let Some(rest) = line.trim().strip_prefix("npm install ") {
                let arg = rest.split_whitespace().next().unwrap_or("");
                if arg.starts_with('.')
                    || arg.starts_with("http")
                    || arg.starts_with('-')
                    || arg.contains('<')
                {
                    continue;
                }
                installs += 1;
                assert_eq!(arg, name, "{doc}: `{line}` names another package");
            }
            // An import of the elements: "<name>/widget" or "<name>/player".
            for element in ["/widget\"", "/player\""] {
                if let Some(at) = line.find(element) {
                    let before = &line[..at];
                    let start = before.rfind('"').map_or(0, |q| q + 1);
                    let specifier = &before[start..];
                    if specifier.starts_with('.')
                        || specifier.starts_with('/')
                        || specifier.contains("://")
                    {
                        continue; // a relative path or URL, not a package
                    }
                    assert_eq!(specifier, name, "{doc}: `{line}` imports another package");
                }
            }
        }
    }
    assert!(installs > 0, "no doc says `npm install {name}`");
}

/// The options of `sound` are in the package's types, in both shapes that
/// carry them: `VoiceOptions` and a `Sound`'s `opts` (#830: `Seed` was in
/// neither).
#[test]
fn the_types_have_every_option_of_a_sound() {
    let types = std::fs::read_to_string(root().join("npm/index.d.ts")).unwrap();
    let after = |start: &str, end: &str| {
        let from = types.find(start).unwrap_or_else(|| panic!("no `{start}`"));
        let rest = &types[from..];
        rest[..rest.find(end).unwrap()].to_string()
    };
    for shape in [
        after("export interface VoiceOptions {", "\n}"),
        after("  opts: { Gain?", "};"),
    ] {
        for key in psanim::voice::KEYS {
            assert!(
                shape.contains(&format!("{key}?: number")),
                "npm/index.d.ts lacks {key} in:\n{shape}"
            );
        }
    }
}
