//! What the web dev server (`cargo xtask dev --web`, `trunk serve`) needs before it starts.
//!
//! - The two Trunk configurations say the same thing. `apps/strix-web/Trunk.toml` is the real
//!   one; the root `Trunk.toml` repeats it with the paths written from the workspace root, so
//!   that Trunk started there (`trunk serve apps/strix-web/index.html`) finds the crate, the port
//!   and the watch list instead of stopping with "could not find the root package of the target
//!   crate". [`check_trunk_configs`] compares them; a test runs it on the repository's files, so
//!   `cargo xtask ci` fails when one changes without the other.
//! - The `wasm32-unknown-unknown` target is installed ([`check_wasm_target`]): without it the
//!   build fails late, with a compiler error about a missing `core`.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::Command;

/// The app's own Trunk configuration, relative to the workspace root.
const APP_CONFIG: &str = "apps/strix-web/Trunk.toml";
/// Its copy for Trunk started from the workspace root.
const ROOT_CONFIG: &str = "Trunk.toml";
/// The keys whose values are paths relative to the configuration file.
const PATH_KEYS: [&str; 4] = ["build.target", "build.dist", "watch.watch", "watch.ignore"];

const WASM_TARGET: &str = "wasm32-unknown-unknown";

/// `line` without its `#` comment (a `#` inside a quoted string stays).
fn strip_comment(line: &str) -> &str {
    let mut quoted = false;
    for (i, c) in line.char_indices() {
        match c {
            '"' => quoted = !quoted,
            '#' if !quoted => return line.get(..i).unwrap_or(line),
            _ => {}
        }
    }
    line
}

/// The `section.key` → value pairs of a Trunk.toml, values as written. Only what these files use:
/// `[section]` headers and one-line `key = value` pairs.
fn parse(text: &str, name: &str) -> Result<BTreeMap<String, String>, String> {
    let mut out = BTreeMap::new();
    let mut section = String::new();
    for (i, line) in text.lines().enumerate() {
        let line = strip_comment(line).trim();
        if line.is_empty() {
            continue;
        }
        if let Some(s) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            section = s.trim().to_string();
            continue;
        }
        let Some((key, value)) = line.split_once('=') else {
            return Err(format!("{name}:{}: expected `key = value` on one line, found `{line}`", i + 1));
        };
        let value = value.trim();
        if value.starts_with('[') && !value.ends_with(']') {
            return Err(format!("{name}:{}: write the list on one line (the check reads line by line)", i + 1));
        }
        out.insert(format!("{section}.{}", key.trim()), value.to_string());
    }
    Ok(out)
}

/// `path`, written relative to `dir` (itself relative to the workspace root), as a path from the
/// workspace root: `apps/strix-web` + `../../dist/web` is `dist/web`, the root itself is `.`.
fn from_root(dir: &str, path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in dir.split('/').chain(path.split('/')) {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|p| *p != "..") => {
                parts.pop();
            }
            other => parts.push(other),
        }
    }
    if parts.is_empty() { ".".into() } else { parts.join("/") }
}

/// A value with every quoted path in it rewritten from the workspace root.
fn paths_from_root(dir: &str, value: &str) -> String {
    let paths: Vec<String> = value.split('"').skip(1).step_by(2).map(|p| from_root(dir, p)).collect();
    paths.join(", ")
}

/// The settings of the configuration in `dir`, comparable with those of one in another directory.
fn settings(text: &str, dir: &str, name: &str) -> Result<BTreeMap<String, String>, String> {
    let mut map = parse(text, name)?;
    for (key, value) in &mut map {
        if PATH_KEYS.contains(&key.as_str()) {
            *value = paths_from_root(dir, value);
        }
    }
    Ok(map)
}

/// Compares the text of the two configurations: every key in both, with the same value once the
/// paths are written from the workspace root.
fn compare(app: &str, root: &str) -> Result<(), String> {
    let app = settings(app, "apps/strix-web", APP_CONFIG)?;
    let root = settings(root, "", ROOT_CONFIG)?;
    let mut problems = Vec::new();
    for (key, value) in &app {
        match root.get(key) {
            Some(other) if other == value => {}
            Some(other) => problems.push(format!("`{key}` is {value} in {APP_CONFIG} but {other} in {ROOT_CONFIG}")),
            None => problems.push(format!("`{key}` is in {APP_CONFIG} but not in {ROOT_CONFIG}")),
        }
    }
    for key in root.keys().filter(|k| !app.contains_key(*k)) {
        problems.push(format!("`{key}` is in {ROOT_CONFIG} but not in {APP_CONFIG}"));
    }
    if problems.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "the two Trunk configurations differ (paths compared from the workspace root):\n  {}\nchange both files together",
            problems.join("\n  ")
        ))
    }
}

/// Fails when `apps/strix-web/Trunk.toml` and the root `Trunk.toml` no longer say the same thing.
pub fn check_trunk_configs(root: &Path) -> Result<(), String> {
    let read = |name: &str| std::fs::read_to_string(root.join(name)).map_err(|e| format!("{name}: {e}"));
    compare(&read(APP_CONFIG)?, &read(ROOT_CONFIG)?)
}

/// The message for a toolchain whose library directory for the wasm target is `libdir` (`None`:
/// rustc doesn't know the target, or couldn't be asked), or `Ok` when the target is installed.
fn wasm_target_status(libdir: Option<&Path>) -> Result<(), String> {
    if libdir.is_some_and(Path::is_dir) {
        return Ok(());
    }
    Err(format!(
        "dev: the Rust target `{WASM_TARGET}` is not installed, so the web build can't compile: add it with `rustup target add {WASM_TARGET}`"
    ))
}

/// Fails, saying how to install it, when the toolchain used in `root` has no
/// `wasm32-unknown-unknown` target (rustc prints where its libraries would be either way).
pub fn check_wasm_target(root: &Path) -> Result<(), String> {
    let out = Command::new("rustc").args(["--print", "target-libdir", "--target", WASM_TARGET]).current_dir(root).output();
    let libdir = out.ok().filter(|o| o.status.success()).map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());
    wasm_target_status(libdir.as_deref().map(Path::new))
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "[build]\ntarget = \"index.html\"\ndist = \"../../dist/web\"\nfilehash = true\n\n[serve]\nport = 8771\n\n[watch]\nwatch = [\"../..\"] # all\nignore = [\"../../target\", \"../../dist\"]\n";
    const ROOT: &str = "# copy\n[build]\ntarget = \"apps/strix-web/index.html\"\ndist = \"dist/web\"\nfilehash = true\n[serve]\nport = 8771\n[watch]\nwatch = [\".\"]\nignore = [\"target\", \"dist\"]\n";

    #[test]
    fn the_repository_configs_agree() {
        check_trunk_configs(&crate::root()).unwrap();
    }

    #[test]
    fn the_repository_configs_keep_the_served_address_and_the_ignored_outputs() {
        let text = std::fs::read_to_string(crate::root().join(ROOT_CONFIG)).unwrap();
        let s = settings(&text, "", ROOT_CONFIG).unwrap();
        assert_eq!(s["serve.port"], "8771");
        assert_eq!(s["serve.addresses"], "[\"127.0.0.1\"]");
        assert_eq!(s["build.dist"], "dist/web");
        assert_eq!(s["build.target"], "apps/strix-web/index.html");
        assert_eq!(s["watch.watch"], ".");
        for dir in ["target", "dist"] {
            assert!(s["watch.ignore"].split(", ").any(|p| p == dir), "{dir} must stay ignored");
        }
    }

    #[test]
    fn same_settings_from_two_directories_agree() {
        compare(APP, ROOT).unwrap();
    }

    #[test]
    fn a_changed_missing_or_extra_value_is_reported() {
        let e = compare(APP, &ROOT.replace("8771", "8080")).unwrap_err();
        assert!(e.contains("`serve.port` is 8771") && e.contains("8080"), "{e}");
        let e = compare(APP, &ROOT.replace("\"target\", ", "")).unwrap_err();
        assert!(e.contains("`watch.ignore`"), "{e}");
        let e = compare(APP, &ROOT.replace("filehash = true\n", "")).unwrap_err();
        assert!(e.contains("`build.filehash` is in apps/strix-web/Trunk.toml but not in Trunk.toml"), "{e}");
        let e = compare(APP, &format!("{ROOT}open = true\n")).unwrap_err();
        assert!(e.contains("`watch.open` is in Trunk.toml but not in"), "{e}");
    }

    #[test]
    fn what_the_check_cannot_read_is_an_error_not_a_pass() {
        assert!(compare(APP, &ROOT.replace("ignore = [\"target\", \"dist\"]", "ignore = [\n\"target\"]")).is_err());
        assert!(compare(APP, &format!("{ROOT}nonsense\n")).is_err());
    }

    #[test]
    fn paths_are_rewritten_from_the_root() {
        assert_eq!(from_root("apps/strix-web", "../../dist/web"), "dist/web");
        assert_eq!(from_root("apps/strix-web", "../.."), ".");
        assert_eq!(from_root("apps/strix-web", "index.html"), "apps/strix-web/index.html");
        assert_eq!(from_root("", "./dist/"), "dist");
        assert_eq!(from_root("", "../x"), "../x");
        assert_eq!(strip_comment("a = \"b#c\" # d"), "a = \"b#c\" ");
    }

    #[test]
    fn a_missing_wasm_target_says_how_to_add_it() {
        let e = wasm_target_status(None).unwrap_err();
        assert!(e.contains("rustup target add wasm32-unknown-unknown"), "{e}");
        assert!(wasm_target_status(Some(Path::new("/nonexistent/wasm32/lib"))).is_err());
        wasm_target_status(Some(&crate::root())).unwrap();
    }

    #[test]
    fn this_toolchain_answers_the_wasm_target_question() {
        // Installed or not depends on the machine; the check must only never fail to decide.
        if let Err(e) = check_wasm_target(&crate::root()) {
            assert!(e.contains("rustup target add"), "{e}");
        }
    }
}
