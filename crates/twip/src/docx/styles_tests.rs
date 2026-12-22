//! Styles: reading their flags, and editing the styles table

use crate::docx::definitions::{Definitions, DefinitionsXml};
use crate::docx::definitions::{StyleEditError, TypedDefsXml};
use crate::docx::style_xml::StylesPart;
use crate::format::StyleKind;
use std::path::Path;

use super::*;

/// The definitions of the styles fixture, as read.
fn styles() -> Definitions {
    let (doc, _) = read_editable(&fixture_bytes()).unwrap_or_else(|e| panic!("FX-STYLES: {e}"));
    (**doc.definitions.as_ref().expect("styles")).clone()
}

/// Style `id` of `d`.
fn style(d: &Definitions, id: &str) -> Option<std::rc::Rc<crate::format::Style>> {
    d.cascade().styles.get(id).cloned()
}

/// Style `id` of `d`, as it is written.
fn xml(d: &Definitions, id: &str) -> String {
    d.style_xml(id).unwrap_or_else(|| panic!("no style {id}"))
}

#[test]
fn names_links_flags_and_latent_styles_are_read() {
    let d = styles();
    let memo = style(&d, "MemoBody").expect("Memo Body");
    assert_eq!((memo.name.as_deref(), memo.aliases.iter().map(|a| &**a).collect::<Vec<_>>()), (Some("Memo Body"), vec!["MB"]));
    assert_eq!(style(&d, "Quote").and_then(|q| q.link.clone()).as_deref(), Some("QuoteChar"));
    assert_eq!(style(&d, "QuoteChar").and_then(|q| q.link.clone()).as_deref(), Some("Quote"));
    let draft = style(&d, "Draft").expect("Draft").meta;
    assert_eq!((draft.semi_hidden, draft.unhide_when_used, draft.hidden.unwrap_or(false)), (Some(true), Some(true), false));
    assert_eq!(style(&d, "HiddenNote").expect("Hidden Note").meta.hidden, Some(true));
    assert_eq!(style(&d, "Locked").expect("Locked").meta.locked, Some(true));
    assert_eq!(style(&d, "Callout").expect("Callout").meta.auto_redefine, Some(true));
    let c = d.cascade();
    let latent = c.styles.latent.as_deref().expect("latent styles");
    assert_eq!((latent.exceptions.len(), latent.priority), (7, Some(99)));
    let h2 = latent.exceptions.iter().find(|l| &*l.name == "heading 2").expect("heading 2");
    assert_eq!((h2.priority, h2.semi_hidden, h2.unhide_when_used, h2.quick), (Some(9), Some(true), Some(true), Some(true)));
    assert!(d.typed().styles.root().starts_with("<w:styles") && d.defaults_xml().is_some_and(|x| x.starts_with("<w:docDefaults>")));
    assert!(xml(&d, "Callout").contains("<w:rsid w:val=\"00A1B2C3\"/>"), "the element as written");
}

#[test]
fn a_style_set_from_its_xml_is_read_again_and_reports_its_dependants() {
    let mut d = styles();
    let h1 = xml(&d, "Heading1").replace("<w:sz w:val=\"32\"/>", "<w:sz w:val=\"40\"/>");
    let changed = d.style_edits().set_xml(h1).expect("sets it");
    assert_eq!(changed, ["Heading1", "Heading2", "Heading3"], "it and the styles based on it");
    let c = d.cascade();
    assert_eq!(c.chain_char(Some("Heading2")).size, Some(13.0), "Heading 2 sets its own size");
    assert_eq!(c.chain_char(Some("Heading1")).size, Some(20.0));
    let new = "<w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"Note\"><w:name w:val=\"Note\"/><w:basedOn w:val=\"Callout\"/></w:style>";
    assert_eq!(d.style_edits().set_xml(new.to_string()).expect("adds it"), ["Note"]);
    assert_eq!(style(&d, "Note").map(|n| n.kind), Some(StyleKind::Paragraph));
    assert!(d.cascade().styles.paragraph_order.iter().any(|p| &**p == "Note"));
}

#[test]
fn a_style_edit_that_would_loop_or_is_malformed_is_refused() {
    let mut d = styles();
    let looped = xml(&d, "Heading1").replace("<w:basedOn w:val=\"Normal\"/>", "<w:basedOn w:val=\"Heading3\"/>");
    assert_eq!(d.style_edits().set_xml(looped), Err(StyleEditError::Loop));
    assert_eq!(d.style_edits().set_xml("<w:style/>".into()), Err(StyleEditError::Malformed));
    assert_eq!(d.style_edits().delete("Nope"), Err(StyleEditError::Missing));
}

#[test]
fn deleting_a_style_rebases_its_dependants_and_drops_references_to_it() {
    let mut d = styles();
    let changed = d.style_edits().delete("Heading2").expect("deletes it");
    assert_eq!(changed, ["Heading2", "Heading3"], "it, for its users, and the style based on it");
    assert!(style(&d, "Heading2").is_none());
    let h3 = style(&d, "Heading3").expect("Heading 3");
    assert_eq!(h3.based_on.as_deref(), Some("Heading1"), "based on the deleted style's base");
    let written = xml(&d, "Heading3");
    assert!(written.contains("<w:basedOn w:val=\"Heading1\"/>"), "and written so: {written}");
    d.style_edits().delete("QuoteChar").expect("deletes the linked character style");
    let quote = style(&d, "Quote").expect("Quote");
    assert!(quote.link.is_none() && !xml(&d, "Quote").contains("w:link"), "the link goes with it");
}

fn fixture_bytes() -> Vec<u8> {
    std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/editor/FX-STYLES.docx")).expect("FX-STYLES")
}

fn edit(doc: &mut Document, f: impl FnOnce(&mut crate::docx::definitions::StyleEdits)) {
    let res = doc.definitions.as_mut().expect("a resolver");
    f(&mut std::rc::Rc::make_mut(res).style_edits());
}

fn styles_part(bytes: &[u8]) -> String {
    use std::io::Read;
    let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut s = String::new();
    zip.by_name("word/styles.xml").expect("a styles part").read_to_string(&mut s).expect("text");
    s
}

#[test]
fn saving_with_no_style_edits_keeps_the_package() {
    let bytes = fixture_bytes();
    let (doc, docx) = read_editable(&bytes).expect("reads");
    assert_eq!(write::save(&doc, &docx).expect("saves"), bytes);
}

#[test]
fn a_changed_added_and_deleted_style_are_written_and_the_rest_kept() {
    let bytes = fixture_bytes();
    let before = styles_part(&bytes);
    let (mut doc, docx) = read_editable(&bytes).expect("reads");
    edit(&mut doc, |s| {
        let callout = s.typed().style_xml("Callout").expect("Callout").replace("<w:sz w:val=\"24\"/>", "<w:sz w:val=\"28\"/>");
        s.set_xml(callout).expect("changes Callout");
        s.set_xml("<w:style w:type=\"character\" w:customStyle=\"1\" w:styleId=\"Code\"><w:name w:val=\"Code\"/></w:style>".into())
            .expect("adds Code");
        s.delete("Draft").expect("deletes Draft");
    });
    let after = styles_part(&write::save(&doc, &docx).expect("saves"));
    assert!(after.contains("<w:sz w:val=\"28\"/>") && after.contains("<w:rsid w:val=\"00A1B2C3\"/>"), "Callout changed, its other children kept");
    assert!(after.contains("w:styleId=\"Code\"") && !after.contains("w:styleId=\"Draft\""));
    let kept = |xml: &str| xml[xml.find("w:styleId=\"Quote\"").expect("Quote")..].split("</w:style>").next().map(str::to_string);
    assert_eq!(kept(&after), kept(&before), "an untouched style is byte for byte the same");
    let (again, _) = read_editable(&write::save(&doc, &docx).expect("saves")).expect("reads again");
    let c = again.definitions.as_ref().expect("styles").cascade();
    assert_eq!(c.chain_char(Some("Callout")).size, Some(14.0));
    assert!(c.styles.get("Code").is_some() && c.styles.get("Draft").is_none());
}
