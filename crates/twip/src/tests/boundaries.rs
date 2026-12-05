//! Subsystem layering: docx → font → layout → editing →
//! {render, pdf} → host. A source scan, because the rules are about which modules name which.

use std::fs;
use std::path::{Path, PathBuf};

fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else { return };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            sources(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Every `crate::<module>...` path named in the files under `src/<module>` (comments included: a doc link is a
/// dependency too), as `(file, path)`.
fn crate_paths(module: &str) -> Vec<(String, String)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root.join(module), &mut files);
    let mut out = Vec::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_default();
        // A module's tests may compose layers (open a document to export it); only its code is layered.
        let text = text.split("#[cfg(test)]").next().unwrap_or_default();
        for (i, _) in text.match_indices("crate::") {
            // A string literal naming a path (an import test's list) isn't a dependency.
            if text[..i].ends_with('"') {
                continue;
            }
            let file = f.strip_prefix(&root).unwrap_or(&f).display().to_string();
            let mut paths = Vec::new();
            named(&text[i + 7..], "", &mut paths);
            out.extend(paths.into_iter().map(|p| (file.clone(), p)));
        }
    }
    out
}

/// The paths the path at the start of `s` names under `prefix`: itself, or each path of its group (`a::{b as c,
/// d::{self, e}}`), aliases dropped.
fn named(s: &str, prefix: &str, out: &mut Vec<String>) {
    let s = s.trim_start();
    let n = s.find(|c: char| !(c.is_alphanumeric() || c == '_' || c == ':')).unwrap_or(s.len());
    let path = format!("{prefix}{}", &s[..n]);
    let Some(group) = s[n..].trim_start().strip_prefix('{').filter(|_| path.is_empty() || path.ends_with("::")) else {
        if n > 0 {
            out.push(path.strip_suffix("::self").unwrap_or(&path).to_string());
        }
        return;
    };
    let (mut depth, mut start) = (0, 0);
    for (i, c) in group.char_indices() {
        match c {
            '{' => depth += 1,
            '}' if depth > 0 => depth -= 1,
            '}' | ',' if depth == 0 => {
                named(&group[start..i], &path, out);
                if c == '}' {
                    return;
                }
                start = i + 1;
            }
            _ => {}
        }
    }
}

#[test]
fn a_grouped_import_names_each_of_its_paths() {
    let mut paths = Vec::new();
    named("{docx::{binding as binder, self}, layout::Page,};", "", &mut paths);
    assert_eq!(paths, ["docx::binding", "docx", "layout::Page"]);
    let mut spaced = Vec::new();
    named("{docx:: {binding}, layout:: { Page, self }};", "", &mut spaced);
    assert_eq!(spaced, ["docx::binding", "layout::Page", "layout"]);
    let mut grouped = Vec::new();
    named("{docx::{binding as binder}};", "", &mut grouped);
    let v = forbidden_of(grouped.into_iter().map(|p| ("format/x.rs".to_string(), p)), &["docx::binding"], &[]);
    assert_eq!(v, ["format/x.rs: crate::docx::binding"]);
}

fn violations(module: &str, forbidden: &[&str], allowed: &[&str]) -> Vec<String> {
    forbidden_of(crate_paths(module), forbidden, allowed)
}

/// Those of `paths` (as `(file, path)`) under a `forbidden` module and none `allowed`.
fn forbidden_of(paths: impl IntoIterator<Item = (String, String)>, forbidden: &[&str], allowed: &[&str]) -> Vec<String> {
    paths
        .into_iter()
        .filter(|(_, p)| forbidden.iter().any(|f| p == f || p.starts_with(&format!("{f}::"))))
        .filter(|(_, p)| !allowed.iter().any(|a| p == a || p.starts_with(&format!("{a}::"))))
        .map(|(f, p)| format!("{f}: crate::{p}"))
        .collect()
}

#[test]
fn editing_stays_below_rendering_and_host() {
    let v = violations("editing", &["render", "pdf", "host", "editor", "legacy"], &[]);
    assert!(v.is_empty(), "editing imports a higher or legacy layer:\n{}", v.join("\n"));
}

#[test]
fn the_document_reader_and_writer_know_neither_layout_nor_the_api() {
    let v = violations("docx", &["layout", "api"], &[]);
    assert!(v.is_empty(), "docx imports layout or the API:\n{}", v.join("\n"));
}

#[test]
fn layout_doesnt_know_the_editor() {
    let v = violations("layout", &["editing", "editor", "legacy", "render", "pdf", "host"], &[]);
    assert!(v.is_empty(), "layout imports a consumer:\n{}", v.join("\n"));
}

#[test]
fn renderers_read_only_the_view() {
    for m in ["render", "pdf"] {
        // The view, and a read document opened as an editor opens it (its imported HTML brought in)
        let v = violations(m, &["editing", "editor", "legacy", "host"], &["editing::view", "editing::opened"]);
        assert!(v.is_empty(), "{m} reads editing internals:\n{}", v.join("\n"));
    }
}

#[test]
fn the_only_bundled_fonts_are_the_symbol_fallback_and_the_interface_font() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let allowed = ["symbol-fallback.ttf", "east-asian-punctuation.otf", "chrome_fonts/jetbrains-mono-500.ttf", "chrome_fonts/jetbrains-mono-600.ttf"];
    let mut bundled = Vec::new();
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_default();
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        for (i, _) in code.match_indices("include_bytes!(\"") {
            let path: String = code[i + 16..].chars().take_while(|c| *c != '"').collect();
            if [".ttf", ".otf", ".ttc", ".woff", ".woff2"].iter().any(|x| path.ends_with(x)) {
                bundled.push(path);
            }
        }
    }
    bundled.sort();
    let mut want: Vec<String> = allowed.iter().map(|s| s.to_string()).collect();
    want.sort();
    assert_eq!(bundled, want, "fonts the engine bundles");
}

#[test]
fn authored_formatting_names_no_xml() {
    let forbidden = ["layout", "api", "docx::xml", "docx::reader", "docx::write", "docx::binding"];
    let v = violations("format", &forbidden, &[]);
    assert!(v.is_empty(), "format imports XML, layout or the API:\n{}", v.join("\n"));
    let mut files = Vec::new();
    sources(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src/format"), &mut files);
    for f in files {
        let text = fs::read_to_string(&f).unwrap_or_default();
        for word in ["roxmltree", "Node", "<w:", "RunProps", "props::ParaProps", "docx::xml", "docx::reader", "docx::write", "layout::", "api::"] {
            assert!(!text.contains(word), "{} names {word}", f.display());
        }
    }
}

/// The keys of every dependency table in twip's manifest (`[dependencies]`, `[dev-dependencies]` and each target's),
/// as code names them.
fn dependency_names() -> Vec<String> {
    let manifest = fs::read_to_string(Path::new(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap_or_default();
    let mut names = Vec::new();
    let mut in_table = false;
    for line in manifest.lines().map(str::trim) {
        if line.starts_with('[') {
            in_table = line.trim_end_matches(']').ends_with("dependencies");
        } else if in_table && let Some((key, _)) = line.split_once('=') {
            let key = key.trim();
            if !key.is_empty() && !key.starts_with('#') {
                names.push(key.replace('-', "_"));
            }
        }
    }
    names.sort();
    names.dedup();
    names
}

/// Whether `text` names the path `name::` at a path's start (not as the tail of another path).
fn names_path(text: &str, name: &str) -> bool {
    let pat = format!("{name}::");
    text.match_indices(&pat).any(|(i, _)| !text[..i].ends_with(|c: char| c.is_alphanumeric() || c == '_' || c == ':'))
}

#[test]
fn the_document_model_names_no_other_module_and_no_dependency_but_serde() {
    let v: Vec<_> = crate_paths("document")
        .into_iter()
        .filter(|(_, p)| p != "document" && !p.starts_with("document::"))
        .map(|(f, p)| format!("{f}: crate::{p}"))
        .collect();
    assert!(v.is_empty(), "the document model names another engine module:\n{}", v.join("\n"));

    let deps = dependency_names();
    assert!(deps.iter().any(|d| d == "roxmltree"), "the manifest's dependencies: {deps:?}");
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/document");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut found = Vec::new();
    for f in files {
        let rel = f.strip_prefix(&root).unwrap_or(&f);
        if rel.file_name().is_some_and(|n| n == "tests.rs") {
            continue;
        }
        let text = fs::read_to_string(&f).unwrap_or_default();
        let code = text.split("#[cfg(test)]").next().unwrap_or_default();
        for d in deps.iter().filter(|d| *d != "serde") {
            if names_path(code, d) {
                found.push(format!("{}: {d}", rel.display()));
            }
        }
        for word in ["#[path", "extern crate"] {
            if code.contains(word) {
                found.push(format!("{}: {word}", rel.display()));
            }
        }
        // Module depth below `document`: `super` that many times is `document` itself
        let depth = rel.components().count() - usize::from(rel.file_name().is_some_and(|n| n == "mod.rs"));
        for (i, _) in code.match_indices("super::").filter(|(i, _)| !code[..*i].ends_with("super::")) {
            let up = (code.len() - i - code[i..].trim_start_matches("super::").len()) / "super::".len();
            if up > depth {
                found.push(format!("{}: {}", rel.display(), "super::".repeat(up)));
            }
        }
    }
    assert!(found.is_empty(), "the document model reaches outside itself:\n{}", found.join("\n"));
}
