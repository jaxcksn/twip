//! The styles table edited in place against the same styles read again

use std::rc::Rc;

use super::super::Editor;
use super::super::commands::Command;
use super::fonts;
use crate::docx::definitions::{Definitions, DefinitionsXml};
use crate::docx::origin::ParagraphOrigin;
use crate::docx::style_xml::{StyleXml, StylesPart};
use crate::docx::{Block, Inline};

const W: &str = "http://schemas.openxmlformats.org/wordprocessingml/2006/main";

/// The blank package with `styles_inner` for its styles part's content and `body` for its body.
pub fn pkg(styles_inner: &str, body: &str) -> Vec<u8> {
    let doc = format!(
        r#"<w:document xmlns:w="{W}"><w:body>{body}<w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/></w:sectPr></w:body></w:document>"#
    );
    let styles = format!(r#"<w:styles xmlns:w="{W}">{styles_inner}</w:styles>"#);
    let parts = vec![("word/document.xml".to_string(), doc.into_bytes()), ("word/styles.xml".to_string(), styles.into_bytes())];
    crate::docx::write::repackage(&crate::docx::blank::blank_docx(), &parts, zip::CompressionMethod::Deflated).expect("repackages")
}

pub fn open_pkg(bytes: &[u8]) -> Editor {
    let mut e = Editor::open(bytes, fonts()).expect("opens");
    e.complete(fonts());
    e
}

pub fn reopened(e: &Editor) -> Editor {
    open_pkg(&crate::docx::write::save(e.document(), e.docx()).expect("saves"))
}

fn first_para(e: &Editor) -> &crate::docx::Paragraph {
    e.document().sections[0].blocks.iter().find_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).expect("a paragraph")
}

/// `e`'s definitions.
fn defs(e: &Editor) -> Rc<Definitions> {
    e.document().definitions.clone().expect("styles")
}

/// Style `id` of `e`, as its definitions hold it.
fn style(e: &Editor, id: &str) -> Option<Rc<crate::format::Style>> {
    defs(e).cascade().styles.get(id).cloned()
}

/// Style `id` of `e`, as its definitions write it.
fn xml_of(e: &Editor, id: &str) -> String {
    defs(e).style_xml(id).unwrap_or_else(|| panic!("no style {id}"))
}

/// The name of style `id` of `e`.
fn name(e: &Editor, id: &str) -> Option<String> {
    style(e, id).and_then(|s| s.name.as_deref().map(str::to_string))
}

/// The definitions of a document whose styles part holds `inner`.
fn definitions(inner: &str) -> Definitions {
    (*defs(&open_pkg(&pkg(inner, "<w:p/>")))).clone()
}

/// What style `id` of `d` holds and cascades to.
fn held(d: &Definitions, id: &str) -> String {
    let c = d.cascade();
    let e = &c.styles.styles[id];
    let chain: Vec<&str> = c.chain(Some(id)).iter().map(|s| &*s.style.id).collect();
    format!("{:?} {} {} {chain:?} {:?}", e.style, e.frozen, e.word_run_defaults, c.table_region(Some(id), &[]))
}

#[test]
fn an_empty_paragraph_default_survives_setting_the_character_defaults() {
    let st = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>"#;
    let mut e = open_pkg(&pkg(st, "<w:p><w:r><w:t>x</w:t></w:r></w:p>"));
    let ppr = format!("{:?}", defs(&e).cascade().doc_para());
    let d = crate::api::command::DocumentDefaults { size: Some(crate::api::value::Points(14.0)), ..Default::default() };
    e.execute(Command::SetDocumentDefaults(d), fonts());
    let again = reopened(&e);
    for (e, when) in [(&e, "live"), (&again, "after reopen")] {
        assert_eq!(defs(e).cascade().doc_char().size, Some(14.0), "the size, {when}");
        assert_eq!(format!("{:?}", defs(e).cascade().doc_para()), ppr, "pPr defaults, {when}");
    }
}

#[test]
fn an_empty_character_default_survives_setting_the_paragraph_defaults() {
    use crate::api::value::{AutoOr, Points};
    let st = r#"<w:docDefaults><w:rPrDefault/><w:pPrDefault><w:pPr><w:spacing w:after="0"/></w:pPr></w:pPrDefault></w:docDefaults>"#;
    let mut e = open_pkg(&pkg(st, "<w:p><w:r><w:t>x</w:t></w:r></w:p>"));
    let d = crate::api::command::DocumentDefaults {
        spacing: Some(crate::api::command::ParagraphSpacing { after: Some(AutoOr::Value(Points(6.0))), ..Default::default() }),
        ..Default::default()
    };
    let rpr = format!("{:?}", defs(&e).cascade().doc_char());
    e.execute(Command::SetDocumentDefaults(d), fonts());
    let again = reopened(&e);
    for (e, when) in [(&e, "live"), (&again, "after reopen")] {
        assert_eq!(defs(e).cascade().doc_para().space_after, Some(6.0), "the spacing, {when}");
        assert_eq!(format!("{:?}", defs(e).cascade().doc_char()), rpr, "rPr defaults, {when}");
    }
}

const JOIN_STYLES: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="24"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:pPr><w:ind w:left="720"/></w:pPr><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>"#;

fn joined_runs(e: &Editor) -> (String, f64) {
    let p = first_para(e);
    let runs: Vec<String> =
        p.inlines.iter().filter_map(|i| if let Inline::Text(_, r) = i { Some(format!("{}/{}", r.size, r.bold)) } else { None }).collect();
    (runs.join(" "), p.style.ind_left)
}

fn joined() -> Editor {
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/><w:rPr><w:vanish/></w:rPr></w:pPr><w:r><w:t>Head </w:t></w:r></w:p><w:p><w:r><w:t>Body</w:t></w:r></w:p>"#;
    let e = open_pkg(&pkg(JOIN_STYLES, body));
    assert_eq!(first_para(&e).read_parts(), 2, "joined");
    e
}

#[test]
fn a_paragraph_joined_by_a_hidden_mark_keeps_its_first_part_through_a_style_edit() {
    let mut e = joined();
    let before = joined_runs(&e);
    let raw = xml_of(&e, "Normal");
    let xml = raw.replace("</w:style>", "<w:rPr><w:sz w:val=\"40\"/></w:rPr></w:style>");
    e.edit_styles("Modify Style", |s| s.set_xml(xml), fonts());
    let live = joined_runs(&e);
    assert_eq!(live.1, before.1, "indent kept");
    assert_eq!(live, joined_runs(&reopened(&e)), "same as reopen");
}

#[test]
fn a_paragraph_joined_by_a_hidden_mark_keeps_its_first_part_through_italic() {
    let mut e = joined();
    e.execute(Command::SelectAll, fonts());
    e.execute(Command::SetItalic(true), fonts());
    let italic = |e: &Editor| -> Vec<(String, bool)> {
        first_para(e).inlines.iter().filter_map(|i| if let Inline::Text(t, r) = i { Some((t.to_string(), r.italic)) } else { None }).collect()
    };
    let again = reopened(&e);
    for (e, when) in [(&e, "live"), (&again, "after reopen")] {
        let runs = italic(e);
        assert_eq!(runs.iter().map(|r| r.0.as_str()).collect::<String>(), "Head Body", "both parts' text, {when}");
        assert!(runs.iter().all(|r| r.1), "italic, {when}: {runs:?}");
    }
    assert_eq!(joined_runs(&e), joined_runs(&again), "same as reopen");
}

#[test]
fn editing_a_character_style_only_a_mark_uses_resolves_the_mark_again() {
    let st = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="character" w:styleId="Big"><w:name w:val="Big"/><w:rPr><w:sz w:val="48"/></w:rPr></w:style>"#;
    let body = r#"<w:p><w:pPr><w:rPr><w:rStyle w:val="Big"/></w:rPr></w:pPr></w:p>"#;
    let mut e = open_pkg(&pkg(st, body));
    let raw = xml_of(&e, "Big").replace("w:val=\"48\"", "w:val=\"96\"");
    e.edit_styles("Modify Style", |s| s.set_xml(raw), fonts());
    assert_eq!(first_para(&e).mark.size, 48.0);
    assert_eq!(first_para(&e).mark.size, first_para(&reopened(&e)).mark.size);
}

#[test]
fn ruby_text_follows_a_paragraph_style_edit() {
    let st = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
    let body = r#"<w:p><w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="center"/><w:hps w:val="10"/><w:hpsRaise w:val="18"/><w:hpsBaseText w:val="20"/><w:lid w:val="ja-JP"/></w:rubyPr><w:rt><w:r><w:t>kan</w:t></w:r></w:rt><w:rubyBase><w:r><w:t>X</w:t></w:r></w:rubyBase></w:ruby></w:r></w:p>"#;
    let mut e = open_pkg(&pkg(st, body));
    let sizes = |e: &Editor| {
        first_para(e)
            .inlines
            .iter()
            .find_map(|i| {
                if let Inline::Ruby(r, _) = i {
                    Some((r.base.iter().map(|x| x.1.size).collect::<Vec<_>>(), r.text.iter().map(|x| x.1.size).collect::<Vec<_>>()))
                } else {
                    None
                }
            })
            .expect("a ruby")
    };
    let raw = xml_of(&e, "Normal").replace("</w:style>", "<w:rPr><w:sz w:val=\"60\"/></w:rPr></w:style>");
    e.edit_styles("Modify Style", |s| s.set_xml(raw), fonts());
    assert_eq!(sizes(&e), (vec![30.0], vec![30.0]));
    assert_eq!(sizes(&e), sizes(&reopened(&e)));
}

const TN: &str = r#"<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/><w:tblPr><w:tblInd w:w="0" w:type="dxa"/></w:tblPr></w:style>"#;
const TG: &str = r#"<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/></w:style>"#;

#[test]
fn editing_normal_table_keeps_words_fixed_definition() {
    let mut live = definitions(&format!("{TN}{TG}"));
    let edited = TN.replace("</w:style>", "<w:tcPr><w:vAlign w:val=\"center\"/></w:tcPr><w:rPr><w:b/></w:rPr></w:style>");
    live.style_edits().set_xml(edited.clone()).expect("sets");
    let fresh = definitions(&format!("{edited}{TG}"));
    assert_eq!(held(&live, "TableNormal"), held(&fresh, "TableNormal"));
}

#[test]
fn editing_a_table_style_read_before_its_base_keeps_it_frozen() {
    let t = r#"<w:style w:type="table" w:styleId="T"><w:name w:val="T"/><w:basedOn w:val="TN"/><w:rPr><w:b/></w:rPr><w:tblStylePr w:type="firstRow"><w:tcPr><w:vAlign w:val="center"/></w:tcPr></w:tblStylePr></w:style>"#;
    let tn = r#"<w:style w:type="table" w:default="1" w:styleId="TN"><w:name w:val="TN"/><w:rPr><w:i/></w:rPr></w:style>"#;
    let inner = format!("{t}{tn}");
    let mut live = definitions(&inner);
    live.style_edits().set_xml(t.to_string()).expect("sets");
    let fresh = definitions(&inner);
    assert!(fresh.cascade().styles.styles["T"].frozen, "fixture is frozen on read");
    assert_eq!(held(&live, "T"), held(&fresh, "T"));
}

#[test]
fn the_default_styles_follow_a_style_edit() {
    let normal = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
    let mut live = definitions(normal);
    let as_char = normal.replace("w:type=\"paragraph\"", "w:type=\"character\"");
    live.style_edits().set_xml(as_char.clone()).expect("sets");
    let fresh = definitions(&as_char);
    let (live, fresh) = (live.cascade(), fresh.cascade());
    assert_eq!(live.styles.default_paragraph, fresh.styles.default_paragraph, "default paragraph");
    assert_eq!(live.styles.paragraph_order, fresh.styles.paragraph_order);
}

#[test]
fn deleting_the_default_table_style_clears_it() {
    let t = r#"<w:style w:type="table" w:default="1" w:customStyle="1" w:styleId="Cust"><w:name w:val="Cust"/></w:style>"#;
    let mut live = definitions(t);
    assert_eq!(live.cascade().styles.default_table.as_deref(), Some("Cust"));
    live.style_edits().delete("Cust").expect("deletes");
    assert_eq!(live.cascade().styles.default_table, None);
}

#[test]
fn a_style_edit_takes_one_style_element_alone() {
    let a = r#"<w:style w:type="paragraph" w:styleId="A"><w:name w:val="A"/></w:style>"#;
    let b = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
    let mut live = definitions(b);
    assert!(live.style_edits().set_xml(format!("{a}{b}")).is_err(), "two w:style elements");
    assert!(live.style_edits().set_xml(format!("{a}text")).is_err(), "text beside it");
    assert!(live.style_edits().set_xml(a.to_string()).is_ok());
}

#[test]
fn deleting_a_custom_table_style_falls_back_to_the_default_one() {
    let normal = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
    let cust = r#"<w:style w:type="table" w:customStyle="1" w:styleId="Cust"><w:name w:val="Cust"/><w:basedOn w:val="TableNormal"/></w:style>"#;
    let st = format!("{normal}{TN}{TG}{cust}");
    let body = r#"<w:tbl><w:tblPr><w:tblStyle w:val="Cust"/></w:tblPr><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>c</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let mut e = open_pkg(&pkg(&st, body));
    let style_id = |e: &Editor| e.index().table_ids().next().and_then(|t| e.index().table(e.document(), t).and_then(|t| t.style_id.clone()));
    assert_eq!(style_id(&e).as_deref(), Some("Cust"));
    let out = e.edit_styles("Delete Style", |s| s.delete("Cust"), fonts());
    assert!(matches!(out, super::super::commands::Outcome::Changed(_)), "{out:?}");
    assert!(style(&e, "Cust").is_none(), "deleted");
    let again = reopened(&e);
    for (e, when) in [(&e, "live"), (&again, "after reopen")] {
        assert_eq!(defs(e).cascade().styles.default_table.as_deref(), Some("TableNormal"), "{when}");
        assert_eq!(style_id(e).as_deref(), Some("TableNormal"), "the default table style, {when}");
    }
}

/// Setting the document defaults over 2 000 paragraph styles reaches the paragraphs in the last one; its cost as the
/// styles grow is the `hostile::styles_users` benchmark.
#[test]
fn a_style_edit_reaches_the_users_of_the_last_of_many_styles() {
    let n = 2_000;
    let mut st = String::from(r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#);
    for i in 0..n {
        st.push_str(&format!(r#"<w:style w:type="paragraph" w:styleId="Z{i:06}"><w:name w:val="Z{i:06}"/></w:style>"#));
    }
    let last = n - 1;
    let body: String = (0..n).map(|_| format!(r#"<w:p><w:pPr><w:pStyle w:val="Z{last:06}"/></w:pPr></w:p>"#)).collect();
    let mut e = open_pkg(&pkg(&st, &body));
    let d = crate::api::command::DocumentDefaults { size: Some(crate::api::value::Points(14.0)), ..Default::default() };
    e.execute(Command::SetDocumentDefaults(d), fonts());
    assert_eq!(first_para(&e).mark.size, 14.0, "the paragraphs follow the default");
}

#[test]
fn deleting_a_style_takes_it_out_of_the_paragraphs_and_runs_naming_it() {
    let st = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="paragraph" w:customStyle="1" w:styleId="Note"><w:name w:val="Note"/><w:basedOn w:val="Normal"/><w:rPr><w:sz w:val="40"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="Mark"><w:name w:val="Mark"/><w:rPr><w:b/></w:rPr></w:style>"#;
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Note"/><w:jc w:val="center"/><w:rPr><w:rStyle w:val="Mark"/></w:rPr></w:pPr><w:r><w:rPr><w:rStyle w:val="Mark"/><w:i/></w:rPr><w:t>a</w:t></w:r></w:p>"#;
    let mut e = open_pkg(&pkg(st, body));
    let id = |n: &str| crate::api::value::StyleId(n.into());
    e.execute(Command::DeleteStyle(id("Note")), fonts());
    e.execute(Command::DeleteStyle(id("Mark")), fonts());
    let doc = {
        use std::io::Read;
        let bytes = crate::docx::write::save(e.document(), e.docx()).expect("saves");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
        let mut s = String::new();
        z.by_name("word/document.xml").expect("the body").read_to_string(&mut s).expect("text");
        s
    };
    assert!(!doc.contains("Note") && !doc.contains("Mark"), "{doc}");
    assert!(doc.contains("<w:jc w:val=\"center\"/>") && doc.contains("<w:i/>"), "the rest stays: {doc}");
    let p = first_para(&e);
    let run = p.inlines.iter().find_map(|i| if let Inline::Text(_, r) = i { Some(r.clone()) } else { None }).expect("a run");
    assert_eq!((p.style.style_id.as_deref(), run.style_id.as_deref(), run.bold, run.italic, run.size), (Some("Normal"), None, false, true, 12.0));
    let again = reopened(&e);
    assert_eq!(first_para(&again).style.style_id, p.style.style_id);
    // A style made later under the id isn't theirs.
    let note = r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="Note"><w:name w:val="Note"/><w:rPr><w:sz w:val="60"/></w:rPr></w:style>"#;
    e.edit_styles("New Style", |s| s.set_xml(note.into()), fonts());
    assert_eq!(first_para(&e).style.style_id.as_deref(), Some("Normal"));
    e.execute(Command::Undo(Default::default()), fonts());
    e.execute(Command::Undo(Default::default()), fonts());
    e.execute(Command::Undo(Default::default()), fonts());
    assert_eq!(first_para(&e).style.style_id.as_deref(), Some("Note"), "one undo step each");
}

const LINKED: &str = r#"<w:docDefaults><w:rPrDefault><w:rPr><w:sz w:val="22"/></w:rPr></w:rPrDefault><w:pPrDefault/></w:docDefaults>
<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="character" w:default="1" w:styleId="DefaultParagraphFont"><w:name w:val="Default Paragraph Font"/></w:style>
<w:style w:type="paragraph" w:styleId="Heading1"><w:name w:val="heading 1"/><w:basedOn w:val="Normal"/><w:link w:val="Heading1Char"/><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="Heading1Char"><w:name w:val="Heading 1 Char"/><w:basedOn w:val="DefaultParagraphFont"/><w:link w:val="Heading1"/><w:rPr><w:b/><w:sz w:val="32"/></w:rPr></w:style>
<w:style w:type="character" w:customStyle="1" w:styleId="FooChar"><w:name w:val="Foo Char"/><w:rPr><w:i/></w:rPr></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style>
<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/></w:style>"#;

fn linked() -> Editor {
    open_pkg(&pkg(LINKED, r#"<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>Head</w:t></w:r></w:p>"#))
}

fn dialog(e: &Editor, open: crate::api::services::StyleOpen) -> crate::api::services::StyleDialog {
    e.style_dialog_open(open).expect("opens")
}

#[test]
fn a_new_style_made_a_character_style_takes_a_character_base() {
    use crate::api::services::{StyleDialogType, StyleOpen};
    let mut e = linked();
    let was = dialog(&e, StyleOpen::Create);
    assert_eq!(was.based_on.as_ref().map(|b| b.0.as_str()), Some("Heading1"), "the selection's paragraph style");
    let mut now = was.clone();
    now.kind = StyleDialogType::Character;
    now.name = "Accent".into();
    let v = e.style_dialog_update(&was, now, fonts()).expect("updates");
    assert_eq!(v.based_on.as_ref().map(|b| b.0.as_str()), Some("DefaultParagraphFont"));
    e.style_dialog_apply(v, fonts());
    let accent = style(&e, "Accent").expect("made");
    assert_eq!((accent.kind, accent.based_on.as_deref()), (crate::format::StyleKind::Character, Some("DefaultParagraphFont")));
}

#[test]
fn a_style_dialog_refuses_a_base_of_another_type_or_another_style_to_edit() {
    use crate::api::services::StyleOpen;
    use crate::api::value::StyleId;
    let mut e = linked();
    let mut v = dialog(&e, StyleOpen::Create);
    v.name = "Body".into();
    v.pending = v.pending.replace("w:val=\"Heading1\"", "w:val=\"FooChar\"");
    assert!(matches!(e.style_dialog_apply(v, fonts()), super::super::commands::Outcome::Refused(_)), "based on a character style");
    let mut v = dialog(&e, StyleOpen::Modify(StyleId("Heading1".into())));
    v.pending = v.pending.replace("w:styleId=\"Heading1\"", "w:styleId=\"Normal\"");
    assert!(matches!(e.style_dialog_apply(v, fonts()), super::super::commands::Outcome::Refused(_)), "another style's id");
    assert_eq!(name(&e, "Normal").as_deref(), Some("Normal"));
}

#[test]
fn a_new_linked_style_takes_a_character_id_no_style_has() {
    use crate::api::services::{StyleDialogType, StyleOpen};
    let mut e = linked();
    let mut v = dialog(&e, StyleOpen::Create);
    (v.name, v.kind) = ("Foo".into(), StyleDialogType::Linked);
    e.style_dialog_apply(v, fonts());
    assert_eq!(style(&e, "Foo").and_then(|s| s.link.clone()).as_deref(), Some("FooChar1"));
    assert_eq!(name(&e, "FooChar").as_deref(), Some("Foo Char"), "the other style stays");
    assert!(xml_of(&e, "FooChar").contains("<w:i/>"));
}

#[test]
fn modifying_a_linked_style_formats_its_character_half() {
    use crate::api::services::StyleOpen;
    use crate::api::value::{Points, StyleId};
    let mut e = linked();
    let was = dialog(&e, StyleOpen::Modify(StyleId("Heading1".into())));
    let mut now = was.clone();
    now.size = Points(20.0);
    let v = e.style_dialog_update(&was, now, fonts()).expect("updates");
    e.style_dialog_apply(v, fonts());
    let size = |id: &str| style(&e, id).and_then(|s| s.format.char.size);
    assert_eq!((size("Heading1"), size("Heading1Char")), (Some(20.0), Some(20.0)));
}

#[test]
fn only_a_paragraph_style_applies_to_paragraphs() {
    use crate::api::value::StyleId;
    let mut e = linked();
    let out = e.execute(Command::SetParagraphStyle(StyleId("TableGrid".into())), fonts());
    assert!(matches!(out, super::super::commands::Outcome::Refused(_)));
    assert_eq!(first_para(&e).style.style_id.as_deref(), Some("Heading1"));
}

const GRID: &str = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>
<w:style w:type="table" w:default="1" w:styleId="TableNormal"><w:name w:val="Normal Table"/></w:style>
<w:style w:type="table" w:styleId="TableGrid"><w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/><w:tblPr><w:tblBorders><w:top w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:left w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:bottom w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:right w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideH w:val="single" w:sz="4" w:space="0" w:color="auto"/><w:insideV w:val="single" w:sz="4" w:space="0" w:color="auto"/></w:tblBorders></w:tblPr></w:style>"#;

/// The first table's borders, band sizes and each cell's fill and margins.
fn table_look(e: &Editor) -> String {
    let t = e.index().table_ids().next().and_then(|t| e.index().table(e.document(), t)).expect("a table");
    let cells: Vec<String> = t.rows.iter().flat_map(|r| &r.cells).map(|c| format!("{:?} {:?} {:?}", c.shading, c.margins, c.top)).collect();
    format!("{:?} {:?} {:?} {}", t.style_id, t.borders, t.bands, cells.join(" | "))
}

#[test]
fn a_table_style_edit_formats_its_tables_as_a_fresh_read_does() {
    let body = r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc><w:tc><w:p><w:r><w:t>b</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let mut e = open_pkg(&pkg(GRID, body));
    let raw = xml_of(&e, "TableGrid").replace("w:sz=\"4\"", "w:sz=\"18\"").replace(
        "</w:tblBorders></w:tblPr>",
        r#"</w:tblBorders><w:tblStyleRowBandSize w:val="2"/><w:tblCellMar><w:left w:w="216" w:type="dxa"/></w:tblCellMar></w:tblPr><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="FFFF00"/></w:tcPr>"#,
    );
    let before = table_look(&e);
    e.edit_styles("Modify Style", |s| s.set_xml(raw), fonts());
    let live = table_look(&e);
    assert_ne!(live, before, "the style changed the table");
    assert_eq!(live, table_look(&reopened(&e)));
    e.execute(Command::Undo(Default::default()), fonts());
    assert_eq!(table_look(&e), before);
}

#[test]
fn an_inserted_table_takes_its_style_as_a_fresh_read_does() {
    let mut e = open_pkg(&pkg(GRID, "<w:p/>"));
    e.execute(Command::InsertTable(crate::api::command::TableSize { rows: 2, columns: 2 }), fonts());
    assert!(table_look(&e).starts_with("Some(\"TableGrid\")"), "{}", table_look(&e));
    assert_eq!(table_look(&e), table_look(&reopened(&e)));
    // A document without Table Grid: the table's own lines and margins.
    let mut e = open_pkg(&pkg(r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#, "<w:p/>"));
    e.execute(Command::InsertTable(crate::api::command::TableSize { rows: 1, columns: 2 }), fonts());
    assert!(table_look(&e).contains("5.4"), "{}", table_look(&e));
    assert_eq!(table_look(&e), table_look(&reopened(&e)));
}

#[test]
fn a_style_edit_with_track_changes_on_records_no_revisions() {
    let st = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
    let mut e = open_pkg(&pkg(st, "<w:p><w:r><w:t>x</w:t></w:r></w:p>"));
    e.execute(Command::SetTrackChanges(true), fonts());
    assert!(e.tracking(), "setup: tracking");
    let raw = xml_of(&e, "Normal").replace("</w:style>", "<w:pPr><w:jc w:val=\"center\"/></w:pPr><w:rPr><w:sz w:val=\"40\"/></w:rPr></w:style>");
    e.edit_styles("Modify Style", |s| s.set_xml(raw), fonts());
    let p = first_para(&e);
    assert_eq!((p.style.jc, p.mark.size), (crate::docx::props::Jc::Center, 20.0), "the style applies");
    assert!(p.style.change.is_none() && p.mark.rev.fmt.is_none(), "no formatting revision");
    assert!(p.inlines.iter().filter_map(|i| i.run()).all(|r| r.rev.fmt.is_none()));
}

#[test]
fn a_built_in_style_the_document_lacks_is_listed_applied_and_added_in_one_step() {
    use crate::api::value::StyleId;
    let mut e =
        Editor::open(&super::blank_body("<w:p><w:r><w:t>Head</w:t></w:r></w:p><w:p><w:r><w:t>body</w:t></w:r></w:p>"), fonts()).expect("opens");
    e.complete(fonts());
    assert!(style(&e, "Heading1").is_none(), "a blank document defines no headings");
    let listed = crate::services::styles::list(e.document(), None, false);
    assert!(listed.iter().any(|s| s.id.0 == "Heading1" && s.name == "Heading 1" && s.preview.size.0 == 20.0), "the gallery offers it");
    let undo = e.history().undo_depth();
    let out = e.execute(Command::SetParagraphStyle(StyleId("Heading1".into())), fonts());
    assert!(matches!(out, super::super::commands::Outcome::Changed(_)), "{out:?}");
    let p = first_para(&e);
    assert_eq!((p.style.style_id.as_deref(), p.style.keep_next, p.style.outline_lvl), (Some("Heading1"), true, Some(0)));
    assert!(p.inlines.iter().filter_map(|i| i.run()).all(|r| r.size == 20.0));
    assert_eq!(e.history().undo_depth(), undo + 1, "one undo step");
    assert_eq!(listed.len(), crate::services::styles::list(e.document(), None, false).len(), "listed once, defined now");
    let again = reopened(&e);
    assert_eq!(first_para(&again).style.style_id.as_deref(), Some("Heading1"));
    e.execute(Command::Undo(Default::default()), fonts());
    assert!(style(&e, "Heading1").is_none(), "undone with it");
    e.execute(Command::Select(crate::api::command::SelectUnit::Paragraph), fonts());
    e.execute(Command::ApplyCharacterStyle(Some(StyleId("Strong".into()))), fonts());
    assert!(first_para(&e).inlines.iter().filter_map(|i| i.run()).any(|r| r.bold && r.style_id.as_deref() == Some("Strong")));
    assert!(matches!(e.execute(Command::SetParagraphStyle(StyleId("Strong".into())), fonts()), super::super::commands::Outcome::Refused(_)));
}

#[test]
fn a_built_in_style_the_document_lacks_opens_in_the_style_dialog_and_saves_with_it() {
    use crate::api::services::StyleOpen;
    use crate::api::value::{Points, StyleId};
    let mut e = Editor::open(&super::blank_body("<w:p><w:r><w:t>x</w:t></w:r></w:p>"), fonts()).expect("opens");
    e.complete(fonts());
    let was = e.style_dialog_open(StyleOpen::Modify(StyleId("Heading4".into()))).expect("opens on the built-in");
    let mut now = was.clone();
    now.size = Points(30.0);
    let v = e.style_dialog_update(&was, now, fonts()).expect("updates");
    e.style_dialog_apply(v, fonts());
    let h4 = style(&e, "Heading4").expect("added");
    assert_eq!((h4.name.as_deref(), h4.format.char.size, h4.based_on.as_deref()), (Some("heading 4"), Some(30.0), Some("Normal")));
}

#[test]
fn a_session_takes_a_built_in_style_the_document_lacks() {
    use crate::api::engine::{Engine, SessionOptions};
    use crate::api::value::StyleId;
    let mut engine = Engine::new(crate::api::fonts::FontLibrary::empty());
    let id = engine.create_session(SessionOptions::default());
    let s = engine.session(id).expect("a session");
    s.run(Command::InsertText("Head".into())).expect("types");
    s.run(Command::SetParagraphStyle(StyleId("Heading2".into()))).expect("applies a built-in");
    assert!(s.run(Command::SetParagraphStyle(StyleId("NoSuchStyle".into()))).is_err());
}

#[test]
fn a_table_style_edit_keeps_the_tables_own_alignment_and_row_heights() {
    use crate::api::value::{AutoOr, HeightRule, HorizontalAlignment, Points, RowHeight};
    let body = r#"<w:tbl><w:tblPr><w:tblStyle w:val="TableGrid"/><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>a</w:t></w:r></w:p></w:tc></w:tr></w:tbl><w:p/>"#;
    let style = GRID
        .replace("<w:tblPr><w:tblBorders>", r#"<w:tblPr><w:jc w:val="right"/><w:tblBorders>"#)
        .replace("</w:tblPr></w:style>", r#"</w:tblPr><w:trPr><w:cantSplit/></w:trPr></w:style>"#);
    let mut e = open_pkg(&pkg(&style, body));
    let look = |e: &Editor| {
        let t = e.index().table_ids().next().and_then(|t| e.index().table(e.document(), t)).expect("a table");
        (t.jc, t.rows[0].height, t.rows[0].cant_split)
    };
    assert_eq!(look(&e), (crate::docx::props::Jc::Right, None, true), "the style's");
    e.execute(Command::SetTableAlignment(HorizontalAlignment::Center), fonts());
    e.execute(Command::SetRowHeight(AutoOr::Value(RowHeight { height: Points(30.0), rule: HeightRule::Exact })), fonts());
    e.execute(Command::SetRowCanBreak(true), fonts());
    let own = look(&e);
    assert_eq!(own, (crate::docx::props::Jc::Center, Some((30.0, crate::docx::HeightRule::Exact)), false));
    let raw = xml_of(&e, "TableGrid").replace("w:sz=\"4\"", "w:sz=\"12\"");
    e.edit_styles("Modify Style", |s| s.set_xml(raw), fonts());
    assert_eq!(look(&e), own, "the table's own stay");
    assert_eq!(look(&reopened(&e)), own);
    let xml = {
        use std::io::Read;
        let bytes = crate::docx::write::save(e.document(), e.docx()).expect("saves");
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
        let mut s = String::new();
        z.by_name("word/document.xml").expect("the body").read_to_string(&mut s).expect("text");
        s
    };
    assert_eq!(
        (xml.matches("<w:trHeight").count(), xml.matches("<w:jc w:val=\"center\"/>").count(), xml.matches("<w:cantSplit").count()),
        (1, 1, 1),
        "{xml}"
    );
    assert_eq!(table_look(&e), table_look(&reopened(&e)));
    // Taken out of the style, the style's alignment goes from the tables that took it.
    let mut e = open_pkg(&pkg(&style, body));
    let raw = xml_of(&e, "TableGrid").replace(r#"<w:jc w:val="right"/>"#, "").replace("<w:cantSplit/>", "");
    e.edit_styles("Modify Style", |s| s.set_xml(raw), fonts());
    assert_eq!(look(&e), (crate::docx::props::Jc::Left, None, false));
    assert_eq!(look(&e), look(&reopened(&e)));
}

fn bigger_normal(e: &mut Editor) {
    let raw = xml_of(e, "Normal");
    let xml = raw.replace("</w:style>", "<w:rPr><w:sz w:val=\"40\"/></w:rPr></w:style>");
    e.edit_styles("Modify Style", |s| s.set_xml(xml), fonts());
}

fn delete(e: &mut Editor) {
    let d = crate::api::command::DeleteOptions { direction: crate::api::value::Direction::Forward, unit: None };
    e.execute(Command::Delete(d), fonts());
}

#[test]
fn a_paragraph_joined_by_a_hidden_mark_keeps_its_parts_after_its_first_part_is_edited() {
    let mut e = joined();
    for _ in 0..4 {
        delete(&mut e);
    }
    bigger_normal(&mut e);
    assert_eq!(joined_runs(&e), joined_runs(&reopened(&e)));
}

#[test]
fn a_paragraph_joined_by_a_hidden_mark_keeps_its_parts_through_an_undone_delete_across_them() {
    let ends = |e: &Editor| Some(first_para(e).joined.iter().map(|j| j.end).collect::<Vec<_>>());
    let mut e = joined();
    let read = ends(&e);
    let para = crate::layout::ParaId(first_para(&e).id);
    e.select_range(para, crate::layout::Unit(3), crate::layout::Unit(7), fonts());
    delete(&mut e);
    assert_eq!(ends(&e), Some(vec![3]), "\"Hea\" and \"dy\"");
    e.execute(Command::Undo(Default::default()), fonts());
    assert_eq!(ends(&e), read);
    e.execute(Command::Redo(Default::default()), fonts());
    assert_eq!(ends(&e), Some(vec![3]));
    e.execute(Command::Undo(Default::default()), fonts());
    bigger_normal(&mut e);
    assert_eq!(joined_runs(&e), joined_runs(&reopened(&e)));
}

#[test]
fn a_joined_paragraph_s_later_part_takes_its_own_style_where_it_starts_after_an_edit() {
    let starts = |e: &Editor| {
        let p = first_para(e);
        (p.joined.iter().map(|j| j.end).collect::<Vec<_>>(), p.style.joined.iter().map(|(at, _)| *at).collect::<Vec<_>>())
    };
    let mut e = joined();
    assert_eq!(starts(&e), (vec![5], vec![5]), "compat 14: the body's own style from its start");
    let para = crate::layout::ParaId(first_para(&e).id);
    e.select_range(para, crate::layout::Unit(4), crate::layout::Unit(4), fonts());
    e.execute(Command::InsertText("ing".into()), fonts());
    assert_eq!(starts(&e), (vec![8], vec![8]), "\"Heading \"");
    assert_eq!(starts(&reopened(&e)), starts(&e), "as reading it again gives");
    e.execute(Command::Undo(Default::default()), fonts());
    assert_eq!(starts(&e), (vec![5], vec![5]));
}

#[test]
fn a_table_style_dialog_refuses_an_indent_or_cell_margin_out_of_range() {
    use crate::api::services::{DialogValues, StyleOpen};
    let mut e = open_pkg(&pkg(GRID, "<w:p/>"));
    let v = dialog(&e, StyleOpen::Modify(crate::api::value::StyleId("TableGrid".into())));
    let start = e.style_table_properties(&v.pending, v.table_part).expect("table properties");
    for (indent, margin) in [(1e300, 0.0), (0.0, 1e300), (0.0, -1.0)] {
        let mut now = start.clone();
        now.indent = crate::api::value::Points(indent);
        now.cell_margins.left = crate::api::value::Points(margin);
        let got = e.style_dialog_table_format(&v, &DialogValues::TableProperties(start.clone()), &DialogValues::TableProperties(now));
        assert!(got.is_err(), "indent {indent}, margin {margin}");
    }
}

#[test]
fn a_table_style_dialogs_table_properties_are_its_parts_and_let_rows_break() {
    use crate::api::services::{DialogValues, StyleOpen, TableStylePart};
    use crate::api::state::Tri;
    use crate::api::value::CellAlignment;
    // Rows of the base don't break
    let base = r#"<w:style w:type="table" w:customStyle="1" w:styleId="Strict"><w:name w:val="Strict"/><w:basedOn w:val="TableNormal"/><w:trPr><w:cantSplit/></w:trPr></w:style>"#;
    let grid = GRID
        .replace(r#"<w:name w:val="Table Grid"/><w:basedOn w:val="TableNormal"/>"#, r#"<w:name w:val="Table Grid"/><w:basedOn w:val="Strict"/>"#)
        .replace(
            "</w:tblPr></w:style>",
            r#"</w:tblPr><w:tblStylePr w:type="firstRow"><w:tcPr><w:vAlign w:val="center"/></w:tcPr></w:tblStylePr></w:style>"#,
        );
    let grid = grid.replace(r#"<w:style w:type="table" w:styleId="TableGrid">"#, &format!(r#"{base}<w:style w:type="table" w:styleId="TableGrid">"#));
    let mut e = open_pkg(&pkg(&grid, "<w:p/>"));
    let mut v = dialog(&e, StyleOpen::Modify(crate::api::value::StyleId("TableGrid".into())));
    v.table_part = TableStylePart::HeaderRow;
    let start = e.style_table_properties(&v.pending, v.table_part).expect("table properties");
    assert_eq!(start.cell_alignment, Tri::Uniform(CellAlignment::Center), "the header row's");
    assert_eq!(start.row_can_break, Tri::Uniform(false), "the base's");
    let mut now = start.clone();
    now.row_can_break = Tri::Uniform(true);
    let after = e.style_dialog_table_format(&v, &DialogValues::TableProperties(start), &DialogValues::TableProperties(now)).expect("applies");
    assert_eq!(e.style_table_properties(&after.pending, after.table_part).expect("again").row_can_break, Tri::Uniform(true));
}

#[test]
fn no_bullets_or_numbering_in_the_style_dialog_is_none_over_a_numbered_base() {
    use crate::api::services::StyleOpen;
    let styles = concat!(
        r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#,
        r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="Steps"><w:name w:val="Steps"/><w:basedOn w:val="Normal"/><w:pPr><w:numPr><w:numId w:val="1"/></w:numPr></w:pPr></w:style>"#,
        r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="Step"><w:name w:val="Step"/><w:basedOn w:val="Steps"/></w:style>"#,
        r#"<w:style w:type="paragraph" w:customStyle="1" w:styleId="Plain"><w:name w:val="Plain"/><w:basedOn w:val="Normal"/></w:style>"#,
    );
    let mut e = open_pkg(&pkg(styles, "<w:p/>"));
    let v = dialog(&e, StyleOpen::Modify(crate::api::value::StyleId("Step".into())));
    let none = e.style_dialog_numbering(&v, None).expect("numbers");
    assert!(none.pending.contains(r#"<w:numId w:val="0"/>"#), "{}", none.pending);
    let v = dialog(&e, StyleOpen::Modify(crate::api::value::StyleId("Plain".into())));
    let none = e.style_dialog_numbering(&v, None).expect("numbers");
    assert!(!none.pending.contains("numPr"), "{}", none.pending);
}

#[test]
fn renaming_a_linked_style_keeps_its_character_halfs_formatting() {
    use crate::api::services::StyleOpen;
    use crate::api::value::StyleId;
    let st = LINKED.replace(
        "<w:style w:type=\"character\" w:customStyle=\"1\" w:styleId=\"FooChar\">",
        concat!(
            "<w:style w:type=\"paragraph\" w:customStyle=\"1\" w:styleId=\"Quote\"><w:name w:val=\"Quote\"/><w:basedOn w:val=\"Normal\"/><w:link w:val=\"QuoteChar\"/></w:style>",
            "<w:style w:type=\"character\" w:customStyle=\"1\" w:styleId=\"QuoteChar\"><w:name w:val=\"Quote Char\"/><w:basedOn w:val=\"DefaultParagraphFont\"/><w:link w:val=\"Quote\"/><w:rPr><w:i/></w:rPr></w:style>",
            "<w:style w:type=\"character\" w:customStyle=\"1\" w:styleId=\"FooChar\">"
        ),
    );
    let mut e = open_pkg(&pkg(&st, r#"<w:p><w:r><w:rPr><w:rStyle w:val="QuoteChar"/></w:rPr><w:t>q</w:t></w:r></w:p>"#));
    let italic = |e: &Editor| first_para(e).inlines.iter().find_map(|i| if let Inline::Text(_, r) = i { Some(r.italic) } else { None });
    assert_eq!(italic(&e), Some(true), "setup: the character style's italic");
    let was = dialog(&e, StyleOpen::Modify(StyleId("Quote".into())));
    let mut now = was.clone();
    now.name = "Quotation".into();
    let v = e.style_dialog_update(&was, now, fonts()).expect("updates");
    e.style_dialog_apply(v, fonts());
    assert_eq!(name(&e, "Quote").as_deref(), Some("Quotation"), "renamed");
    assert!(xml_of(&e, "QuoteChar").contains("<w:i/>"), "the character half keeps its formatting");
    assert_eq!((italic(&e), italic(&reopened(&e))), (Some(true), Some(true)));
}

#[test]
fn a_style_dialog_refuses_another_type_than_the_style_it_opened_on() {
    use crate::api::command::ListLevel;
    use crate::api::services::{StyleDialogType, StyleOpen};
    use crate::api::value::StyleId;
    let mut e = linked();
    let was = xml_of(&e, "Heading1");
    let rev = e.revision();
    let mut v = dialog(&e, StyleOpen::Modify(StyleId("Heading1".into())));
    v.kind = StyleDialogType::List;
    v.list_levels = vec![ListLevel { text: "%1.".into(), start: 1, ..Default::default() }];
    assert!(matches!(e.style_dialog_apply(v, fonts()), super::super::commands::Outcome::Refused(_)));
    assert_eq!((defs(&e).style_xml("Heading1"), e.revision()), (Some(was), rev), "nothing changed");
}

#[test]
fn a_table_style_dialog_change_takes_an_unchanged_border_past_the_range() {
    use crate::api::services::{DialogValues, StyleOpen};
    use crate::api::value::{Points, StyleId};
    let mut e = open_pkg(&pkg(&GRID.replacen("w:sz=\"4\"", "w:sz=\"96\"", 1), "<w:p/>"));
    let was = dialog(&e, StyleOpen::Modify(StyleId("TableGrid".into())));
    assert_eq!(was.border.as_ref().map(|b| b.width), Some(Points(12.0)), "setup: a 12 pt line, as read");
    let mut now = was.clone();
    now.size = Points(20.0);
    let v = e.style_dialog_update(&was, now, fonts()).expect("a size change leaves the border alone");
    assert_eq!(v.size, Points(20.0));
    let mut start = e.borders_shading_values(Some(&v.pending), false).expect("borders and shading");
    start.top = was.border.clone();
    let mut fill = start.clone();
    fill.fill = crate::api::value::NoneOr::Value(crate::api::value::Color(0xFFFF00));
    e.style_dialog_table_format(&v, &DialogValues::BordersShading(Box::new(start.clone())), &DialogValues::BordersShading(Box::new(fill)))
        .expect("a shading change");
    let mut wide = start.clone();
    wide.bottom = was.border.clone();
    assert!(
        e.style_dialog_table_format(&v, &DialogValues::BordersShading(Box::new(start)), &DialogValues::BordersShading(Box::new(wide))).is_err(),
        "a new line past 6 pt"
    );
}

#[test]
fn a_built_in_table_style_outside_a_table_adds_nothing() {
    use crate::api::value::StyleId;
    let mut e = Editor::open(&super::blank_body("<w:p><w:r><w:t>text</w:t></w:r></w:p>"), fonts()).expect("opens");
    e.complete(fonts());
    assert!(style(&e, "TableSimple1").is_none(), "setup: a style the document lacks");
    let (rev, undo) = (e.revision(), e.history().undo_depth());
    let out = e.execute(Command::SetTableStyle(StyleId("TableSimple1".into())), fonts());
    assert!(matches!(out, super::super::commands::Outcome::Unchanged(_)), "{out:?}");
    assert!(style(&e, "TableSimple1").is_none(), "no definition added");
    assert_eq!((e.revision(), e.history().undo_depth()), (rev, undo), "no undo step");
}

#[test]
fn defaults_set_in_a_self_closing_styles_part_save_well_formed() {
    let doc = format!(
        r#"<w:document xmlns:w="{W}"><w:body><w:p><w:r><w:t>x</w:t></w:r></w:p><w:sectPr><w:pgSz w:w="12240" w:h="15840"/></w:sectPr></w:body></w:document>"#
    );
    let empty = format!(r#"<w:styles xmlns:w="{W}"/>"#);
    let parts = vec![("word/document.xml".to_string(), doc.into_bytes()), ("word/styles.xml".to_string(), empty.into_bytes())];
    let bytes = crate::docx::write::repackage(&crate::docx::blank::blank_docx(), &parts, zip::CompressionMethod::Deflated).expect("repackages");
    let mut e = open_pkg(&bytes);
    let d = crate::api::command::DocumentDefaults { size: Some(crate::api::value::Points(14.0)), ..Default::default() };
    e.execute(Command::SetDocumentDefaults(d), fonts());
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let mut xml = String::new();
    std::io::Read::read_to_string(&mut zip::ZipArchive::new(std::io::Cursor::new(&saved)).unwrap().by_name("word/styles.xml").unwrap(), &mut xml)
        .unwrap();
    let dom = roxmltree::Document::parse(&xml).unwrap_or_else(|err| panic!("{err}: {xml}"));
    assert!(dom.root_element().children().any(|n| n.has_tag_name("docDefaults")), "{xml}");
    assert_eq!(defs(&reopened(&e)).cascade().doc_char().size, Some(14.0));
}

#[test]
fn latent_styles_are_set_from_one_element_alone() {
    let mut live = definitions(TN);
    let one = r#"<w:latentStyles w:defUIPriority="99"/>"#;
    assert!(live.style_edits().set_latent_xml(format!("{one}{TG}")).is_err(), "a fragment with another element");
    let latent = |d: &Definitions| d.typed().styles.latent.as_ref().map(|l| l.xml(&d.colours(), &d.cx()).into_owned());
    assert_eq!(latent(&live), None);
    live.style_edits().set_latent_xml(one.to_string()).expect("one element");
    assert_eq!(latent(&live).as_deref(), Some(one));
}

/// The styles part `e` saves.
fn saved_styles(e: &Editor) -> String {
    use std::io::Read;
    let bytes = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
    let mut s = String::new();
    z.by_name("word/styles.xml").expect("the styles part").read_to_string(&mut s).expect("reads");
    s
}

/// Normal, in the styles `styles`, updated to the formatting at the start of `body`: the styles part saved.
fn update_normal(styles: &str, body: &str) -> String {
    let mut e = open_pkg(&pkg(styles, body));
    let p = super::texts_ids(&e)[0];
    e.select_range(p, crate::layout::Unit(1), crate::layout::Unit(1), fonts());
    e.execute(Command::UpdateStyleToSelection(crate::api::value::StyleId("Normal".into())), fonts());
    saved_styles(&e)
}

#[test]
fn a_style_updated_to_the_selection_drops_what_it_held_beside_a_child_replaced() {
    let normal = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/><w:pPr><w:ind w:left="720" w:leftChars="300"/></w:pPr></w:style>"#;
    let x = update_normal(normal, r#"<w:p><w:pPr><w:ind w:left="1440"/></w:pPr><w:r><w:t>text</w:t></w:r></w:p>"#);
    assert!(x.contains(r#"w:left="1440""#) && !x.contains("leftChars"), "{x}");
}

#[test]
fn a_style_updated_to_the_selection_takes_no_tracked_change() {
    let normal = r#"<w:style w:type="paragraph" w:default="1" w:styleId="Normal"><w:name w:val="Normal"/></w:style>"#;
    let change = |id: u32| format!(r#"<w:rPrChange w:id="{id}" w:author="A" w:date="2020-01-01T00:00:00Z"><w:rPr/></w:rPrChange>"#);
    let body = format!(r#"<w:p><w:r><w:rPr><w:b/>{}{}</w:rPr><w:t>text</w:t></w:r></w:p>"#, change(1), change(2));
    let x = update_normal(normal, &body);
    assert!(x.contains("<w:b/>") && !x.contains("rPrChange"), "{x}");
}

// What a style made or edited writes

fn fixture(dir: &str, name: &str) -> Editor {
    let path = crate::layout::tests::output::root().join("fixtures").join(dir).join(name);
    Editor::open(&std::fs::read(&path).expect("reads"), fonts()).expect("opens")
}

/// A new style from a paragraph whose formatting is written under the main part's own prefix (or a default
/// namespace) keeps its formatting in the styles part.
#[test]
fn a_style_from_formatting_under_another_prefix_keeps_it() {
    use super::super::position::{Position, StoryId};
    use super::super::selection::{Granularity, Selection};
    use crate::api::styles::{NewStyle, StyleCategory};
    for (k, jc, run) in [(1, "center", "<w:b/>"), (2, "right", "<w:i/>")] {
        let mut e = fixture("model", "namespace-dependencies.docx");
        let at = Position::text(StoryId::Body, super::para_id(&e, k), crate::layout::Unit(2));
        e.selection = Selection::range(at, at, Granularity::Char);
        let new = NewStyle { category: StyleCategory::Paragraph, from_selection: true, ..Default::default() };
        let (out, id) = e.create_style(new, fonts());
        assert!(matches!(out, super::super::commands::Outcome::Changed(_)), "{out:?}");
        let id = id.expect("its id").0;
        let typed = defs(&e).typed();
        let (cx, colours) = (typed.styles.cx(), typed.cascade.colours);
        let xml = typed.styles.styles[id.as_str()].xml(&colours, &cx).into_owned();
        assert!(xml.contains(&format!("<w:pPr><w:jc w:val=\"{jc}\"/></w:pPr><w:rPr>{run}</w:rPr>")), "paragraph {k}: {xml}");
    }
}

/// A table style's part emptied and then edited again in one change keeps its type.
#[test]
fn a_table_part_emptied_and_edited_again_keeps_its_type() {
    use crate::api::services::TableStylePart;
    use crate::api::styles::{StyleChange, TablePartFormatting};
    use crate::api::value::{CellAlignment, StyleId};
    let mut e = fixture("render", "table-shading.docx");
    let formatting = vec![Command::SetCellShading(None), Command::SetCellAlignment(CellAlignment::Center)];
    let change =
        StyleChange { parts: vec![TablePartFormatting { part: TableStylePart::OddBandedRows, clear: false, formatting }], ..Default::default() };
    let out = e.modify_style(&StyleId("BandedGrid".into()), change, fonts());
    assert!(matches!(out, super::super::commands::Outcome::Changed(_)), "{out:?}");
    let typed = defs(&e).typed();
    let (cx, colours) = (typed.styles.cx(), typed.cascade.colours);
    let xml = typed.styles.styles["BandedGrid"].xml(&colours, &cx).into_owned();
    assert_eq!(xml.matches("<w:tblStylePr").count(), xml.matches("<w:tblStylePr w:type=").count(), "{xml}");
    assert!(xml.contains("<w:tblStylePr w:type=\"band1Horz\"><w:tcPr><w:vAlign w:val=\"center\"/></w:tcPr></w:tblStylePr>"), "{xml}");
}
