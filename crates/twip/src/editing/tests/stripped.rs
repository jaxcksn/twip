//! Generated export: each fixture read, its source anchors dropped so every paragraph, table, row and section, and
//! every style, document default, latent style, list definition, list and picture bullet is written from the model,
//! saved, read back and compared with the original (`TWIP_STRIPPED_OUT=file` writes the report); and each fixture
//! generated with no source package at all, read back and compared (`TWIP_GENERATED_OUT=file`)

use crate::docx::definitions::DefinitionsXml;
use crate::docx::list_xml::NumberingXml;
use crate::docx::style_xml::StylesPart;
use std::fmt::Write;

use super::super::Editor;
use super::super::inspect::inspect;
use super::fonts;

/// The document with no source anchors: blocks as a paste writes them, sections without their as-read page,
/// definitions with nothing as read.
fn stripped(d: &crate::docx::Document) -> crate::docx::Document {
    let mut d = d.clone();
    d.definitions = d.definitions.map(|r| {
        let t = r.typed();
        std::rc::Rc::new(r.unanchored(t.styles.root().into(), t.numbering.root().to_string()))
    });
    for s in &mut d.sections {
        s.blocks = s.blocks.iter().map(crate::docx::Block::fresh_identity).collect();
        s.origin = crate::docx::Origin::NONE;
    }
    d
}

/// The editor's document dump, then every laid-out page.
fn dump(e: &mut Editor) -> String {
    let v = inspect(e, "dump", true);
    let pages = crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts()), e.document());
    format!("{}\n{pages}", serde_json::to_string_pretty(&v["dump"]).expect("a dump"))
}

#[test]
fn documents_written_from_the_model_alone_read_back_as_they_were() {
    let mut paths = Vec::new();
    crate::layout::tests::output::fixtures(&crate::layout::tests::output::root().join("fixtures"), &mut paths);
    let (mut same, mut report) = (0, String::new());
    for path in &paths {
        let name = fixture_name(path);
        let Ok(mut e) = Editor::open(&std::fs::read(path).expect("reads"), fonts()) else { continue };
        let before = dump(&mut e);
        let bytes = match crate::docx::write::save(&stripped(e.document()), e.docx()) {
            Ok(b) => b,
            Err(err) => {
                writeln!(report, "{name}: not saved: {err}").unwrap();
                continue;
            }
        };
        let mut back = match Editor::open(&bytes, fonts()) {
            Ok(b) => b,
            Err(err) => {
                writeln!(report, "{name}: does not read back: {err}").unwrap();
                continue;
            }
        };
        let after = dump(&mut back);
        match before.lines().zip(after.lines()).position(|(a, b)| a != b) {
            None if before.lines().count() == after.lines().count() => same += 1,
            at => {
                let at = at.unwrap_or(before.lines().count().min(after.lines().count()));
                let line = |s: &str| s.lines().nth(at).unwrap_or("(end)").trim().chars().take(160).collect::<String>();
                writeln!(report, "{name}: differs at line {at}: {} -> {}", line(&before), line(&after)).unwrap();
            }
        }
    }
    writeln!(report, "{same} of {} fixtures read back as they were", paths.len()).unwrap();
    if let Some(out) = std::env::var_os("TWIP_STRIPPED_OUT") {
        std::fs::write(out, &report).expect("writes the report");
    }
    assert!(same > 0, "{report}");
}

/// Whether two dumps are equal, else the first line that differs, as `before -> after`.
fn first_difference(before: &str, after: &str) -> Option<String> {
    match before.lines().zip(after.lines()).position(|(a, b)| a != b) {
        None if before.lines().count() == after.lines().count() => None,
        at => {
            let at = at.unwrap_or(before.lines().count().min(after.lines().count()));
            let line = |s: &str| s.lines().nth(at).unwrap_or("(end)").trim().chars().take(160).collect::<String>();
            Some(format!("differs at line {at}: {} -> {}", line(before), line(after)))
        }
    }
}

/// `path`'s name from the fixtures' root, by `/` on every platform, as [`DROPPED`] names it.
fn fixture_name(path: &std::path::Path) -> String {
    let relative = path.strip_prefix(crate::layout::tests::output::root()).unwrap_or(path);
    relative.components().map(|c| c.as_os_str().to_string_lossy()).collect::<Vec<_>>().join("/")
}

/// The fixtures generating leaves something out of, with what it reports: content naming the package it was read
/// from, which the owner decided is dropped with a warning (a chart's data names its chart part and that part's own
/// relationships, which the model doesn't hold). Everything else in them must read back as it was.
const DROPPED: &[(&str, &str)] = &[
    ("fixtures/docx-feature-showcase.docx", CHART),
    ("fixtures/layout/float-sources-c12.docx", CHART),
    ("fixtures/layout/float-sources-c15.docx", CHART),
];

const CHART: &str = "c:chart in a drawing refers to the package it was read from: left out";

/// Oracle 6, a gate: every fixture generated with no source reads back as it was, laid out alike, but for what
/// [`DROPPED`] names.
#[test]
fn documents_generated_with_no_source_read_back_as_they_were() {
    let mut paths = Vec::new();
    crate::layout::tests::output::fixtures(&crate::layout::tests::output::root().join("fixtures"), &mut paths);
    let (mut same, mut with_dropped, mut report) = (0, 0, String::new());
    let mut refused: std::collections::BTreeMap<String, usize> = Default::default();
    for path in &paths {
        let name = fixture_name(path);
        let mut e = match Editor::open(&std::fs::read(path).expect("reads"), fonts()) {
            Ok(e) => e,
            Err(err) => {
                writeln!(report, "{name}: not opened: {err}").unwrap();
                continue;
            }
        };
        let before = dump(&mut e);
        let (bytes, dropped) = match crate::docx::write::generate_reporting(e.document()) {
            Ok((b, dropped)) => (b, dropped),
            Err(err) => {
                *refused.entry(err.to_string()).or_default() += 1;
                writeln!(report, "{name}: not generated: {err}").unwrap();
                continue;
            }
        };
        let mut back = match Editor::open(&bytes, fonts()) {
            Ok(b) => b,
            Err(err) => {
                writeln!(report, "{name}: does not read back: {err}").unwrap();
                continue;
            }
        };
        let difference = first_difference(&before, &dump(&mut back));
        if !dropped.is_empty() {
            // What generating leaves out, reported; the rest laid out alike or not
            let what: Vec<&str> = dropped.iter().map(|(_, m)| m.as_str()).collect();
            let alike = difference.as_deref().map_or_else(|| "the rest alike".to_string(), |d| format!("the rest {d}"));
            writeln!(report, "{name}: generated with {} dropped ({}): {alike}", dropped.len(), what.join("; ")).unwrap();
            let approved = what.iter().all(|m| DROPPED.contains(&(name.as_str(), *m)));
            if approved && difference.is_none() {
                with_dropped += 1;
            }
            continue;
        }
        match difference {
            None => same += 1,
            Some(d) => writeln!(report, "{name}: {d}").unwrap(),
        }
    }
    for (why, n) in &refused {
        writeln!(report, "{n} not generated: {why}").unwrap();
    }
    writeln!(report, "{with_dropped} generated with only what DROPPED names left out, the rest alike").unwrap();
    writeln!(report, "{same} of {} fixtures generated read back as they were", paths.len()).unwrap();
    if let Some(out) = std::env::var_os("TWIP_GENERATED_OUT") {
        std::fs::write(out, &report).expect("writes the report");
    }
    assert_eq!(same + with_dropped, paths.len(), "every fixture generated reads back as it was, but what DROPPED names:\n{report}");
    assert_eq!(with_dropped, DROPPED.len(), "each fixture DROPPED names leaves that out:\n{report}");
}
