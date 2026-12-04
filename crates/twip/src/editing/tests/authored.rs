//! Authored formatting: a document built from typed properties with no XML or package, the package generated from it,
//! layout reuse after an edit that changes no effective value, and explicit formatting equal to the inherited value
//! through later edits

use crate::docx::definitions::DefinitionsXml;
use crate::docx::definitions::TypedDefsXml;
use crate::docx::list_xml::NumberingXml;
use std::io::{Read, Write};
use std::rc::Rc;

use super::fonts;
use crate::api::command::{Command as C, Indents};
use crate::api::styles::{StyleChange, StyleModification};
use crate::api::value::{Alignment, Points};
use crate::docx::char_props::RunDirect;
use crate::docx::char_props::RunXml;
use crate::docx::drawing::theme::theme_fonts;
use crate::docx::model::ThemeColourRef;
use crate::docx::para_props::ParaXml;
use crate::docx::props::Jc;
use crate::docx::write::GenerateError;
use crate::docx::{Block, BreakKind, Columns, Document, Inline, Paragraph, Run, Section, SectionBreak, next_para_id};
use crate::drawing::colour::SchemeSlot;
use crate::editing::Editor;
use crate::editing::commands::{Command, Outcome};
use crate::format::{CharProps, Color, FontRef, ScriptClass, ScriptFonts, ThemeFace, Toggle};
use crate::layout::{ParaId, Unit};

fn section(blocks: Vec<Block>) -> Section {
    Section {
        break_kind: SectionBreak::NextPage,
        page_w: 612.0,
        page_h: 792.0,
        top: 72.0,
        bottom: 72.0,
        left: 72.0,
        right: 72.0,
        header: 36.0,
        footer: 36.0,
        gutter: 0.0,
        columns: Columns { num: 1, equal: true, space: 36.0, ..Default::default() },
        title_pg: false,
        headers: [None, None, None],
        footers: [None, None, None],
        pg_start: None,
        pg_fmt: None,
        chapter: None,
        line_numbers: None,
        v_align: crate::docx::VerticalAlignment::Top,
        page_borders: None,
        page_borders_direct: Default::default(),
        line_grid: None,
        char_grid: Default::default(),
        notes: Default::default(),
        no_endnote: false,
        text_flow: 0,
        rtl_gutter: false,
        footnote_columns: 0,
        form_protected: true,
        kept: Default::default(),
        blocks,
        change: None,
        origin: crate::docx::Origin::NONE,
    }
}

/// Definitions with no styles, numbering or theme part: the application defaults.
fn bare_definitions() -> crate::docx::definitions::Definitions {
    let env = crate::docx::definitions::Surroundings { theme: theme_fonts(None), ..Default::default() };
    crate::docx::definitions::Definitions::new(crate::docx::definitions::TypedDefs::read(None, None, None, env).0)
}

/// A paragraph with nothing authored behind its formatting: the typed properties `props` and each run's, resolved
/// by `defs`' cascade, held as effective formatting alone.
fn paragraph(defs: &crate::docx::definitions::Definitions, props: &crate::format::ParaProps, runs: &[(&str, CharProps)], id: u64) -> Paragraph {
    let p = crate::docx::para_xml::resolve(defs, props, None, None);
    let run = |own: &CharProps| {
        let r = crate::docx::run_xml::run_of(defs, &p.base, RunDirect::typed(Some(Rc::new(own.clone()))));
        Rc::new(crate::docx::RunStyle { direct: Default::default(), ..(*r).clone() })
    };
    let inlines = runs.iter().map(|(t, own)| Inline::Text((*t).into(), run(own))).collect();
    Paragraph {
        mark: crate::docx::run_xml::plain(defs, &p.base),
        style: Rc::new(p.style),
        list: None,
        inlines,
        origin: crate::docx::Origin::NONE,
        id,
        controls: Vec::new(),
        div: None,
        joined: crate::docx::no_joins(),
    }
}

/// Typed character properties setting toggles `on` and clearing `off`, at `size`.
fn chars(on: &[Toggle], off: &[Toggle], size: Option<f64>) -> CharProps {
    let mut p = CharProps { size, ..Default::default() };
    on.iter().for_each(|t| p.toggles.put(*t, true));
    off.iter().for_each(|t| p.toggles.put(*t, false));
    p
}

/// Typed paragraph properties centring the paragraph.
fn centred() -> crate::format::ParaProps {
    crate::format::ParaProps { align: Some(Jc::Center), ..Default::default() }
}

fn sourceless(paras: Vec<Paragraph>, res: &crate::docx::definitions::Definitions) -> Document {
    Document { sections: vec![section(paras.into_iter().map(Block::Para).collect())], definitions: Some(Rc::new(res.clone())), ..Default::default() }
}

fn runs(d: &Document, para: usize) -> Vec<(String, Run)> {
    let Block::Para(p) = &d.sections[0].blocks[para] else { panic!("block {para} is not a paragraph") };
    p.inlines.iter().filter_map(|i| if let Inline::Text(t, r) = i { Some((t.to_string(), r.clone())) } else { None }).collect()
}

fn glyph_lines(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with("G ") || l.starts_with("page ")).collect()
}

/// Shaping and line breaking done so far: the misses of the editor's shaping and line caches. (A test build
/// recomputes every cache hit to verify it, so timing counters would count hits too.)
fn layout_work(e: &Editor) -> (u64, u64) {
    let cache = e.layout.cache();
    (cache.shaped.counts().1, cache.lines.counts().1)
}

fn since(e: &Editor, before: (u64, u64)) -> (u64, u64) {
    let now = layout_work(e);
    (now.0 - before.0, now.1 - before.1)
}

#[test]
fn a_document_built_from_typed_properties_lays_out_and_edits_without_xml() {
    let fonts = fonts();
    let res = bare_definitions();
    let bold = chars(&[Toggle::BOLD], &[], Some(14.0));
    let id = next_para_id();
    let doc = sourceless(vec![paragraph(&res, &centred(), &[("Built without ", CharProps::default()), ("XML", bold)], id)], &res);
    let (_, run) = &runs(&doc, 0)[1];
    assert!(run.bold && run.size == 14.0 && run.direct.props().is_none(), "typed props resolve with no XML: {run:?}");

    let first = crate::layout::dump::page_text(&crate::layout::tests::layout(&doc, fonts), &doc);
    assert_eq!(glyph_lines(&first).iter().filter(|l| l.starts_with("page ")).count(), 1, "one page:\n{first}");

    // A typed edit: the second run italic at 20pt, explicitly not bold.
    let italic = chars(&[Toggle::ITALIC], &[Toggle::BOLD], Some(20.0));
    let mut edited = doc.clone();
    edited.sections[0].blocks[0] = Block::Para(paragraph(&res, &centred(), &[("Built without ", CharProps::default()), ("XML", italic)], id));
    let (_, run) = &runs(&edited, 0)[1];
    assert!(!run.bold && run.italic && run.size == 20.0, "{run:?}");
    let second = crate::layout::dump::page_text(&crate::layout::tests::layout(&edited, fonts), &edited);
    assert_ne!(glyph_lines(&first), glyph_lines(&second), "the edit moves the glyphs");

    // The editor on the sourceless document: typing, a formatting command, incremental against fresh layout, undo.
    let mut e = Editor::with_document(edited, fonts);
    assert!(e.docx().source.is_none(), "no package");
    assert!(matches!(e.execute(Command::InsertText("Typed. ".into()), fonts), Outcome::Changed(_)));
    e.execute(Command::SelectAll, fonts);
    assert!(matches!(e.execute(C::SetBold(true), fonts), Outcome::Changed(_)));
    e.complete(fonts);
    assert!(runs(e.document(), 0).iter().all(|(_, r)| r.bold), "bold everywhere");
    let incremental = crate::layout::dump::page_text(&e.snapshot(), e.document());
    let fresh = crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts), e.document());
    assert_eq!(incremental, fresh, "incremental layout equals fresh layout");
    assert!(matches!(e.execute(Command::Undo(Default::default()), fonts), Outcome::Changed(_)));
    assert!(!runs(e.document(), 0).iter().all(|(_, r)| r.bold), "undone");
}

#[test]
fn an_edit_that_changes_no_effective_value_reuses_shaping_and_lines() {
    let fonts = fonts();
    let res = bare_definitions();
    // Bold sets the complex-script twin too, so the text has both already.
    let bold = chars(&[Toggle::BOLD, Toggle::BOLD_COMPLEX], &[], None);
    let words = "The quick brown fox jumps over the lazy dog. ".repeat(40);
    // The marks are bold too, so Bold over everything changes no effective value.
    let paras = (0..6)
        .map(|_| {
            let mut p = paragraph(&res, &Default::default(), &[(words.as_str(), bold.clone())], next_para_id());
            let Inline::Text(_, r) = &p.inlines[0] else { unreachable!() };
            p.mark = r.clone();
            p
        })
        .collect();
    let mut e = Editor::with_document(sourceless(paras, &res), fonts);
    e.complete(fonts);
    e.execute(Command::SelectAll, fonts);
    e.complete(fonts);
    let (work, _) = (layout_work(&e), crate::prof::take_reuse());

    assert!(matches!(e.execute(C::SetBold(true), fonts), Outcome::Changed(_)), "an authored change records a step");
    e.complete(fonts);
    assert_eq!(since(&e, work), (0, 0), "no shaping and no line breaking");
    let [paras, _, _] = crate::prof::take_reuse();
    assert_eq!(paras[2], 0, "no paragraph laid out anew: {paras:?}");

    assert!(matches!(e.execute(C::SetItalic(true), fonts), Outcome::Changed(_)));
    e.complete(fonts);
    let (shaped, broken) = since(&e, work);
    assert!(shaped > 0 && broken > 0, "an effective change shapes and breaks again: {shaped}, {broken}");
}

// Explicit formatting equal to the inherited value

/// What carries the explicit formatting: a run, a paragraph mark or the paragraph.
#[derive(Clone, Copy, Debug)]
enum Target {
    Run,
    Mark,
    Paragraph,
}

/// A paragraph in a bold, centred, 14pt style ("Strong"), then one in a plain style. The style sets the
/// complex-script twins too, as the Bold and size commands do.
fn styled_docx() -> Vec<u8> {
    with_strong_style(
        r#"<w:p><w:pPr><w:pStyle w:val="Strong"/></w:pPr><w:r><w:t>Total</w:t></w:r></w:p><w:p><w:pPr><w:pStyle w:val="Plain"/></w:pPr><w:r><w:t>Other</w:t></w:r></w:p>"#,
    )
}

/// `body` in a package that has the "Strong" and "Plain" paragraph styles.
fn with_strong_style(body: &str) -> Vec<u8> {
    let styles = r#"<w:style w:type="paragraph" w:styleId="Strong"><w:name w:val="Strong Paragraph"/><w:basedOn w:val="Normal"/><w:pPr><w:jc w:val="center"/></w:pPr><w:rPr><w:b/><w:bCs/><w:sz w:val="28"/><w:szCs w:val="28"/></w:rPr></w:style><w:style w:type="paragraph" w:styleId="Plain"><w:name w:val="Plain Paragraph"/><w:basedOn w:val="Normal"/></w:style>"#;
    let src = crate::docx::blank::blank_docx();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(src)).expect("the blank package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let name = f.name().expect("a name").to_string();
        let mut data = String::new();
        f.read_to_string(&mut data).expect("text");
        match name.as_str() {
            "word/document.xml" => data = data.replacen("<w:p/>", body, 1),
            "word/styles.xml" => data = data.replacen("</w:styles>", &format!("{styles}</w:styles>"), 1),
            _ => {}
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("writes");
        out.write_all(data.as_bytes()).expect("writes");
    }
    out.finish().expect("writes").into_inner()
}

fn para(d: &Document, n: usize) -> &Paragraph {
    d.sections[0].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).nth(n).expect("a paragraph")
}

fn first_run(p: &Paragraph) -> &Run {
    p.inlines.iter().find_map(|i| i.run()).expect("a run")
}

/// A run's `w:rPr` as saving writes it, in a part that binds the main namespace to `w`.
fn written(r: &crate::docx::RunStyle) -> String {
    let cx = crate::docx::write::props::Cx::of_xml(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#);
    r.direct.xml(&Default::default(), &cx).map(std::borrow::Cow::into_owned).unwrap_or_default()
}

/// A paragraph's `w:pPr` as saving writes it, in a part that binds the main namespace to `w`.
fn direct(d: &crate::docx::para_props::ParaDirect) -> String {
    let cx = crate::docx::write::props::Cx::of_xml(r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#);
    d.xml(&Default::default(), &cx).map(std::borrow::Cow::into_owned).unwrap_or_default()
}

/// The target's authored XML.
fn authored(p: &Paragraph, t: Target) -> String {
    match t {
        Target::Run => written(first_run(p)),
        Target::Mark => written(&p.mark),
        Target::Paragraph => direct(&p.style.direct),
    }
}

/// Whether the target has the style's effective value (bold, or centred).
fn inherited_value(p: &Paragraph, t: Target) -> bool {
    match t {
        Target::Run => first_run(p).bold,
        Target::Mark => p.mark.bold,
        Target::Paragraph => p.style.jc == Jc::Center,
    }
}

/// Sets the style's value explicitly on the target: Bold for a run or mark, centring for a paragraph.
fn set_explicitly(t: Target) -> C {
    match t {
        Target::Run | Target::Mark => C::SetBold(true),
        Target::Paragraph => C::SetAlignment(Alignment::Center),
    }
}

fn explicit_marker(t: Target) -> &'static str {
    match t {
        Target::Run | Target::Mark => "<w:b/>",
        Target::Paragraph => r#"<w:jc w:val="center"/>"#,
    }
}

/// Takes the value out of the "Strong" style.
fn change_base(t: Target, formatting: C) -> C {
    let _ = t;
    C::ModifyStyle(StyleModification {
        id: crate::api::value::StyleId("Strong".into()),
        change: StyleChange { formatting: vec![formatting], ..Default::default() },
    })
}

fn base_without_value(t: Target) -> C {
    change_base(t, if matches!(t, Target::Paragraph) { C::SetAlignment(Alignment::Left) } else { C::SetBold(false) })
}

/// The first paragraph's text and mark.
fn select_first(e: &mut Editor) {
    let (a, b) = (ParaId(para(e.document(), 0).id), ParaId(para(e.document(), 1).id));
    e.select_between((a, Unit(0)), (b, Unit(0)), fonts());
}

fn reread(e: &Editor) -> Document {
    let bytes = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    crate::docx::read_editable(&bytes).expect("reads back").0
}

fn state(e: &Editor, t: Target) -> (String, bool) {
    let p = para(e.document(), 0);
    (authored(p, t), inherited_value(p, t))
}

/// Text inherits the style's value; the value is set explicitly; the style loses it. The explicit value holds, a
/// control paragraph without it follows the style, and undo returns each state.
fn inherited_then_explicit_then_base_change(t: Target) {
    let fonts = fonts();
    let mut e = Editor::open(&styled_docx(), fonts).expect("opens");
    e.complete(fonts);
    select_first(&mut e);
    let original = para(e.document(), 0).clone();
    assert!(inherited_value(&original, t), "{t:?} inherits the style's value");
    assert!(!authored(&original, t).contains(explicit_marker(t)), "nothing direct");
    let before = state(&e, t);
    let work = layout_work(&e);

    let out = e.execute(set_explicitly(t), fonts);
    e.complete(fonts);
    assert!(matches!(out, Outcome::Changed(_)), "a step is recorded for {t:?}: {out:?}");
    assert!(authored(para(e.document(), 0), t).contains(explicit_marker(t)), "the explicit value is in the authored state of the {t:?}");
    assert!(inherited_value(para(e.document(), 0), t), "the effective value is unchanged");
    assert_eq!(since(&e, work), (0, 0), "no shaping and no line breaking");
    assert!(authored(para(&reread(&e), 0), t).contains(explicit_marker(t)), "the save holds the explicit value");
    let explicit = state(&e, t);

    assert!(matches!(e.execute(base_without_value(t), fonts), Outcome::Changed(_)), "the style changes");
    e.complete(fonts);
    assert!(inherited_value(para(e.document(), 0), t), "the explicit value holds when the style loses it");
    assert!(authored(para(&reread(&e), 0), t).contains(explicit_marker(t)), "the save still holds the explicit value");
    let mut control = Editor::open(&styled_docx(), fonts).expect("opens");
    control.execute(base_without_value(t), fonts);
    assert!(!inherited_value(para(control.document(), 0), t), "a control paragraph follows the style");

    e.execute(Command::Undo(Default::default()), fonts);
    assert_eq!(state(&e, t), explicit, "undo returns the explicit state");
    e.execute(Command::Undo(Default::default()), fonts);
    assert_eq!(state(&e, t), before, "undo returns the inherited state");
    let back = para(e.document(), 0);
    let same = match t {
        Target::Run => Rc::ptr_eq(first_run(back), first_run(&original)),
        Target::Mark => Rc::ptr_eq(&back.mark, &original.mark),
        Target::Paragraph => Rc::ptr_eq(&back.style, &original.style),
    };
    assert!(same, "the original format object returns");
}

#[test]
fn explicit_bold_on_a_run_holds_when_its_style_loses_bold() {
    inherited_then_explicit_then_base_change(Target::Run);
}

#[test]
fn explicit_bold_on_a_paragraph_mark_holds_when_its_style_loses_bold() {
    inherited_then_explicit_then_base_change(Target::Mark);
}

#[test]
fn explicit_centring_holds_when_the_paragraph_style_loses_it() {
    inherited_then_explicit_then_base_change(Target::Paragraph);
}

// Stale formats in the layout cache

/// Sets the style's inherited 14pt size (or centring) explicitly: an authored change that layout does not see.
fn set_inherited(t: Target) -> C {
    match t {
        Target::Run | Target::Mark => C::SetFontSize(Points(14.0)),
        Target::Paragraph => C::SetAlignment(Alignment::Center),
    }
}

fn inherited_marker(t: Target) -> &'static str {
    match t {
        Target::Run | Target::Mark => r#"<w:sz w:val="28"/>"#,
        Target::Paragraph => r#"<w:jc w:val="center"/>"#,
    }
}

fn second_command(t: Target) -> C {
    match t {
        Target::Run | Target::Mark => C::SetItalic(true),
        Target::Paragraph => C::SetIndents(Indents { left: Some(Points(36.0)), ..Default::default() }),
    }
}

fn second_marker(t: Target) -> &'static str {
    match t {
        Target::Run | Target::Mark => "<w:i/>",
        Target::Paragraph => r#"w:left="720""#,
    }
}

fn holds(xml: &str, markers: &[&str]) -> bool {
    markers.iter().all(|m| xml.contains(m))
}

/// After an authored-only edit, layout keeps cached shaping that holds the format from before it. A second command,
/// a paste, a save, a change of the base and each undo must all work from the document's current authored state.
fn stale_formats_in_the_cache(t: Target) {
    let fonts = fonts();
    let mut e = Editor::open(&styled_docx(), fonts).expect("opens");
    e.complete(fonts);
    select_first(&mut e);
    e.complete(fonts);
    let saved_before = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let work = layout_work(&e);

    let out = e.execute(set_inherited(t), fonts);
    e.complete(fonts);
    assert!(matches!(out, Outcome::Changed(_)), "a step is recorded for {t:?}: {out:?}");
    assert!(authored(para(e.document(), 0), t).contains(inherited_marker(t)), "the explicit value is in the authored state of the {t:?}");
    assert_eq!(since(&e, work), (0, 0), "no shaping and no line breaking");

    select_first(&mut e);
    assert!(matches!(e.execute(second_command(t), fonts), Outcome::Changed(_)));
    e.complete(fonts);
    let both = [inherited_marker(t), second_marker(t)];
    assert!(holds(&authored(para(e.document(), 0), t), &both), "both properties: {:?}", authored(para(e.document(), 0), t));

    // Copy the first paragraph's text (and mark) to the start of the plain one.
    select_first(&mut e);
    if matches!(t, Target::Run) {
        let a = ParaId(para(e.document(), 0).id);
        e.select_range(a, Unit(0), Unit(5), fonts);
    }
    e.execute(Command::Copy, fonts);
    let b = ParaId(para(e.document(), 1).id);
    e.select_range(b, Unit(0), Unit(0), fonts);
    assert!(matches!(e.execute(Command::Paste(Default::default()), fonts), Outcome::Changed(_)), "pasted");
    e.complete(fonts);
    assert!(holds(&authored(para(e.document(), 1), t), &both), "the pasted copy keeps both: {:?}", authored(para(e.document(), 1), t));

    let back = reread(&e);
    assert!(holds(&authored(para(&back, 0), t), &both), "the saved file holds both");

    let base = match t {
        Target::Run | Target::Mark => change_base(t, C::SetFontSize(Points(20.0))),
        Target::Paragraph => change_base(t, C::SetAlignment(Alignment::Left)),
    };
    assert!(matches!(e.execute(base, fonts), Outcome::Changed(_)));
    e.complete(fonts);
    let p = para(e.document(), 0);
    let kept = match t {
        Target::Run => first_run(p).size == 14.0,
        Target::Mark => p.mark.size == 14.0,
        Target::Paragraph => p.style.jc == Jc::Center,
    };
    assert!(kept, "the explicit value holds when the base changes");

    // Undo the base change, the paste, the second command and the explicit value, saving after each.
    for (n, expect) in [(1, &both[..]), (2, &both[..]), (3, &both[..1])] {
        e.execute(Command::Undo(Default::default()), fonts);
        assert!(holds(&authored(para(e.document(), 0), t), expect), "undo {n}: {:?}", authored(para(e.document(), 0), t));
        assert!(holds(&authored(para(&reread(&e), 0), t), expect), "undo {n}, saved");
    }
    assert!(!authored(para(e.document(), 0), t).contains(second_marker(t)), "the second command is undone");
    e.execute(Command::Undo(Default::default()), fonts);
    assert!(!authored(para(e.document(), 0), t).contains(inherited_marker(t)), "the explicit value is undone");
    assert!(crate::docx::write::save(e.document(), e.docx()).expect("saves") == saved_before, "the saved bytes equal those before the edits");
}

#[test]
fn a_run_edit_reads_the_documents_format_not_the_cached_one() {
    stale_formats_in_the_cache(Target::Run);
}

#[test]
fn a_mark_edit_reads_the_documents_format_not_the_cached_one() {
    stale_formats_in_the_cache(Target::Mark);
}

#[test]
fn a_paragraph_edit_reads_the_documents_format_not_the_cached_one() {
    stale_formats_in_the_cache(Target::Paragraph);
}

// Joining text into one run

/// "te" bold directly and "h" bold through its paragraph style: typing a space corrects "teh" to "the", and each
/// character keeps the authored formatting of the one it replaces, though all three look the same.
#[test]
fn an_autocorrection_keeps_each_characters_authored_formatting() {
    use crate::editing::autocorrect::{AutoCorrect, Trigger};
    let body = r#"<w:p><w:pPr><w:pStyle w:val="Strong"/></w:pPr><w:r><w:rPr><w:b/><w:bCs/></w:rPr><w:t>te</w:t></w:r><w:r><w:t>h</w:t></w:r></w:p>"#;
    let mut e = Editor::open(&with_strong_style(body), fonts()).expect("opens");
    let p = ParaId(para(e.document(), 0).id);
    e.select_range(p, Unit(3), Unit(3), fonts());
    e.execute(Command::InsertText(" ".into()), fonts());
    assert!(
        matches!(e.auto_correct(&AutoCorrect { sentence_capitals: false, ..AutoCorrect::default() }, Trigger::Typed, fonts()), Outcome::Changed(_)),
        "corrected"
    );
    let runs: Vec<(String, String)> = para(e.document(), 0)
        .inlines
        .iter()
        .filter_map(|i| if let Inline::Text(t, r) = i { Some((t.to_string(), written(r))) } else { None })
        .collect();
    assert_eq!(runs.iter().map(|r| r.0.as_str()).collect::<String>(), "the ");
    let last_e = runs.iter().find(|(t, _)| t.contains('e')).expect("the e");
    assert!(!last_e.1.contains("<w:b/>"), "the e takes the plain h's formatting, not the direct bold: {runs:?}");
}

// A package generated from the model alone

/// A paragraph's content, as the editor holds it.
enum Piece {
    Text(&'static str),
    Tab,
    Break(BreakKind),
}

/// A paragraph in paragraph style `style` whose runs carry typed authored properties alone, resolved over its base.
fn typed(res: &crate::docx::definitions::Definitions, style: Option<&str>, pieces: Vec<(Piece, CharProps)>) -> Paragraph {
    typed_para(res, crate::format::ParaProps { style: style.map(Into::into), ..Default::default() }, pieces)
}

/// A paragraph with typed authored properties `props` whose runs carry typed authored properties alone.
fn typed_para(res: &crate::docx::definitions::Definitions, props: crate::format::ParaProps, pieces: Vec<(Piece, CharProps)>) -> Paragraph {
    let p = crate::docx::para_xml::with(res, crate::docx::para_props::ParaDirect::typed(Rc::new(props)), None, None);
    let run = |props: CharProps| {
        let own = (props != CharProps::default()).then(|| Rc::new(props));
        crate::docx::run_xml::run_of(res, &p.base, RunDirect::typed(own))
    };
    let inlines = pieces
        .into_iter()
        .map(|(piece, props)| match piece {
            Piece::Text(t) => Inline::Text(t.into(), run(props)),
            Piece::Tab => Inline::Tab(run(props)),
            Piece::Break(k) => Inline::Break(k, run(props)),
        })
        .collect();
    Paragraph {
        mark: crate::docx::run_xml::plain(res, &p.base),
        style: Rc::new(p.style),
        list: None,
        inlines,
        origin: crate::docx::Origin::NONE,
        id: next_para_id(),
        controls: Vec::new(),
        div: None,
        joined: crate::docx::no_joins(),
    }
}

fn on(t: Toggle) -> CharProps {
    let mut p = CharProps::default();
    p.toggles.put(t, true);
    p
}

/// A list definition: decimal numbers at its first level.
const NUMBERING: &str = r#"<w:numbering xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:abstractNum w:abstractNumId="0"><w:lvl w:ilvl="0"><w:start w:val="1"/><w:numFmt w:val="decimal"/><w:lvlText w:val="%1."/><w:lvlJc w:val="left"/><w:pPr><w:ind w:left="720" w:hanging="360"/></w:pPr></w:lvl></w:abstractNum><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num></w:numbering>"#;

/// Styled text built from typed properties, in a new document's styles (with "Strong"), a list definition and
/// settings: bold, italic, a size, an RGB colour, a theme colour and a theme font, tabs, a line break and a page break,
/// direct paragraph formatting of every kind the paragraph commands set, and two list items.
fn built() -> Document {
    use crate::document::format::{Leader, LineRule, ShadingPattern, TabKind};
    use crate::document::line::BorderStyle;
    use crate::document::paragraph::ListId;
    use crate::format::{ListChoice, ParaBorders, ParaFlag, ParaProps as Typed, Shading, TabStop, TextBorder};
    let new = crate::docx::read(&with_strong_style("<w:p/>")).expect("reads");
    let mut res = (**new.definitions.as_ref().expect("styles")).clone();
    res.set_numbering_part(NUMBERING);
    let res = Rc::new(res);
    let mut flags = crate::format::ParaFlags::default();
    flags.put(ParaFlag::KEEP_NEXT, true);
    flags.put(ParaFlag::WIDOW_CONTROL, false);
    let line = TextBorder { style: BorderStyle::Single, width: 0.5, space: 1.0, shadow: false, color: Some(Color::Auto) };
    let formatted = Typed {
        align: Some(crate::document::format::Jc::Right),
        indent_left: Some(36.0),
        indent_right: Some(18.0),
        indent_first: Some(-18.0),
        space_before: Some(6.0),
        space_after: Some(12.0),
        line: Some(360.0),
        line_rule: Some(LineRule::Auto),
        flags,
        tabs: vec![TabStop { pos: 144.0, kind: TabKind::Center, leader: Leader::Dot }],
        borders: ParaBorders { bottom: Some(line), ..ParaBorders::default() },
        shading: Some(Shading { pattern: ShadingPattern::Clear, color: Some(Color::Auto), fill: Some(Color::Rgb(0xEE_EEEE)) }),
        outline_level: Some(1),
        ..Typed::default()
    };
    let item = |text| {
        let props = Typed { list: Some(ListChoice::In(ListId(1))), list_level: Some(0), ..Typed::default() };
        typed_para(&res, props, vec![(Piece::Text(text), CharProps::default())])
    };
    let accent = Color::Theme(ThemeColourRef { slot: SchemeSlot::Accent(1), tint: None, shade: None });
    let heading = FontRef::Theme { face: ThemeFace::Major, script: ScriptClass::Latin };
    let paras = vec![
        typed(&res, Some("Strong"), vec![(Piece::Text("A styled heading"), CharProps::default())]),
        typed(
            &res,
            None,
            vec![
                (Piece::Text("Bold"), on(Toggle::BOLD)),
                (Piece::Tab, CharProps::default()),
                (Piece::Text("italic at 16pt"), CharProps { size: Some(16.0), ..on(Toggle::ITALIC) }),
                (Piece::Break(BreakKind::Line), CharProps::default()),
                (Piece::Text("in red, "), CharProps { color: Some(Color::Rgb(0xC0_0000)), ..Default::default() }),
                (Piece::Text("in the accent colour"), CharProps { color: Some(accent), ..Default::default() }),
                (Piece::Tab, CharProps::default()),
                (
                    Piece::Text("in the heading font"),
                    CharProps { fonts: ScriptFonts { latin: Some(heading), ..Default::default() }, ..Default::default() },
                ),
                (Piece::Break(BreakKind::Page), CharProps::default()),
                (Piece::Text("After the page break"), CharProps::default()),
            ],
        ),
        typed_para(&res, formatted, vec![(Piece::Text("Formatted"), CharProps::default()), (Piece::Tab, CharProps::default())]),
        item("First item"),
        item("Second item"),
    ];
    Document {
        sections: vec![section(paras.into_iter().map(Block::Para).collect())],
        definitions: Some(res),
        settings: new.settings,
        ..Default::default()
    }
}

/// An editor on `doc` with its list labels derived, as reading derives them.
fn labelled(mut doc: Document, fonts: &crate::font::Fonts) -> Editor {
    let labels = Editor::with_document(doc.clone(), fonts).labels_changed(|_| true);
    for b in &mut doc.sections[0].blocks {
        if let Block::Para(p) = b
            && let Some((_, label)) = labels.iter().find(|(id, _)| id.0 == p.id)
        {
            p.list = label.clone();
        }
    }
    Editor::with_document(doc, fonts)
}

/// The document dump, then every laid-out page.
fn dump(e: &mut Editor) -> String {
    let v = crate::editing::inspect::inspect(e, "dump", true);
    let pages = crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts()), e.document());
    format!("{}\n{pages}", serde_json::to_string_pretty(&v["dump"]).expect("a dump"))
}

/// Generates `e`'s document, reads it back and compares the dumps, and each run's authored properties (but what the
/// reader keeps of the written form, such as a theme colour's RGB value) and resolved formatting, which show what the
/// dumps don't (theme colours and fonts). The runs read back.
fn reads_back_as_built(e: &mut Editor) -> Vec<Run> {
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(e), dump(&mut back));
    let runs = |d: &Document| -> Vec<Run> {
        let paras = d.sections[0].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None });
        paras.flat_map(|p| p.inlines.iter().filter_map(Inline::run).chain([&p.mark]).cloned()).collect()
    };
    let authored = |r: &Run| r.direct.props().map(|p| CharProps { foreign: None, ..(**p).clone() });
    let (built, read) = (runs(e.document()), runs(back.document()));
    assert_eq!(built.len(), read.len(), "as many runs");
    for (a, b) in built.iter().zip(&read) {
        assert!(authored(a) == authored(b) && a.layout_eq(b), "{a:?}\nreads back as\n{b:?}");
    }
    let paras = |d: &Document| -> Vec<Paragraph> {
        d.sections[0].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p.clone()) } else { None }).collect()
    };
    let (built, back) = (paras(e.document()), paras(back.document()));
    assert_eq!(built.len(), back.len(), "as many paragraphs");
    for (a, b) in built.iter().zip(&back) {
        let mut own = (**a.style.direct.get()).clone();
        if own.style.is_none() {
            own.style = a.style.style_id.as_deref().filter(|id| *id != "Normal").map(Into::into);
        }
        let read = crate::format::ParaProps { foreign: None, ..(**b.style.direct.get()).clone() };
        assert!(own == read && a.style.layout_eq(&b.style), "{:?}\nreads back as\n{:?}", a.style, b.style);
        assert_eq!(a.list.as_ref().map(|l| &l.text), b.list.as_ref().map(|l| &l.text), "the list label");
    }
    read
}

/// The built document, generated: the schema check validates it.
pub(crate) fn generated_package() -> Vec<u8> {
    crate::docx::write::generate(&built()).expect("generates")
}

#[test]
fn a_document_built_from_typed_properties_generates_a_package_that_reads_back_the_same() {
    let fonts = fonts();
    let doc = built();
    let mut e = labelled(doc, fonts);
    assert!(e.docx().source.is_none(), "no package");
    e.complete(fonts);
    let read = reads_back_as_built(&mut e);
    assert!(read.iter().any(|r| r.color_theme.is_some()) && read.iter().any(|r| r.font_theme.is_some()), "a theme colour and a theme font");

    let p = ParaId(para(e.document(), 1).id);
    e.select_range(p, Unit(2), Unit(8), fonts);
    assert!(matches!(e.execute(C::SetUnderline(crate::api::value::UnderlineStyle::Single), fonts), Outcome::Changed(_)));
    e.complete(fonts);
    assert!(para(e.document(), 1).inlines.iter().filter_map(Inline::run).any(|r| r.underline.is_some()), "underlined");
    reads_back_as_built(&mut e);
}

/// A paragraph command on a paragraph built from typed properties, through the editor: what it doesn't set stays,
/// with no XML behind any of it, and the generated package holds both.
#[test]
fn typed_paragraph_formatting_with_no_xml_survives_a_paragraph_command() {
    let fonts = fonts();
    let res = built().definitions.expect("styles");
    let indented = crate::format::ParaProps { indent_left: Some(36.0), ..Default::default() };
    let p = typed_para(&res, indented, vec![(Piece::Text("Indented"), CharProps::default())]);
    let doc = Document { sections: vec![section(vec![Block::Para(p)])], ..built() };
    let mut e = labelled(doc, fonts);
    e.complete(fonts);
    let id = ParaId(para(e.document(), 0).id);
    e.select_range(id, Unit(0), Unit(3), fonts);
    assert!(matches!(e.execute(C::SetAlignment(Alignment::Center), fonts), Outcome::Changed(_)), "centred");
    let p = para(e.document(), 0);
    assert_eq!((p.style.ind_left, p.style.jc), (36.0, Jc::Center), "both show");
    let own = p.style.direct.get();
    assert_eq!((own.indent_left, own.align), (Some(36.0), Some(Jc::Center)), "both are authored");
    reads_back_as_built(&mut e);
}

/// The first table in `d`'s body.
fn first_table(d: &Document) -> &crate::docx::Table {
    d.sections[0].blocks.iter().find_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).expect("a table")
}

/// A table's fields as laid out: every one but the identity of what it was read from and of its paragraphs.
fn bare(t: &crate::docx::Table) -> crate::docx::Table {
    use crate::docx::{Cell, Row, Table};
    let rows = t.rows.iter().map(|r| Row {
        origin: crate::docx::Origin::NONE,
        cells: r.cells.iter().map(|c| Cell { blocks: Vec::new(), ..c.clone() }).collect(),
        ..r.clone()
    });
    Table { origin: crate::docx::Origin::NONE, id: 0, rows: rows.collect(), ..t.clone() }
}

/// A table built through the table commands, with no XML behind it (a header row, row heights, cell widths and a
/// merged cell, cell borders and shading, the table's width, indent and cell margins, a row's exceptions), on a page
/// set up through the page commands (landscape, margins, columns, page borders, line numbers): the generated package
/// reads back with the same tables, page and layout.
#[test]
fn a_built_table_and_page_setup_generate_a_package_that_reads_back_the_same() {
    use serde_json::json;
    let fonts = fonts();
    let mut doc = built();
    // The line numbers' run, as reading derives it
    doc.line_number_run = doc.definitions.as_deref().map(crate::docx::line_number_run);
    let mut e = labelled(doc, fonts);
    e.complete(fonts);
    let run = |e: &mut Editor, v: serde_json::Value| {
        let c: Command = serde_json::from_value(v.clone()).expect("a command");
        assert!(matches!(e.execute(c, fonts), Outcome::Changed(_)), "{v}");
    };
    let last = para(e.document(), 4);
    let (id, end) = (ParaId(last.id), Unit(last.inlines.iter().map(|i| i.units()).sum::<usize>() as u32));
    e.select_range(id, end, end, fonts);
    run(&mut e, json!({ "type": "insertTable", "rows": 3, "columns": 3 }));
    let cell_para = |e: &Editor, r: usize, c: usize| {
        let Block::Para(p) = &first_table(e.document()).rows[r].cells[c].blocks[0] else { panic!("a paragraph") };
        ParaId(p.id)
    };
    let at = |e: &mut Editor, r: usize, c: usize| {
        let p = cell_para(e, r, c);
        e.select_range(p, Unit(0), Unit(0), fonts);
    };
    at(&mut e, 0, 0);
    run(&mut e, json!({ "type": "insertText", "value": "Head" }));
    run(&mut e, json!({ "type": "setHeaderRow", "value": true }));
    run(&mut e, json!({ "type": "setRowHeight", "value": { "height": 30.0, "rule": "exact" } }));
    run(&mut e, json!({ "type": "setCellShading", "value": { "rgb": "#DDEBF7" } }));
    run(&mut e, json!({ "type": "setCellBorders", "edges": "outside", "border": { "color": "auto", "style": "double", "width": 1.5 } }));
    run(&mut e, json!({ "type": "setCellProperties", "width": { "kind": "points", "value": 120.0 } }));
    run(&mut e, json!({ "type": "setTableWidth", "kind": "points", "value": 400.0 }));
    run(&mut e, json!({ "type": "setTableIndent", "value": 18.0 }));
    run(&mut e, json!({ "type": "setTableCellMargins", "left": 6.0, "right": 6.0 }));
    at(&mut e, 2, 0);
    run(&mut e, json!({ "type": "setRowProperties", "exceptions": { "alignment": "center", "cellSpacing": 1.5 } }));
    let (a, b) = (cell_para(&e, 1, 0), cell_para(&e, 1, 1));
    e.select_between((a, Unit(0)), (b, Unit(0)), fonts);
    run(&mut e, json!({ "type": "mergeCells" }));
    run(&mut e, json!({ "type": "setOrientation", "value": "landscape" }));
    run(&mut e, json!({ "type": "setMargins", "top": 54.0, "bottom": 54.0, "left": 63.0, "right": 63.0 }));
    run(&mut e, json!({ "type": "setColumns", "count": 2, "spacing": 24.0 }));
    run(&mut e, json!({ "type": "setPageBorders", "top": { "color": { "rgb": "#7030A0" }, "space": 24.0, "style": "single", "width": 0.75 } }));
    run(&mut e, json!({ "type": "setLineNumbering", "value": { "countBy": 5, "start": 1 } }));
    e.complete(fonts);
    let t = first_table(e.document());
    assert!(t.rows[0].header && t.rows[0].height.is_some() && t.rows[1].cells.len() == 2 && t.rows[2].cell_spacing.is_some(), "{t:?}");
    let s = &e.document().sections[0];
    assert!(s.page_w > s.page_h && s.columns.num == 2 && s.page_borders.is_some() && s.line_numbers.is_some(), "{:?}", s.page());

    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut again = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut again), "the same document, laid out alike");
    let back = again.document();
    assert_eq!(bare(first_table(back)), bare(first_table(e.document())), "the table reads back");
    let (was, now) = (&e.document().sections[0], &back.sections[0]);
    // The page borders by their typed value: what is read back holds the element written too
    assert!(now.page().authored_eq(&was.page()), "the page reads back: {:?}, {:?}", now.page(), was.page());
    assert_eq!((now.line_grid, now.rtl_gutter), (was.line_grid, was.rtl_gutter));
}

#[test]
fn generating_names_what_it_cannot_write() {
    let unsupported = |d: &Document| crate::docx::write::generate(d).expect_err("not generated");
    // A line grid off the twentieths of a point a `w:docGrid` holds
    let mut doc = built();
    doc.sections[0].line_grid = Some(1000);
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("a line grid"));
    // A tracked row, which is written
    let table = r#"<w:tbl><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:trPr><w:ins w:id="1" w:author="A"/></w:trPr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    crate::docx::write::generate(&crate::docx::read(&with_strong_style(table)).expect("reads")).expect("a tracked row generates");

    // A header whose part didn't load, written empty
    let mut doc = built();
    doc.sections[0].headers[0] = Some(crate::docx::HeaderFooterId::next());
    let (_, dropped) = crate::docx::write::generate_reporting(&doc).expect("generates the header empty");
    assert_eq!(dropped.len(), 1, "reported: {dropped:?}");

    // Art page borders name their pictures by relationship, which the model holds no image for: left out
    let mut doc = built();
    let (w, r) = (crate::docx::xml::W, crate::docx::xml::R);
    let art = format!(r#"<w:pgBorders xmlns:w="{w}" xmlns:r="{r}"><w:top w:val="apples" w:sz="20" w:space="24" r:id="rId9"/></w:pgBorders>"#);
    let art = roxmltree::Document::parse(&art).expect("parses");
    let borders = Rc::new(crate::docx::page_borders::parse(art.root_element()));
    doc.sections[0].page_borders_direct = crate::docx::page_borders::PageBordersDirect::typed(Some(borders.clone()));
    doc.sections[0].page_borders = Some(Rc::new(crate::docx::page_borders::effective(art.root_element(), &Default::default(), true, true)));
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates without the picture")).expect("reads back");
    let top = |b: &crate::format::PageBorderProps| b.top;
    let read = back.sections[0].page_borders_direct.get().clone().expect("page borders");
    assert_eq!(top(&read), top(&borders), "the border's art");
    assert!(read.foreign.as_ref().is_none_or(|f| f.attributes.iter().all(|a| &*a.name.ns != r)), "no relationship: {read:?}");
    // A relationship named inside a kept child, declared there
    let mut doc = built();
    let mc = crate::docx::xml::MC;
    let art = format!(
        r#"<w:pgBorders xmlns:w="{w}"><w:top w:val="single" w:sz="4" w:space="24"/><mc:AlternateContent xmlns:mc="{mc}"><mc:Fallback><x:art xmlns:x="urn:x" xmlns:r="{r}" r:id="rId9"/></mc:Fallback></mc:AlternateContent></w:pgBorders>"#
    );
    let art = roxmltree::Document::parse(&art).expect("parses");
    let borders = Rc::new(crate::docx::page_borders::parse(art.root_element()));
    assert!(borders.foreign.as_ref().is_some_and(|f| !f.children.is_empty()), "kept: {borders:?}");
    doc.sections[0].page_borders_direct = crate::docx::page_borders::PageBordersDirect::typed(Some(borders));
    doc.sections[0].page_borders = Some(Rc::new(crate::docx::page_borders::effective(art.root_element(), &Default::default(), true, true)));
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates without the picture")).expect("reads back");
    let read = back.sections[0].page_borders_direct.get().clone().expect("page borders");
    assert!(read.foreign.as_ref().is_none_or(|f| f.children.is_empty()), "the kept child left out: {read:?}");

    // A content control of no kind, which no read control is (a custom XML element is one)
    let mut doc = built();
    doc.controls.insert(crate::docx::ControlId::next(), crate::docx::Control::new(Default::default()));
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("a content control of no kind"));

    // A note separator of a kind no notes have, which reading never makes
    let mut doc = built();
    doc.separators.insert("footnote:other".into(), Vec::new());
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("a note separator of another kind"));

    // A picture bullet whose picture names more of its package than its image
    let mut doc = built();
    let mut res = (**doc.definitions.as_ref().expect("styles")).clone();
    let xml =
        crate::docx::list_xml::new_picture_xml(0, "rId99", &res.typed().numbering.cx()).replace(r#"o:title="""#, r#"o:title="" r:pict="rId98""#);
    res.add_picture(0, xml, "rId99".into(), crate::docx::ResourceId(0));
    doc.definitions = Some(Rc::new(res));
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("a picture bullet naming more of its package"));

    // An authored list the numbering doesn't define; no list over a style's is written
    let res = built().definitions.expect("styles");
    let in_list = |list| {
        let props = crate::format::ParaProps { list: Some(list), list_level: Some(0), ..Default::default() };
        typed_para(&res, props, vec![(Piece::Text("item"), CharProps::default())])
    };
    let undefined = in_list(crate::format::ListChoice::In(crate::document::paragraph::ListId(7)));
    let doc = Document { sections: vec![section(vec![Block::Para(undefined)])], ..built() };
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("a list without its definition"));
    let none = Document { sections: vec![section(vec![Block::Para(in_list(crate::format::ListChoice::None))])], ..built() };
    crate::docx::write::generate(&none).expect("no list generates");

    // A chart, its data in a part of its own, which the model holds nothing for: left out
    let chart = r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing"><wp:extent cx="914400" cy="914400"/><wp:docPr id="1" name="Chart"/><a:graphic xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId9"/></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#;
    let doc = crate::docx::read(&with_strong_style(chart)).expect("reads");
    let (_, dropped) = crate::docx::write::generate_reporting(&doc).expect("generates without the chart's data");
    assert!(dropped.len() == 1 && dropped[0].1.starts_with("c:chart"), "reported: {dropped:?}");
    // A text path, which only VML says, without the markup reading keeps
    let mut art = crate::docx::read(&with_strong_style(&word_art_body())).expect("reads");
    for b in &mut art.sections[0].blocks {
        if let Block::Para(p) = b {
            p.inlines.iter_mut().for_each(|i| {
                if let Inline::Picture(pic, _) = i {
                    pic.markup = None
                }
            });
        }
    }
    assert_eq!(unsupported(&art), GenerateError::Unsupported("WordArt"));

    // A paragraph a hidden mark joined onto another ending past the text, which no edit leaves
    let mut joined = fixture("layout/spec-vanish-c12.docx").document().clone();
    let Some(Block::Para(p)) = joined.sections[0].blocks.iter_mut().find(|b| matches!(b, Block::Para(p) if !p.joined.is_empty())) else {
        panic!("a joined paragraph")
    };
    p.joined = p.joined.iter().map(|j| crate::docx::JoinedPart { end: 100_000, ..j.clone() }).collect();
    assert_eq!(unsupported(&joined), GenerateError::Unsupported("a joined paragraph's part ending past its text"));

    // Formatting with nothing authored behind it: a centred paragraph, a bold run.
    let res = doc.definitions.clone().expect("styles");
    let centred = paragraph(&res, &centred(), &[("centred", CharProps::default())], next_para_id());
    let doc = Document { sections: vec![section(vec![Block::Para(centred)])], ..built() };
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("paragraph formatting that is not its own"));
    let bold = paragraph(&res, &Default::default(), &[("bold", chars(&[Toggle::BOLD], &[], None))], next_para_id());
    let doc = Document { sections: vec![section(vec![Block::Para(bold)])], ..built() };
    assert_eq!(unsupported(&doc), GenerateError::Unsupported("character formatting that is not its own"));
}

/// A literal object replacement character is text, written as such.
#[test]
fn an_object_replacement_character_in_text_is_generated() {
    let res = built().definitions.expect("styles");
    let p = typed(&res, None, vec![(Piece::Text("a\u{FFFC}b"), CharProps::default())]);
    let doc = Document { sections: vec![section(vec![Block::Para(p)])], ..built() };
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates")).expect("reads back");
    assert_eq!(runs(&back, 0).into_iter().map(|(t, _)| t).collect::<String>(), "a\u{FFFC}b");
}

#[test]
fn a_document_with_no_styles_generates_the_application_defaults() {
    let fonts = fonts();
    let new = built();
    let mut res = bare_definitions();
    res.set_rules(new.definitions.as_ref().expect("styles").cascade().rules);
    let mut doc = sourceless(vec![typed(&res, None, vec![(Piece::Text("Bold at the defaults"), on(Toggle::BOLD))])], &res);
    doc.settings = new.settings;
    let mut e = Editor::with_document(doc, fonts);
    e.complete(fonts);
    reads_back_as_built(&mut e);
}

// Sections

/// `v` as a command on `e`, which changes the document.
fn run_json(e: &mut Editor, v: serde_json::Value) {
    let c: Command = serde_json::from_value(v.clone()).expect("a command");
    assert!(matches!(e.execute(c, fonts()), Outcome::Changed(_)), "{v}");
}

/// A caret at the end of paragraph `p`.
fn at_end(e: &mut Editor, p: &Paragraph) {
    let end = Unit(p.inlines.iter().map(|i| i.units()).sum::<usize>() as u32);
    e.select_range(ParaId(p.id), end, end, fonts());
}

/// The built document in three sections, through section breaks and the section and page commands: the second
/// landscape, with its own margins, header and footer distances, two columns, a page border, line numbers and
/// vertical text; the third starting on an odd page, portrait again, centred on the page, without line numbers.
fn sectioned() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut doc = built();
    // The line numbers' run, as reading derives it
    doc.line_number_run = doc.definitions.as_deref().map(crate::docx::line_number_run);
    let mut e = labelled(doc, fonts);
    e.complete(fonts);
    let first = para(e.document(), 0).clone();
    at_end(&mut e, &first);
    run_json(&mut e, json!({ "type": "insertSectionBreak", "value": "nextPage" }));
    run_json(&mut e, json!({ "type": "setOrientation", "value": "landscape" }));
    run_json(&mut e, json!({ "type": "setMargins", "top": 54.0, "bottom": 54.0, "left": 63.0, "right": 63.0 }));
    run_json(&mut e, json!({ "type": "setHeaderFooterDistance", "header": 24.0, "footer": 30.0 }));
    run_json(&mut e, json!({ "type": "setColumns", "count": 2, "spacing": 24.0 }));
    run_json(&mut e, json!({ "type": "setPageBorders", "top": { "color": { "rgb": "#7030A0" }, "space": 24.0, "style": "single", "width": 0.75 } }));
    run_json(&mut e, json!({ "type": "setLineNumbering", "value": { "countBy": 5, "start": 1 } }));
    run_json(&mut e, json!({ "type": "setSectionTextDirection", "value": "tbRl" }));
    let formatted = e.document().sections[1].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p.clone()) } else { None }).nth(2);
    at_end(&mut e, &formatted.expect("the formatted paragraph"));
    run_json(&mut e, json!({ "type": "insertSectionBreak", "value": "continuous" }));
    run_json(&mut e, json!({ "type": "setSectionBreakType", "value": "oddPage" }));
    run_json(&mut e, json!({ "type": "setOrientation", "value": "portrait" }));
    run_json(&mut e, json!({ "type": "setSectionTextDirection", "value": "lrTb" }));
    run_json(&mut e, json!({ "type": "setLineNumbering", "value": null }));
    run_json(&mut e, json!({ "type": "setPageVerticalAlignment", "value": "center" }));
    e.complete(fonts);
    e
}

/// The sectioned document, generated: the schema check validates it.
pub(crate) fn generated_sections_package() -> Vec<u8> {
    crate::docx::write::generate(sectioned().document()).expect("generates")
}

#[test]
fn a_built_document_with_sections_generates_a_package_that_reads_back_the_same() {
    let mut e = sectioned();
    let s = &e.document().sections;
    assert_eq!(s.len(), 3, "three sections");
    assert!(s[1].page_w > s[1].page_h && s[1].columns.num == 2 && s[1].page_borders.is_some() && s[1].line_numbers.is_some(), "{:?}", s[1].page());
    assert!(s[1].text_flow != 0 && s[1].header != s[0].header && s[1].footer != s[0].footer, "{:?}", s[1].page());
    assert!(s[2].break_kind == SectionBreak::OddPage && s[2].page_w < s[2].page_h && s[2].line_numbers.is_none(), "{:?}", s[2].page());

    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut again = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut again), "the same document, laid out alike");
    let (was, now) = (&e.document().sections, &again.document().sections);
    assert_eq!(was.len(), now.len(), "as many sections");
    for (a, b) in was.iter().zip(now) {
        // The page borders by their typed value: what is read back holds the element written too
        assert!(b.page().authored_eq(&a.page()), "the page reads back: {:?}, {:?}", b.page(), a.page());
        assert_eq!((b.line_grid, b.rtl_gutter), (a.line_grid, a.rtl_gutter));
    }
}

// Headers and footers

/// The built document in two sections with headers and footers made through the header and footer commands: the
/// first section's header, footer (with an indented table), first-page header and even-page header, with a different first page
/// and different odd and even pages; the second section with its own copy of the header and the first's footer
/// (Link to Previous).
fn with_headers() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    let formatted = para(e.document(), 2).clone();
    at_end(&mut e, &formatted);
    run_json(&mut e, json!({ "type": "insertSectionBreak", "value": "nextPage" }));
    let page = |e: &mut Editor, p: usize| {
        let p = para(e.document(), p).clone();
        at_end(e, &p);
    };
    let story = |e: &mut Editor, open: &str, text: &str| {
        run_json(e, json!({ "type": open }));
        run_json(e, json!({ "type": "insertText", "value": text }));
    };
    // In the order reading numbers them, by part name: the footer, then the headers
    page(&mut e, 0);
    story(&mut e, "editFooter", "The footer");
    run_json(&mut e, json!({ "type": "insertTable", "rows": 1, "columns": 2 }));
    e.execute(C::CloseHeaderFooter, fonts);
    page(&mut e, 0);
    story(&mut e, "editHeader", "The header");
    e.execute(C::CloseHeaderFooter, fonts);
    page(&mut e, 0);
    run_json(&mut e, json!({ "type": "setDifferentFirstPage", "value": true }));
    e.complete(fonts);
    story(&mut e, "editHeader", "The first page's header");
    e.execute(C::CloseHeaderFooter, fonts);
    run_json(&mut e, json!({ "type": "setDifferentOddEvenPages", "value": true }));
    e.complete(fonts);
    page(&mut e, 1);
    story(&mut e, "editHeader", "The even pages' header");
    e.execute(C::CloseHeaderFooter, fonts);
    let second = e.document().sections[1].blocks.iter().find_map(|b| if let Block::Para(p) = b { Some(p.clone()) } else { None });
    at_end(&mut e, &second.expect("a paragraph"));
    run_json(&mut e, json!({ "type": "setHeaderFooterLinked", "kind": "header", "pages": "default", "linked": false }));
    e.complete(fonts);
    e
}

/// The headers and footers document, generated: the schema check validates it.
pub(crate) fn generated_headers_package() -> Vec<u8> {
    crate::docx::write::generate(with_headers().document()).expect("generates")
}

/// Each section's headers, then footers, by kind, as the story each shows in the order they are first shown.
fn shown_stories(e: &mut Editor) -> Vec<Option<usize>> {
    let mut order = Vec::new();
    let d = e.document();
    d.sections
        .iter()
        .flat_map(|s| s.headers.iter().chain(&s.footers))
        .map(|r| {
            r.map(|id| {
                order.iter().position(|o| *o == id).unwrap_or_else(|| {
                    order.push(id);
                    order.len() - 1
                })
            })
        })
        .collect()
}

#[test]
fn built_headers_and_footers_generate_a_package_that_reads_back_the_same() {
    let mut e = with_headers();
    let d = e.document();
    let (a, b) = (&d.sections[0], &d.sections[1]);
    assert!(a.headers.iter().all(Option::is_some) && a.footers[0].is_some() && a.title_pg && d.settings.even_and_odd, "{:?}", a.page());
    assert!(b.headers[0].is_some() && b.headers[0] != a.headers[0] && b.footers[0].is_none(), "{:?}", b.page());
    let footer = &d.stories[&a.footers[0].expect("a footer")];
    assert!(footer.iter().any(|b| matches!(b, Block::Table(_))), "{footer:?}");

    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut again = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut again), "the same document, laid out alike");
    assert_eq!(shown_stories(&mut e), shown_stories(&mut again), "each section shows the same stories");
    assert!(again.document().settings.even_and_odd && again.document().sections[0].title_pg);
    let dumped = dump(&mut again);
    for t in ["The header", "The footer", "The first page's header", "The even pages' header"] {
        assert!(dumped.contains(t), "{t} in the dump");
    }

    // One footer shown by both sections
    let mut doc = e.document().clone();
    doc.sections[1].footers[0] = doc.sections[0].footers[0];
    let mut shared = Editor::with_document(doc, fonts());
    shared.complete(fonts());
    let bytes = crate::docx::write::generate(shared.document()).expect("generates");
    let mut again = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut shared), dump(&mut again), "the same document, laid out alike");
    let shows = shown_stories(&mut again);
    assert_eq!(shown_stories(&mut shared), shows, "a shared footer reads back shared");
    assert_eq!(shows[3], shows[9], "both sections' default footer");
}

// Notes

/// A separator story: one paragraph holding its line, with no spacing, as Word sets its own.
fn separator_story(res: &crate::docx::definitions::Definitions, continuation: bool, full: bool) -> Vec<Block> {
    use crate::document::format::LineRule;
    let props = crate::format::ParaProps {
        space_before: Some(0.0),
        space_after: Some(0.0),
        line: Some(240.0),
        line_rule: Some(LineRule::Auto),
        ..Default::default()
    };
    let mut p = typed_para(res, props, Vec::new());
    p.inlines.push(Inline::Separator { continuation, full, run: p.mark.clone() });
    vec![Block::Para(p)]
}

/// The built document with separator stories (as a document read with notes has them), footnotes and an endnote
/// inserted through the editor (the second footnote's reference before the first's), their properties set through
/// the note commands and the footnotes' continuation notice through the separator command.
fn noted(fonts: &crate::font::Fonts) -> Editor {
    use crate::docx::{NoteKind, NoteSeparator};
    use serde_json::json;
    let mut doc = built();
    let res = doc.definitions.clone().expect("styles");
    for (kind, full) in [(NoteKind::Foot, false), (NoteKind::End, true)] {
        doc.separators.insert(NoteSeparator::Separator.key(kind), separator_story(&res, false, false));
        doc.separators.insert(NoteSeparator::Continuation.key(kind), separator_story(&res, true, full));
    }
    let mut e = labelled(doc, fonts);
    e.complete(fonts);
    let run = |e: &mut Editor, v: serde_json::Value| {
        let c: Command = serde_json::from_value(v.clone()).expect("a command");
        assert!(matches!(e.execute(c, fonts), Outcome::Changed(_)), "{v}");
    };
    for (n, kind, text) in
        [(3, "insertFootnote", "The footnote numbered second"), (0, "insertFootnote", "The first footnote"), (2, "insertEndnote", "An endnote")]
    {
        let p = para(e.document(), n);
        let (id, end) = (ParaId(p.id), Unit(p.inlines.iter().map(|i| i.units()).sum::<usize>() as u32));
        e.select_range(id, end, end, fonts);
        run(&mut e, json!({ "type": kind }));
        run(&mut e, json!({ "type": "insertText", "value": text }));
    }
    run(
        &mut e,
        json!({ "type": "setNoteProperties", "kind": "footnote", "format": "lowerRoman", "start": 3, "restart": "eachPage", "position": "beneathText" }),
    );
    run(&mut e, json!({ "type": "setNoteProperties", "kind": "endnote", "format": "upperLetter", "position": "sectionEnd" }));
    run(&mut e, json!({ "type": "setNoteSeparator", "kind": "footnote", "part": "continuationNotice", "text": "Continued" }));
    e.complete(fonts);
    e
}

/// The noted document, generated: the schema check validates it.
pub(crate) fn generated_notes_package() -> Vec<u8> {
    crate::docx::write::generate(noted(fonts()).document()).expect("generates")
}

/// A story's text, each note number as `[kind id]` and each separator line as `[separator]`.
fn story_text(blocks: &[Block]) -> String {
    let mut out = String::new();
    for b in blocks {
        let Block::Para(p) = b else { panic!("a paragraph") };
        for i in &p.inlines {
            match i {
                Inline::Text(t, _) => out.push_str(t),
                Inline::NoteMark(k, id, _) => out.push_str(&format!("[{k:?} {id}]")),
                Inline::Separator { continuation, full, .. } => out.push_str(&format!("[separator {continuation} {full}]")),
                _ => {}
            }
        }
        out.push('\n');
    }
    out
}

/// Each note in the order the body refers to it: its kind, number, custom mark and text.
fn notes_by_reference(d: &Document) -> Vec<(crate::docx::NoteKind, i64, bool, String)> {
    let refs = d.sections[0].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }).flat_map(|p| &p.inlines);
    refs.filter_map(|i| match i {
        Inline::NoteRef { kind, id, custom, .. } => {
            let notes = if *kind == crate::docx::NoteKind::Foot { &d.footnotes } else { &d.endnotes };
            Some((*kind, *id, *custom, story_text(&notes[id])))
        }
        _ => None,
    })
    .collect()
}

#[test]
fn built_notes_generate_a_package_that_reads_back_the_same() {
    let fonts = fonts();
    let mut e = noted(fonts);
    let notes = notes_by_reference(e.document());
    assert_eq!(notes.iter().map(|n| n.1).collect::<Vec<_>>(), [2, 1, 1], "the second footnote's reference first");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    let (was, now) = (e.document(), back.document());
    assert_eq!(notes_by_reference(now), notes, "the same notes, by reference order");
    assert_eq!((now.footnotes.len(), now.endnotes.len()), (2, 1), "no other notes");
    let separators = |d: &Document| {
        let mut s: Vec<(String, String)> = d.separators.iter().map(|(k, b)| (k.clone(), story_text(b))).collect();
        s.sort();
        s
    };
    assert_eq!(separators(now), separators(was), "the same separators");
    assert!(separators(was).iter().any(|(k, t)| k == "footnote:continuationNotice" && t == "Continued\n"));
    let (a, b) = (was.sections[0].page(), now.sections[0].page());
    assert_eq!(b.notes, a.notes, "the same note properties");
    assert!(a.notes[0].beneath && a.notes[0].fmt.as_deref() == Some("lowerRoman") && a.notes[1].fmt.as_deref() == Some("upperLetter"));
    assert!(was.settings.endnotes_sect_end && now.settings.endnotes_sect_end, "endnotes at the section's end");
}

// Comments

/// The built document with comments added through the editor: a thread on a range (its first comment edited, then
/// replied to by another author, then resolved) and an open comment on the word at a caret, in rich text.
fn commented(fonts: &crate::font::Fonts) -> Editor {
    use crate::api::command::{CommentEdit, CommentReply, CommentResolve};
    use crate::api::review::{Body, RichParagraph, RichRun, RichText};
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    let ok = |e: &mut Editor, c: C| assert!(matches!(e.execute(c, fonts), Outcome::Changed(_)), "a comment command");
    let last = |e: &Editor| crate::api::record::comment_id(*e.document().comments.by_id.keys().last().expect("a comment"));
    e.set_author("Ada Lovelace", None);
    let p = ParaId(para(e.document(), 1).id);
    e.select_range(p, Unit(0), Unit(4), fonts);
    ok(&mut e, C::AddComment(Body::Text("A first thought".into())));
    let first = last(&e);
    ok(&mut e, C::EditComment(CommentEdit { id: first.clone(), body: Body::Text("A first thought, edited\nOver two lines".into()) }));
    e.set_author("Charles Babbage", None);
    ok(&mut e, C::ReplyToComment(CommentReply { to: first.clone(), body: Body::Text("A reply".into()) }));
    ok(&mut e, C::ResolveComment(CommentResolve { id: first, done: true }));
    let p = ParaId(para(e.document(), 3).id);
    e.select_range(p, Unit(2), Unit(2), fonts);
    let run = |text: &str, bold| RichRun { text: text.into(), bold: Some(bold), ..Default::default() };
    let rich = RichText { paragraphs: vec![RichParagraph { runs: vec![run("Bold", true), run(" and plain", false)] }] };
    ok(&mut e, C::AddComment(Body::Rich(rich)));
    e.complete(fonts);
    e
}

/// The commented document, generated: the schema check validates it.
pub(crate) fn generated_comments_package() -> Vec<u8> {
    crate::docx::write::generate(commented(fonts()).document()).expect("generates")
}

/// Each body paragraph's text with its comments' ranges and references as `[start id]`, `[end id]` and `[ref id]`.
fn anchored(d: &Document) -> Vec<String> {
    use crate::docx::review::RangeKind;
    let paras = d.sections[0].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None });
    paras
        .map(|p| {
            p.inlines
                .iter()
                .map(|i| match i {
                    Inline::Text(t, _) => t.clone(),
                    Inline::Range(r) if r.kind == RangeKind::CommentStart => format!("[start {}]", r.id),
                    Inline::Range(r) if r.kind == RangeKind::CommentEnd => format!("[end {}]", r.id),
                    Inline::CommentRef { id, .. } => format!("[ref {}]", id.0),
                    _ => String::new(),
                })
                .collect()
        })
        .collect()
}

#[test]
fn built_comments_generate_a_package_that_reads_back_the_same() {
    use crate::docx::review::Comment;
    let fonts = fonts();
    let mut e = commented(fonts);
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    // Which thread is active is the view's
    let threads = |e: &mut Editor| e.comment_threads().into_iter().map(|t| (t.root, t.replies, t.scope)).collect::<Vec<_>>();
    assert_eq!(threads(&mut back), threads(&mut e), "the same threads, on the same text");
    let (was, now) = (e.document(), back.document());
    assert_eq!(anchored(now), anchored(was), "the same anchors");
    let comment = |d: &Document, c: &Comment| {
        let who = d.people.get(c.author).map(|p| (p.name.clone(), p.identity.clone()));
        (who, c.initials.clone(), c.date.clone(), c.date_utc.clone(), c.para_id, c.durable_id, c.parent, c.done, story_text(&c.body))
    };
    let comments = |d: &Document| d.comments.by_id.iter().map(|(id, c)| (*id, comment(d, c))).collect::<Vec<_>>();
    assert_eq!(comments(now), comments(was), "the same comments");
    let all = comments(was);
    assert_eq!(all.len(), 3);
    assert!(all[0].1.7 && all[1].1.7 && all[1].1.6 == Some(all[0].0) && !all[2].1.7, "a resolved thread and an open comment");
    assert_eq!(all[1].1.0.as_ref().map(|w| &*w.0), Some("Charles Babbage"), "the reply's author");
    assert_eq!(all[0].1.8, "A first thought, edited\nOver two lines\n", "the edited body");
    // The rich body's formatting
    let bold = |d: &Document| {
        let c = d.comments.by_id.values().last().expect("a comment");
        let Block::Para(p) = &c.body[0] else { panic!("a paragraph") };
        p.inlines
            .iter()
            .filter_map(|i| match i {
                Inline::Text(t, r) if !t.is_empty() => Some((t.clone(), r.bold)),
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(bold(now), bold(was));
    assert!(bold(was).iter().any(|(_, b)| *b), "bold text");
    // Read back, with the extensible data as read: generated again
    assert!(now.comments.by_id.values().all(|c| c.extensible.is_some()));
    crate::docx::write::generate(now).expect("generates again");
    let z = zip::ZipArchive::new(std::io::Cursor::new(&bytes)).expect("a package");
    for part in ["word/comments.xml", "word/commentsExtended.xml", "word/commentsIds.xml", "word/commentsExtensible.xml", "word/people.xml"] {
        assert!(z.index_for_name(part).is_some(), "{part}");
    }
}

// Pictures

/// Runs `v`, a command that changes `e`'s document.
fn changes(e: &mut Editor, v: serde_json::Value) {
    let c: Command = serde_json::from_value(v.clone()).expect("a command");
    let out = e.execute(c, fonts());
    assert!(matches!(out, Outcome::Changed(_)), "{v}: {out:?}");
}

/// The caret at the end of `e`'s body paragraph `k`.
fn at_end_of(e: &mut Editor, k: usize) {
    let p = para(e.document(), k);
    let (id, end) = (ParaId(p.id), Unit(p.inlines.iter().map(|i| i.units()).sum::<usize>() as u32));
    e.select_range(id, end, end, fonts());
}

/// The test image `name` (`tests/fixtures/images`).
fn image_fixture(name: &str) -> Vec<u8> {
    std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/images").join(name)).expect("the image")
}

/// The paragraphs of `blocks`, those in tables too, each followed by those of its floats' stories.
fn all_paras(blocks: &[Block]) -> Vec<&Paragraph> {
    blocks
        .iter()
        .flat_map(|b| match b {
            Block::Para(p) => {
                let boxes = p.inlines.iter().filter_map(|i| if let Inline::Float(f, _) = i { f.text_box.as_ref() } else { None });
                std::iter::once(p).chain(boxes.flat_map(|tb| all_paras(&tb.blocks))).collect::<Vec<_>>()
            }
            Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).flat_map(|c| all_paras(&c.blocks)).collect(),
        })
        .collect()
}

/// Each picture in `d`'s body, inline or floating (in a story of a float's too), with its image.
fn pictures(d: &Document) -> Vec<(Inline, Vec<u8>)> {
    let shown = |k: Option<crate::docx::ResourceId>| k.and_then(|k| d.images.get(k)).map(<[u8]>::to_vec).unwrap_or_default();
    all_paras(&d.sections[0].blocks)
        .into_iter()
        .flat_map(|p| p.inlines.iter())
        .filter_map(|i| match i {
            Inline::Picture(p, _) => Some((i.clone(), shown(p.image))),
            Inline::Float(f, _) if f.text_box.is_none() => Some((i.clone(), shown(f.image))),
            _ => None,
        })
        .collect()
}

/// A picture as laid out: every field but its identity, its image's id, its drawing id and its place in document
/// order (which reading gives them); its drawing's frame and description are the picture's size and alternative text,
/// as its drawing is written.
fn bare_object(i: &Inline) -> Inline {
    let shape = |s: &Option<Box<crate::drawing::Shape>>, size: (f64, f64), alt: &Rc<str>| {
        s.as_deref().map(|s| {
            let mut s = s.clone();
            s.nv.id = 0;
            s.nv.descr = alt.clone();
            s.xfrm.ext = [size.0, size.1].map(crate::drawing::units::Emu::from_pt);
            if let crate::drawing::ShapeKind::Pic(p) = &mut s.kind {
                p.blip.image = None;
            }
            Box::new(s)
        })
    };
    match i {
        Inline::Picture(p, r) => {
            Inline::Picture(crate::docx::Picture { image: None, shape: shape(&p.shape, (p.w, p.h), &p.alt), ..p.clone() }, r.clone())
        }
        Inline::Float(f, r) => {
            let float = crate::docx::Float { id: 0, image: None, order: 0, shape: shape(&f.shape, (f.w, f.h), &f.alt), ..(**f).clone() };
            Inline::Float(Box::new(float), r.clone())
        }
        other => other.clone(),
    }
}

/// The built document with pictures inserted and set through the picture commands, with no XML behind them: an
/// inline one sized, cropped, adjusted, recoloured and described, and a floating one wrapped, placed and in greys.
fn with_pictures() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    let picture = |e: &mut Editor, name: &str| {
        let data = crate::api::value::Bytes(image_fixture(name));
        assert!(matches!(e.execute(C::InsertPicture(crate::api::command::Picture { data, alt_text: None }), fonts), Outcome::Changed(_)));
    };
    at_end_of(&mut e, 0);
    picture(&mut e, "square-96.png");
    changes(&mut e, json!({ "type": "setObjectSize", "width": 96.0, "height": 48.0 }));
    changes(&mut e, json!({ "type": "setPictureCrop", "left": 0.1, "right": 0.05 }));
    changes(&mut e, json!({ "type": "setPictureAdjust", "brightness": 0.2, "contrast": -0.1, "transparency": 0.25 }));
    changes(
        &mut e,
        json!({ "type": "setPictureRecolor", "value": { "kind": "duotone", "dark": { "rgb": "#000080" }, "light": { "rgb": "#FFFFFF" } } }),
    );
    changes(&mut e, json!({ "type": "setAltText", "text": "A square" }));
    at_end_of(&mut e, 2);
    picture(&mut e, "pixel.png");
    changes(&mut e, json!({ "type": "setObjectSize", "width": 36.0, "height": 36.0 }));
    changes(&mut e, json!({ "type": "setObjectWrap", "value": "square" }));
    changes(
        &mut e,
        json!({ "type": "setObjectPosition", "horizontal": { "relativeTo": "margin", "offset": 300.0 }, "vertical": { "relativeTo": "paragraph", "offset": 12.0 } }),
    );
    changes(&mut e, json!({ "type": "setPictureRecolor", "value": { "kind": "grayscale" } }));
    e.complete(fonts);
    e
}

/// The built document with pictures, generated: the schema check validates it.
pub(crate) fn generated_images_package() -> Vec<u8> {
    crate::docx::write::generate(with_pictures().document()).expect("generates")
}

/// The generated package of a document with built pictures reads back with the same pictures, their images and
/// drawings, and lays out alike.
#[test]
fn built_pictures_generate_a_package_that_reads_back_the_same() {
    let mut e = with_pictures();
    let built = pictures(e.document());
    assert!(matches!(built.as_slice(), [(Inline::Picture(..), _), (Inline::Float(..), _)]), "an inline and a floating picture");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    let read = pictures(back.document());
    assert_eq!(read.len(), built.len(), "as many pictures");
    for ((a, x), (b, y)) in built.iter().zip(&read) {
        assert_eq!(bare_object(a), bare_object(b), "the picture reads back");
        assert!(x == y && !x.is_empty(), "its image reads back");
    }
    assert_eq!(back.document().images.len(), 2, "its images, one each");
}

// Bookmarks

/// The built document with bookmarks inserted through `insertBookmark`, with no XML behind them: over a word, across
/// paragraphs, empty at a caret and in a table cell; an editable range over the list items, for everyone; and the
/// document protected as read only.
fn with_bookmarks() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    let id = |e: &Editor, k: usize| ParaId(para(e.document(), k).id);
    e.select_range(id(&e, 1), Unit(0), Unit(4), fonts);
    changes(&mut e, json!({ "type": "insertBookmark", "value": "Bold" }));
    e.select_between((id(&e, 2), Unit(0)), (id(&e, 3), Unit(5)), fonts);
    changes(&mut e, json!({ "type": "insertBookmark", "value": "Across" }));
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertBookmark", "value": "Here" }));
    at_end_of(&mut e, 4);
    changes(&mut e, json!({ "type": "insertTable", "rows": 2, "columns": 2 }));
    let Block::Para(p) = &first_table(e.document()).rows[1].cells[1].blocks[0] else { panic!("a paragraph") };
    let cell = ParaId(p.id);
    e.select_range(cell, Unit(0), Unit(0), fonts);
    changes(&mut e, json!({ "type": "insertText", "value": "In a cell" }));
    e.select_range(cell, Unit(3), Unit(4), fonts);
    changes(&mut e, json!({ "type": "insertBookmark", "value": "_Cell" }));
    let end = Unit(para(e.document(), 4).inlines.iter().map(|i| i.units()).sum::<usize>() as u32);
    e.select_between((id(&e, 3), Unit(0)), (id(&e, 4), end), fonts);
    changes(&mut e, json!({ "type": "addEditableRange" }));
    changes(&mut e, json!({ "type": "setDocumentProtection", "kind": "readOnly", "enforce": true }));
    e.complete(fonts);
    e
}

/// The built document with bookmarks, generated: the schema check validates it.
pub(crate) fn generated_bookmarks_package() -> Vec<u8> {
    crate::docx::write::generate(with_bookmarks().document()).expect("generates")
}

/// Each bookmark and editing permission marker in `d`'s body: its paragraph (in document order, those in cells too),
/// the unit it is before, and the marker.
fn range_marks(d: &Document) -> Vec<(usize, usize, crate::docx::review::RangeMark)> {
    let mut out = Vec::new();
    for (k, p) in all_paras(&d.sections[0].blocks).into_iter().enumerate() {
        let mut at = 0;
        for i in &p.inlines {
            if let Inline::Range(r) = i
                && (r.bookmark().is_some() || r.permission().is_some())
            {
                out.push((k, at, r.clone()));
            }
            at += i.units();
        }
    }
    out
}

/// The generated package of a document with built bookmarks and an editable range reads back with them where they
/// were, by name and editor, and the document's protection, and lays out alike.
#[test]
fn built_bookmarks_generate_a_package_that_reads_back_the_same() {
    let mut e = with_bookmarks();
    let built = range_marks(e.document());
    let names: Vec<&str> = built.iter().filter_map(|(_, _, r)| r.bookmark().filter(|(_, start)| *start).map(|(n, _)| n)).collect();
    assert_eq!(names, ["Here", "Bold", "Across", "_Cell"], "{built:?}");
    assert_eq!(built.iter().filter(|(_, _, r)| r.permission().is_some()).count(), 2, "an editable range");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(range_marks(back.document()), built, "the bookmarks and the editable range read back where they were");
    let (was, now) = (&e.document().settings.protection, &back.document().settings.protection);
    assert!(was.as_ref().zip(now.as_ref()).is_some_and(|(a, b)| a.same(b) && a.enforced), "protected: {was:?}, {now:?}");
}

// Content controls

/// The element id of `e`'s control tagged `tag`.
fn control_tagged(e: &Editor, tag: &str) -> String {
    let (id, _) = e.document().controls.iter().find(|(_, c)| c.props.tag.as_deref() == Some(tag)).expect("the control");
    crate::editing::elements::id_str(crate::docx::ElementId::Control(*id))
}

/// The built document with content controls inserted and set through `insertControl` and `setControl`, with no XML
/// behind them: rich text (titled, locked, with tags appearance, a colour, temporary, its contents in a character
/// style), multi-line plain text with its
/// own prompt, a checked checkbox and one with symbols of its own, a date, a drop-down and a combo box with their entries, a floating picture
/// control, a picture control in a table cell filled with a picture, the table's rows in a repeating section, and a group around two paragraphs.
fn with_controls() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertControl", "kind": "richText", "tag": "Rich", "title": "Rich text", "lock": "control" }));
    let rich = control_tagged(&e, "Rich");
    let set =
        json!({ "type": "setControl", "id": rich, "appearance": "tags", "color": "#2E74B5", "temporary": true, "style": "DefaultParagraphFont" });
    changes(&mut e, set);
    at_end_of(&mut e, 1);
    changes(
        &mut e,
        json!({ "type": "insertControl", "kind": "plainText", "tag": "Plain", "placeholder": "Type here", "options": { "multiline": true } }),
    );
    at_end_of(&mut e, 1);
    changes(&mut e, json!({ "type": "insertControl", "kind": "checkbox", "tag": "Box", "options": { "checked": true } }));
    at_end_of(&mut e, 1);
    changes(&mut e, json!({ "type": "insertControl", "kind": "checkbox", "tag": "Tick" }));
    let symbols = json!({ "checkedSymbol": { "font": "Segoe UI Symbol", "character": "\u{2611}" }, "uncheckedSymbol": { "font": "MS Gothic", "character": "\u{2610}" } });
    let tick = control_tagged(&e, "Tick");
    changes(&mut e, json!({ "type": "setControl", "id": tick, "options": symbols }));
    at_end_of(&mut e, 2);
    changes(
        &mut e,
        json!({ "type": "insertControl", "kind": "date", "tag": "Date", "options": { "format": "d MMMM yyyy", "locale": "en-GB", "storeAs": "text" } }),
    );
    at_end_of(&mut e, 3);
    let items = json!([{ "text": "One", "value": "1" }, { "text": "Two", "value": "2" }]);
    changes(&mut e, json!({ "type": "insertControl", "kind": "dropDown", "tag": "Pick", "options": { "items": items } }));
    at_end_of(&mut e, 4);
    changes(&mut e, json!({ "type": "insertControl", "kind": "comboBox", "tag": "Combo", "options": { "items": items } }));
    at_end_of(&mut e, 4);
    changes(&mut e, json!({ "type": "insertTable", "rows": 2, "columns": 2 }));
    let Block::Para(p) = &first_table(e.document()).rows[1].cells[1].blocks[0] else { panic!("a paragraph") };
    let cell = ParaId(p.id);
    e.select_range(cell, Unit(0), Unit(0), fonts);
    changes(&mut e, json!({ "type": "insertControl", "kind": "picture", "tag": "Photo", "options": { "width": 72.0, "height": 54.0 } }));
    let photo = control_tagged(&e, "Photo");
    let png = image_fixture("square-96.png");
    changes(&mut e, json!({ "type": "fillControl", "id": photo, "image": crate::api::value::base64(&png) }));
    e.select_range(cell, Unit(0), Unit(0), fonts);
    changes(&mut e, json!({ "type": "wrapInRepeatingSection", "tag": "Rows", "title": "Row" }));
    let id = |e: &Editor, k: usize| ParaId(para(e.document(), k).id);
    let end = Unit(para(e.document(), 4).inlines.iter().map(|i| i.units()).sum::<usize>() as u32);
    e.select_between((id(&e, 3), Unit(0)), (id(&e, 4), end), fonts);
    changes(&mut e, json!({ "type": "insertControl", "kind": "group", "tag": "Both", "wrapSelection": true }));
    e.complete(fonts);
    e
}

/// The built document with content controls, generated: the schema check validates it.
pub(crate) fn generated_controls_package() -> Vec<u8> {
    crate::docx::write::generate(with_controls().document()).expect("generates")
}

/// Each content control of `d`'s body in document order by its first place, with its typed properties (but what it
/// keeps as read and its number; a checkbox's states in its face's font where it names none, checked as its face
/// shows, as it is written) and the text it holds.
fn controls_of(d: &Document) -> Vec<(crate::docx::ControlProps, String)> {
    let mut placed: Vec<crate::docx::ControlId> = Vec::new();
    let mut text: std::collections::HashMap<crate::docx::ControlId, String> = Default::default();
    let mut faces: std::collections::HashMap<crate::docx::ControlId, (char, String)> = Default::default();
    let mut open: Vec<crate::docx::ControlId> = Vec::new();
    let mut visit = |blocks: &[Block], placed: &mut Vec<_>| {
        for p in all_paras(blocks) {
            placed.extend(&p.controls);
            for i in &p.inlines {
                match i {
                    Inline::ControlStart(c) => {
                        placed.push(*c);
                        open.push(*c);
                    }
                    Inline::ControlEnd(c) => open.retain(|x| x != c),
                    Inline::Sym { control: Some(c), ch, font, .. } => {
                        placed.push(*c);
                        faces.insert(*c, (*ch, font.clone()));
                        text.entry(*c).or_default().push(*ch);
                    }
                    Inline::Text(t, _) => open.iter().for_each(|c| text.entry(*c).or_default().push_str(t)),
                    _ => {}
                }
            }
        }
    };
    visit(&d.sections[0].blocks, &mut placed);
    for b in &d.sections[0].blocks {
        if let Block::Table(t) = b {
            placed.extend(&t.controls);
            t.rows.iter().for_each(|r| placed.extend(&r.controls));
        }
    }
    let mut seen = std::collections::HashSet::new();
    placed.retain(|c| seen.insert(*c));
    placed
        .iter()
        .map(|c| {
            let p = &d.controls[c].props;
            let run = p.run.as_ref().map(|r| crate::docx::ControlRun { props: r.props.clone(), xml: "".into() });
            let mut kind = p.kind.clone();
            if let (crate::docx::ControlKind::Checkbox { checked, checked_font, unchecked_font, value, .. }, Some((face, font))) =
                (&mut kind, faces.get(c))
            {
                for f in [checked_font, unchecked_font] {
                    f.get_or_insert_with(|| font.clone());
                }
                value.get_or_insert(face == checked);
            }
            let props =
                crate::docx::ControlProps { kind, kind_xml: None, rest: Vec::new(), kept_bindings: Rc::default(), id: None, run, ..p.clone() };
            (props, text.get(c).cloned().unwrap_or_default())
        })
        .collect()
}

/// The generated package of a document with built content controls reads back with the same controls, of the same
/// kinds and properties, in the same places around the same content, the picture controls' pictures with their images
/// (the filled one's image no longer a placeholder filled since reading), and lays out alike.
#[test]
fn built_content_controls_generate_a_package_that_reads_back_the_same() {
    let mut e = with_controls();
    let built = controls_of(e.document());
    let tags: Vec<&str> = built.iter().filter_map(|(p, _)| p.tag.as_deref()).collect();
    assert_eq!(tags.len(), 10, "{tags:?}");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(controls_of(back.document()), built, "the controls read back");
    for (d, filled) in [(e.document(), true), (back.document(), false)] {
        let (image, c) = d.picture_controls().pop().expect("a picture control");
        assert_eq!(d.controls[&c].props.tag.as_deref(), Some("Photo"));
        assert_eq!(d.filled.contains(&image), filled);
        assert!(d.controlled.get(&image).is_some_and(|cs| cs == &[c]), "its picture is in it");
    }
    let picture = |d: &Document| pictures(d).into_iter().map(|(i, data)| (bare_object(&i), data)).collect::<Vec<_>>();
    assert_eq!(picture(back.document()), picture(e.document()), "its picture and image");
}

// Every family at once

/// The document with sections, headers and footers, given through the editor a picture in its header, then a
/// footnote, a comment, a picture, a bookmark, a content control and a floating picture control in its body: the
/// generated package reads back the same and lays out alike.
#[test]
fn every_family_at_once_generates_a_package_that_reads_back_the_same() {
    use serde_json::json;
    let fonts = fonts();
    let mut e = with_headers();
    let picture = |e: &mut Editor, name: &str| {
        let data = crate::api::value::Bytes(image_fixture(name));
        assert!(matches!(e.execute(C::InsertPicture(crate::api::command::Picture { data, alt_text: None }), fonts), Outcome::Changed(_)));
    };
    at_end_of(&mut e, 0);
    // Into the header the section already has
    e.execute(serde_json::from_value(json!({ "type": "editHeader" })).expect("a command"), fonts);
    picture(&mut e, "pixel.png");
    e.execute(C::CloseHeaderFooter, fonts);
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertFootnote" }));
    changes(&mut e, json!({ "type": "insertText", "value": "A note" }));
    let p = ParaId(para(e.document(), 1).id);
    e.select_range(p, Unit(0), Unit(4), fonts);
    assert!(matches!(e.execute(C::AddComment(crate::api::review::Body::Text("A thought".into())), fonts), Outcome::Changed(_)));
    at_end_of(&mut e, 1);
    picture(&mut e, "square-96.png");
    e.select_range(p, Unit(0), Unit(4), fonts);
    changes(&mut e, json!({ "type": "insertBookmark", "value": "Start" }));
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertControl", "kind": "plainText", "tag": "Plain" }));
    at_end_of(&mut e, 1);
    e.execute(C::SetMode(crate::api::state::Mode::Design), fonts);
    let float = json!({ "wrap": "square" });
    changes(
        &mut e,
        json!({ "type": "insertControl", "kind": "picture", "tag": "Floating", "options": { "width": 48.0, "height": 36.0 }, "float": float }),
    );
    e.complete(fonts);
    let d = e.document();
    let in_story = |b: &Vec<Block>| all_paras(b).iter().any(|p| p.inlines.iter().any(|i| matches!(i, Inline::Picture(..))));
    assert!(d.stories.values().any(in_story), "a picture in a header");
    assert!(d.sections.len() == 2 && !d.footnotes.is_empty() && !d.comments.by_id.is_empty() && d.images.len() == 3);

    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(back.document().images.len(), 3, "the pictures' images and the control's placeholder");
    let floating = |d: &Document| {
        all_paras(&d.sections[0].blocks)
            .iter()
            .flat_map(|p| &p.inlines)
            .filter(|i| matches!(i, Inline::Float(f, _) if f.picture_control(&d.controls).is_some()))
            .count()
    };
    assert_eq!(floating(back.document()), 1, "the floating picture control");
}

// Settings

/// The fixture `name` (`tests/fixtures`) with each `(part, from, to)` replacement made in its part.
fn edited_fixture(name: &str, edits: &[(&str, &str, &str)]) -> Vec<u8> {
    let src = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name)).expect("the fixture");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(src)).expect("a package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let name = f.name().expect("a name").to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).expect("reads");
        for (part, from, to) in edits.iter().filter(|(p, _, _)| *p == name) {
            let text = String::from_utf8(data).expect("text");
            assert!(text.contains(from), "{part} holds {from}");
            data = text.replacen(from, to, 1).into_bytes();
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("writes");
        out.write_all(&data).expect("writes");
    }
    out.finish().expect("writes").into_inner()
}

/// `d`'s settings, but the notes listed (which follow the separator stories written) and what is kept as read.
fn settings_of(d: &Document) -> String {
    let s = crate::docx::model::Settings { listed_notes: Vec::new(), protection: None, ..d.settings.clone() };
    format!("{s:?} {:?}", d.definitions.as_deref().map(|r| r.cascade().rules))
}

/// The built document with every setting the model holds set apart from a new document's, by typed value (no command
/// sets them): Word 2010's compatibility mode with options written as elements and as compatibility settings (those
/// the styles' rules follow from as they were); the default tab stop, hyphenation, punctuation compression, strict line
/// breaking, the formula symbols, the document variables, page and print settings, the formatting locks, the tracking
/// options, the opening view, the page background shown. Tracking is turned on through the editor.
fn with_settings() -> Editor {
    use crate::document::policy::LayoutPolicy;
    let mut doc = built();
    let s = &mut doc.settings;
    s.policy = LayoutPolicy {
        mode: 14,
        no_leading: true,
        do_not_use_html_paragraph_auto_spacing: true,
        split_pg_break_and_para_mark: true,
        allow_hyphenation_at_track_bottom: true,
        allow_text_after_floating_table_break: true,
        word2013_track_bottom_hyphenation_off: true,
        ..LayoutPolicy::default()
    };
    (s.default_tab, s.auto_hyphenation, s.hyphenation_zone, s.consecutive_hyphen_limit, s.do_not_hyphenate_caps) = (42.5, true, 21.6, 2, true);
    (s.compress_punctuation, s.strict_kinsoku, s.decimal_symbol, s.list_separator) = (true, true, Some(','), Some(';'));
    s.variables = vec![("Client".into(), "Ada & Co".into())];
    (s.mirror_margins, s.gutter_at_top, s.book_fold, s.even_and_odd) = (true, true, Some(true), true);
    (s.borders_do_not_surround_header, s.borders_do_not_surround_footer) = (true, true);
    (s.no_form_shading, s.auto_format_override, s.style_lock_theme, s.style_lock_style_set) = (true, true, true, true);
    (s.do_not_track_moves, s.do_not_track_formatting) = (true, true);
    s.default_table_style = Some("TableGrid".into());
    s.revision_view = crate::docx::review::ShowMarkup { formatting: false, comments: false, ..Default::default() };
    (s.hides_page_boundaries, s.display_background_shape) = (true, true);
    let fonts = fonts();
    let mut e = labelled(doc, fonts);
    e.complete(fonts);
    e.execute(C::SetTrackChanges(true), fonts);
    e.complete(fonts);
    e
}

/// The built document with its settings, generated: the schema check validates it.
pub(crate) fn generated_settings_package() -> Vec<u8> {
    crate::docx::write::generate(with_settings().document()).expect("generates")
}

/// The generated package of a document with every setting set reads back with the same settings, field by field, and
/// the same styles' rules, and lays out alike; so do the compatibility options of documents read, in both modes.
#[test]
fn built_settings_generate_a_package_that_reads_back_the_same() {
    let mut e = with_settings();
    assert!(e.document().settings.track_revisions, "tracking on");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(settings_of(back.document()), settings_of(e.document()), "the settings read back");
    for name in ["layout/compat-options-c15.docx", "layout/compat-options-c12.docx"] {
        let e = Editor::open(&edited_fixture(name, &[]), fonts()).expect("opens");
        assert!(e.document().settings.policy.any_option(), "{name} has options");
        let back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts()).expect("reads back");
        assert_eq!(settings_of(back.document()), settings_of(e.document()), "{name}'s settings read back");
    }
}

/// Saving a read document after an edit leaves its settings part as it was: each setting is written only when it
/// differs from what was read.
#[test]
fn saving_an_edited_document_keeps_its_settings_part() {
    let src = edited_fixture("layout/compat-options-c15.docx", &[]);
    let part = |bytes: &[u8]| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("a package");
        let mut s = String::new();
        z.by_name("word/settings.xml").expect("settings").read_to_string(&mut s).expect("text");
        s
    };
    let mut e = Editor::open(&src, fonts()).expect("opens");
    at_end_of(&mut e, 0);
    changes(&mut e, serde_json::json!({ "type": "insertText", "value": "more" }));
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    assert_eq!(part(&saved), part(&src));
}

// Theme

/// The clrSchemeMapping Word writes, and one mapping the colours otherwise: light text on dark backgrounds, the
/// accents turned round, the hyperlink colours swapped.
const COLOUR_MAPS: [&str; 2] = [
    r#"<w:clrSchemeMapping w:bg1="light1" w:t1="dark1" w:bg2="light2" w:t2="dark2" w:accent1="accent1" w:accent2="accent2" w:accent3="accent3" w:accent4="accent4" w:accent5="accent5" w:accent6="accent6" w:hyperlink="hyperlink" w:followedHyperlink="followedHyperlink"/>"#,
    r#"<w:clrSchemeMapping w:bg1="dark1" w:t1="light1" w:bg2="dark2" w:t2="light2" w:accent1="accent6" w:accent2="accent5" w:accent3="accent4" w:accent4="accent3" w:accent5="accent2" w:accent6="accent1" w:hyperlink="followedHyperlink" w:followedHyperlink="hyperlink"/>"#,
];

/// A document read with a theme of its own (no command sets one), its heading font given East Asian and
/// complex-script faces and its body font (East Asian already) a complex-script one, its colours mapped otherwise.
fn themed() -> Editor {
    let edits = [
        ("word/settings.xml", "</w:compat>", &*format!("</w:compat>{}", COLOUR_MAPS[1])),
        (
            "word/theme/theme1.xml",
            r#"<a:latin typeface="Cambria"/><a:ea typeface=""/><a:cs typeface=""/>"#,
            r#"<a:latin typeface="Cambria"/><a:ea typeface="MS Gothic"/><a:cs typeface="Times New Roman"/>"#,
        ),
        ("word/theme/theme1.xml", r#"<a:ea typeface="MS Mincho"/><a:cs typeface=""/>"#, r#"<a:ea typeface="MS Mincho"/><a:cs typeface="Arial"/>"#),
    ];
    let mut e = Editor::open(&edited_fixture("model/explicit-off.docx", &edits), fonts()).expect("opens");
    e.complete(fonts());
    e
}

/// The document with a theme of its own, generated: the schema check validates it.
pub(crate) fn generated_theme_package() -> Vec<u8> {
    crate::docx::write::generate(themed().document()).expect("generates")
}

/// The theme of `d`: its colours, fills, lines, effects and background fills, the colour map, and the fonts and colours
/// the styles resolve with.
fn theme_of(d: &Document) -> String {
    let c = d.definitions.as_deref().map(|r| (r.cascade().theme.clone(), r.cascade().colours));
    format!("{:?} {:?} {c:?}", d.theme, d.colour_map)
}

/// A theme colour edited saves over the theme part read: its script faces and system colours stay as they were.
#[test]
fn a_theme_colour_edited_saves_over_the_theme_read() {
    let src = std::fs::read(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/lists.docx")).expect("the fixture");
    let (mut doc, docx) = crate::docx::read_editable(&src).expect("reads");
    Rc::make_mut(&mut doc.theme).colours[4] = crate::drawing::colour::Rgba::rgb(0x123456);
    let saved = crate::docx::write::save(&doc, &docx).expect("saves");
    let part = |b: &[u8]| crate::docx::package::read(b, &[], "word/theme/theme1.xml").expect("reads").expect("the theme part");
    let (was, now) = (part(&src), part(&saved));
    let scripts = |x: &str| x.matches("<a:font script=").count();
    assert!(scripts(&was) > 0 && scripts(&now) == scripts(&was), "the script faces");
    assert!(now.contains(r#"<a:sysClr val="windowText""#) && now.contains("123456"), "{now}");
    let back = crate::docx::read(&saved).expect("reads back");
    assert_eq!(*back.theme, *doc.theme, "the theme edited");
}

/// The generated package of a document with a theme of its own reads back with the same theme, colour map and theme
/// fonts, and lays out alike; one with the theme a new document has gets no theme part.
#[test]
fn a_theme_generates_a_package_that_reads_back_the_same() {
    let mut e = themed();
    let c = e.document().definitions.as_deref().expect("styles").cascade();
    assert_eq!(
        (c.theme.major_ea.as_deref(), c.theme.minor_ea.as_deref(), c.theme.minor_cs.as_deref()),
        (Some("MS Gothic"), Some("MS Mincho"), Some("Arial"))
    );
    assert_eq!(e.document().colour_map.bg1, SchemeSlot::Dk1, "mapped otherwise");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(theme_of(back.document()), theme_of(e.document()), "the theme reads back");
    // Word's Office 2007 theme, its gradients, lines and shadow, mapped otherwise
    let mut e = Editor::open(&edited_fixture("lists.docx", &[("word/settings.xml", COLOUR_MAPS[0], COLOUR_MAPS[1])]), fonts()).expect("opens");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "Word's theme, laid out alike");
    assert_eq!(theme_of(back.document()), theme_of(e.document()), "Word's theme reads back");
    let names = |b: &[u8]| {
        zip::ZipArchive::new(std::io::Cursor::new(b))
            .expect("a package")
            .file_names()
            .filter_map(|n| n.ok().map(|n| n.to_string()))
            .collect::<Vec<_>>()
    };
    assert!(names(&bytes).iter().any(|n| n == "word/theme/theme1.xml"), "a theme part");
    let new = Editor::open(&crate::docx::blank::blank_docx(), fonts()).expect("opens");
    let bytes = crate::docx::write::generate(new.document()).expect("generates");
    assert!(!names(&bytes).iter().any(|n| n.contains("theme")), "none for a new document's theme");
}

// Page background

/// The built document given a page background through `setPageColor`: `value`, a fill.
fn with_background(value: serde_json::Value) -> Editor {
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    changes(&mut e, serde_json::json!({ "type": "setPageColor", "value": value }));
    e.complete(fonts);
    e
}

/// A tiled picture page background.
fn picture_background() -> serde_json::Value {
    let tile = serde_json::json!({ "offsetX": 0, "offsetY": 0, "scaleX": 1, "scaleY": 1, "align": "topLeft", "mirror": "none" });
    serde_json::json!({ "type": "picture", "image": crate::api::value::base64(&image_fixture("square-96.png")), "tile": tile, "rotateWithShape": true })
}

/// The built document with a picture page background, generated: the schema check validates it.
pub(crate) fn generated_background_package() -> Vec<u8> {
    crate::docx::write::generate(with_background(picture_background()).document()).expect("generates")
}

/// `d`'s page background: its colour, the theme colour it is, its fill (a picture's by its image), and whether it shows.
fn background_of(d: &Document) -> String {
    let fill = match &d.page_fill {
        Some(crate::drawing::paint::Fill::Blip(b)) => {
            let image = b.image.and_then(|k| d.images.get(k)).map(<[u8]>::to_vec);
            format!("{:?} {image:?}", crate::drawing::paint::BlipFill { image: None, ..b.clone() })
        }
        f => format!("{f:?}"),
    };
    format!("{:?} {:?} {fill} {}", d.page_colour, d.page_colour_theme, d.settings.display_background_shape)
}

/// The generated package of a document given a page background through the editor (a theme colour lightened, a
/// gradient, a tiled picture) reads back with the same background, shown, and lays out alike. A gradient's stops are
/// written as the colours they show: one of a theme colour is refused.
#[test]
fn a_page_background_generates_a_package_that_reads_back_the_same() {
    let tinted = serde_json::json!({ "type": "solid", "colour": { "theme": "accent2", "transforms": [{ "kind": "tint", "value": 0.4 }] } });
    let stops = serde_json::json!([{ "position": 0, "colour": { "rgb": "#FFFFFF" } }, { "position": 1, "colour": { "rgb": "#BDD7EE" } }]);
    let gradient = serde_json::json!({ "type": "gradient", "kind": "linear", "angle": 90, "stops": stops });
    for value in [tinted, gradient, picture_background()] {
        let mut e = with_background(value.clone());
        let d = e.document();
        assert!(d.settings.display_background_shape && (d.page_colour.is_some() || d.page_fill.is_some()), "{value}");
        let bytes = crate::docx::write::generate(e.document()).expect("generates");
        let mut back = Editor::open(&bytes, fonts()).expect("reads back");
        assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike: {value}");
        assert_eq!(background_of(back.document()), background_of(e.document()), "the background reads back: {value}");
    }
    let stops = serde_json::json!([{ "position": 0, "colour": { "rgb": "#FFFFFF" } }, { "position": 1, "colour": { "theme": "accent1" } }]);
    let e = with_background(serde_json::json!({ "type": "gradient", "kind": "linear", "angle": 90, "stops": stops }));
    let refused = crate::docx::write::generate(e.document()).expect_err("not generated");
    assert_eq!(refused, GenerateError::Unsupported("a page background that reads back otherwise"));
}

// Custom XML parts

/// The built document with two custom XML parts written through `writeDataPart`, one given an item id.
fn with_data() -> Editor {
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    let case = r#"<case xmlns="urn:case"><name>Ada &amp; Co</name><opened>2026-01-05</opened></case>"#;
    changes(&mut e, serde_json::json!({ "type": "writeDataPart", "namespace": "urn:case", "xml": case }));
    let id = "{6F2A1C3E-0B5D-4E8A-9C7F-2D4B6A8E0F13}";
    let terms = r#"<t:terms xmlns:t="urn:terms"><t:term t:lang="en">Net 30</t:term></t:terms>"#;
    changes(&mut e, serde_json::json!({ "type": "writeDataPart", "namespace": "urn:terms", "itemId": id, "xml": terms }));
    e.complete(fonts);
    e
}

/// The built document with custom XML parts, generated: the schema check validates it.
pub(crate) fn generated_data_package() -> Vec<u8> {
    crate::docx::write::generate(with_data().document()).expect("generates")
}

/// `d`'s custom XML parts, in order: each one's namespace, item id and XML.
fn data_of(d: &Document) -> Vec<(Option<String>, String, String)> {
    d.data_parts.iter().map(|p| (p.namespace.clone(), p.item_id.clone(), p.xml.clone())).collect()
}

/// The generated package of a document given custom XML parts through the editor reads back with the same parts, in
/// order, and lays out alike; so does a document read with one.
#[test]
fn custom_xml_parts_generate_a_package_that_reads_back_the_same() {
    let mut e = with_data();
    assert_eq!(e.document().data_parts.len(), 2);
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(data_of(back.document()), data_of(e.document()), "the parts read back");
    let mut e = Editor::open(&edited_fixture("editor/merge-set/inv-10-output-director.docx", &[]), fonts()).expect("opens");
    assert!(!e.document().data_parts.is_empty(), "a part");
    let mut back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the read document, laid out alike");
    assert_eq!(data_of(back.document()), data_of(e.document()), "its part reads back");
}

// Tracked changes

/// The built document with a table, then edited with changes tracked through the editor by two authors: text inserted,
/// then deleted by the other author (an insertion deleted), other text deleted, text made bold, a paragraph centred,
/// the page turned landscape, a row inserted and another deleted, a cell shaded, the table's width set, two cells
/// merged, and a paragraph moved down; then tracking turned off.
fn tracked(fonts: &crate::font::Fonts) -> Editor {
    use serde_json::json;
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    at_end_of(&mut e, 4);
    changes(&mut e, json!({ "type": "insertTable", "rows": 3, "columns": 2 }));
    let cell = |e: &Editor, r: usize, c: usize| {
        let Block::Para(p) = &first_table(e.document()).rows[r].cells[c].blocks[0] else { panic!("a paragraph") };
        ParaId(p.id)
    };
    let at = |e: &mut Editor, r: usize, c: usize| {
        let p = cell(e, r, c);
        e.select_range(p, Unit(0), Unit(0), fonts);
    };
    at(&mut e, 0, 0);
    changes(&mut e, json!({ "type": "insertText", "value": "Cell" }));
    assert!(e.set_tracking(true), "tracking");
    e.set_author("Ada Lovelace", None);
    at_end_of(&mut e, 3);
    changes(&mut e, json!({ "type": "insertText", "value": " inserted" }));
    let p = ParaId(para(e.document(), 1).id);
    e.select_range(p, Unit(5), Unit(11), fonts);
    changes(&mut e, json!({ "type": "setBold", "value": true }));
    let p = ParaId(para(e.document(), 2).id);
    e.select_range(p, Unit(0), Unit(0), fonts);
    assert!(matches!(e.execute(C::SetAlignment(Alignment::Center), fonts), Outcome::Changed(_)), "centred");
    changes(&mut e, json!({ "type": "setOrientation", "value": "landscape" }));
    at(&mut e, 0, 0);
    changes(&mut e, json!({ "type": "setCellShading", "value": { "rgb": "#DDEBF7" } }));
    changes(&mut e, json!({ "type": "setTableWidth", "kind": "points", "value": 300.0 }));
    changes(&mut e, json!({ "type": "insertRows", "where": "below" }));
    e.set_author("Charles Babbage", None);
    let p = ParaId(para(e.document(), 3).id);
    e.select_range(p, Unit(5), Unit(14), fonts);
    changes(&mut e, json!({ "type": "delete", "direction": "forward" }));
    let p = ParaId(para(e.document(), 4).id);
    e.select_range(p, Unit(0), Unit(7), fonts);
    changes(&mut e, json!({ "type": "delete", "direction": "forward" }));
    at(&mut e, 3, 0);
    changes(&mut e, json!({ "type": "deleteRows" }));
    let (a, b) = (cell(&e, 2, 0), cell(&e, 2, 1));
    e.select_between((a, Unit(0)), (b, Unit(0)), fonts);
    changes(&mut e, json!({ "type": "mergeCells" }));
    // By the author whose change comes first, as reading numbers authors (and gives them their colours)
    e.set_author("Ada Lovelace", None);
    let p = ParaId(para(e.document(), 0).id);
    e.select_range(p, Unit(0), Unit(0), fonts);
    changes(&mut e, json!({ "type": "moveParagraphs", "value": "down" }));
    // Tracking off again: generating writes a new document's settings
    assert!(e.set_tracking(false), "tracking off");
    e.complete(fonts);
    e
}

/// The tracked document, generated: the schema check validates it.
pub(crate) fn generated_revisions_package() -> Vec<u8> {
    crate::docx::write::generate(tracked(fonts()).document()).expect("generates")
}

/// A tracked change's mark: what it does, its author by name, its date and its move (its id aside: each element a
/// revision writes has one of its own, so its elements read back as revisions of their own).
fn mark_of(d: &Document, m: &crate::docx::review::RevisionMark) -> String {
    let who = d.people.get(m.author).map_or("?", |p| &p.name);
    format!("{:?} {who} {:?} {:?}", m.kind, m.date.as_ref().map(|t| &t.raw), m.move_name)
}

/// Every tracked change in `d`, in order: each section's, then in the body, the headers and footers (as the sections
/// show them) and the notes each paragraph's, its mark's and its runs' (with their text), moves' range markers, and
/// each table's, row's and cell's, each with the formatting a change of properties records; then the moves' range
/// markers.
fn tracked_changes(d: &Document) -> Vec<String> {
    use crate::docx::review::RangeKind;
    let mut out = Vec::new();
    for s in &d.sections {
        if let Some(c) = &s.change {
            out.push(format!("section {} was {}x{}", mark_of(d, &c.mark), c.previous.page_w, c.previous.page_h));
        }
    }
    let run = |r: &Run, text: &str, out: &mut Vec<String>| {
        let m = |m: &Option<Rc<crate::docx::review::RevisionMark>>| m.as_ref().map(|m| mark_of(d, m));
        if !r.rev.is_empty() {
            let fmt = r.rev.fmt.as_ref().map(|f| {
                let p = &f.previous;
                format!(
                    "{} was bold {} italic {} size {} {:?}",
                    mark_of(d, &f.mark),
                    p.bold,
                    p.italic,
                    p.size,
                    p.direct.props().map(|p| (p.toggles, p.size))
                )
            });
            out.push(format!("{text:?} ins {:?} del {:?} fmt {fmt:?}", m(&r.rev.ins), m(&r.rev.del)));
        }
    };
    fn blocks<'b>(bs: &'b [Block], out: &mut Vec<&'b Block>) {
        for b in bs {
            out.push(b);
            if let Block::Table(t) = b {
                t.rows.iter().flat_map(|r| &r.cells).for_each(|c| blocks(&c.blocks, out));
            }
        }
    }
    let mut all = Vec::new();
    d.sections.iter().for_each(|s| blocks(&s.blocks, &mut all));
    let shown = d.sections.iter().flat_map(|s| s.headers.iter().chain(&s.footers)).flatten();
    let mut seen = Vec::new();
    for id in shown {
        if !seen.contains(id) {
            seen.push(*id);
            blocks(&d.stories[id], &mut all);
        }
    }
    for notes in [&d.footnotes, &d.endnotes] {
        let mut ids: Vec<_> = notes.keys().collect();
        ids.sort();
        ids.into_iter().for_each(|k| blocks(&notes[k], &mut all));
    }
    let mut moves = Vec::new();
    for b in all {
        match b {
            Block::Para(p) => {
                if let Some(c) = &p.style.change {
                    let was = &c.previous;
                    let numbering = c.numbering_change.as_ref().map(|f| f.payload.clone());
                    out.push(format!(
                        "para {} was {:?} {} {:?} {} {numbering:?}",
                        mark_of(d, &c.mark),
                        was.jc,
                        was.ind_left,
                        was.style_id,
                        c.properties
                    ));
                }
                run(&p.mark, "¶", &mut out);
                for i in &p.inlines {
                    match i {
                        // An end by its id: a moved paragraph mark's is after it, at the next paragraph's start
                        Inline::Range(r) if matches!(r.kind, RangeKind::MoveFromStart | RangeKind::MoveToStart) => {
                            moves.push(format!("{:?} {} {:?}", r.kind, r.id, r.name));
                        }
                        Inline::Range(r) if matches!(r.kind, RangeKind::MoveFromEnd | RangeKind::MoveToEnd) => {
                            moves.push(format!("{:?} {}", r.kind, r.id))
                        }
                        Inline::Text(t, r) if !t.is_empty() => run(r, t, &mut out),
                        Inline::Text(..) => {}
                        _ => {
                            if let Some(r) = i.run() {
                                run(r, "", &mut out);
                            }
                        }
                    }
                }
            }
            Block::Table(t) => {
                let change = |c: &crate::docx::review::TableChange| format!("{} was {:?}", mark_of(d, &c.mark), c.previous);
                out.extend(t.change.as_deref().map(|c| format!("table {}", change(c))));
                out.extend(t.grid_change.as_ref().map(|g| format!("grid {} was {:?}", mark_of(d, &g.mark), g.previous)));
                for r in &t.rows {
                    for (what, m) in [("row ins", &r.rev.ins), ("row del", &r.rev.del)] {
                        out.extend(m.as_ref().map(|m| format!("{what} {}", mark_of(d, m))));
                    }
                    for (what, c) in [("row", &r.rev.change), ("exceptions", &r.rev.ex_change)] {
                        out.extend(c.as_deref().map(|c| format!("{what} {}", change(c))));
                    }
                    for c in &r.cells {
                        out.extend(c.rev.structural.as_ref().map(|(m, k)| format!("cell {} {k:?}", mark_of(d, m))));
                        out.extend(c.rev.change.as_deref().map(|c| format!("cell {}", change(c))));
                    }
                }
            }
        }
    }
    out.append(&mut moves);
    out
}

/// Generates `e`'s document and reads it back: the same document, laid out alike, with the same tracked changes, and
/// what the original and the document with no markup show laid out alike too.
fn revisions_read_back(e: &mut Editor) -> Editor {
    use crate::docx::review::MarkupView;
    let fonts = fonts();
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(tracked_changes(back.document()), tracked_changes(e.document()), "the same tracked changes");
    for view in [MarkupView::Original, MarkupView::NoMarkup] {
        let pages = |e: &mut Editor| {
            e.set_markup_view(view);
            crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts), e.document())
        };
        assert_eq!(pages(e), pages(&mut back), "{view:?}");
        e.set_markup_view(MarkupView::All);
    }
    back
}

#[test]
fn built_tracked_changes_generate_a_package_that_reads_back_the_same() {
    use crate::docx::review::{MarkKind, PreviousProps};
    let mut e = tracked(fonts());
    let changes = tracked_changes(e.document());
    let has = |what: &str| changes.iter().any(|c| c.contains(what));
    for what in [
        "section ",
        "\"¶\"",
        "ins Some(\"Insert",
        "del Some(\"Delete",
        "fmt Some(\"Format",
        "para Format",
        "MoveFrom",
        "MoveTo",
        "MoveFromStart",
        "MoveToEnd",
        "row ins",
        "row del",
        "cell Format",
        "table Format",
    ] {
        assert!(has(what), "{what}: {changes:#?}");
    }
    // An insertion deleted by another author
    assert!(
        changes.iter().any(|c| c.contains("Insert") && c.contains("Ada Lovelace") && c.contains("Delete") && c.contains("Charles Babbage")),
        "{changes:#?}"
    );
    let t = first_table(e.document());
    assert!(matches!(t.change.as_ref().and_then(|c| c.previous.as_ref()), Some(PreviousProps::Table { .. })));
    let moved = |d: &Document| {
        all_paras(&d.sections[0].blocks)
            .iter()
            .flat_map(|p| p.inlines.iter().filter_map(Inline::run))
            .filter(|r| r.rev.ins.as_ref().is_some_and(|m| m.kind == MarkKind::MoveTo))
            .count()
    };
    assert!(moved(e.document()) > 0, "moved text");
    let back = revisions_read_back(&mut e);
    assert_eq!(moved(back.document()), moved(e.document()));
    // Generated again from what was read
    crate::docx::write::generate(back.document()).expect("generates again");
}

/// The review fixtures read through the editor, in a new document's settings (generating writes no others): each
/// generates a package with the same tracked changes, laid out alike in every view.
#[test]
fn review_fixtures_generate_packages_with_their_tracked_changes() {
    let fonts = fonts();
    let new = built();
    let rules = new.definitions.as_ref().expect("styles").cascade().rules;
    let mut generated = 0;
    for name in ["CELLS", "LARGE", "MALFORMED", "MARKS", "MOVES", "RUNS", "SECTIONS", "TABLES"] {
        let read = super::open(&format!("review/FX-REVIEW-{name}.docx"));
        let mut doc = read.document().clone();
        assert!(!tracked_changes(&doc).is_empty(), "{name} has tracked changes");
        doc.settings = new.settings.clone();
        if let Some(res) = &mut doc.definitions {
            Rc::make_mut(res).set_rules(rules);
        }
        let mut e = Editor::with_document(doc, fonts);
        e.complete(fonts);
        revisions_read_back(&mut e);
        generated += 1;
    }
    assert_eq!(generated, 8);
}

// Fields and text objects

/// The built document with fields and text objects inserted through the editor, with no XML behind them: a formula
/// with its result, a locked author field, a text form field, a check box and a drop-down, a hyperlink, a symbol in a
/// symbol font, an alignment tab with a leader, a page number in the footer, and a table of contents (a field across
/// paragraphs, kept as its edges).
fn with_fields() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    at_end_of(&mut e, 1);
    changes(&mut e, json!({ "type": "insertField", "code": "= 2 + 3 \\# \"0.0\"", "display": "5.0" }));
    at_end_of(&mut e, 1);
    changes(&mut e, json!({ "type": "insertField", "code": "AUTHOR", "display": "Ada" }));
    let p = ParaId(para(e.document(), 1).id);
    let end = Unit(para(e.document(), 1).inlines.iter().map(|i| i.units()).sum::<usize>() as u32);
    e.select_range(p, Unit(end.0 - 3), end, fonts);
    assert!(matches!(e.execute(C::SetFieldsLocked(crate::api::command::FieldsLocked { locked: true, ids: None }), fonts), Outcome::Changed(_)));
    for kind in ["text", "checkBox", "dropDown"] {
        at_end_of(&mut e, 2);
        changes(&mut e, json!({ "type": "insertFormField", "value": kind }));
    }
    at_end_of(&mut e, 3);
    changes(&mut e, json!({ "type": "insertHyperlink", "address": "https://example.com/", "text": "a link" }));
    at_end_of(&mut e, 3);
    changes(&mut e, json!({ "type": "insertSymbol", "char": "\u{F0E0}", "font": "Wingdings" }));
    at_end_of(&mut e, 4);
    changes(&mut e, json!({ "type": "insertAlignmentTab", "alignment": "right", "relativeTo": "margin", "leader": "dots" }));
    at_end_of(&mut e, 4);
    changes(&mut e, json!({ "type": "insertText", "value": "right" }));
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertPageNumber", "format": "page", "where": "footer" }));
    let p = ParaId(para(e.document(), 0).id);
    e.select_range(p, Unit(0), Unit(0), fonts);
    changes(&mut e, json!({ "type": "insertTableOfContents" }));
    e.complete(fonts);
    e
}

/// The built document with fields and text objects, generated: the schema check validates it.
pub(crate) fn generated_fields_package() -> Vec<u8> {
    crate::docx::write::generate(with_fields().document()).expect("generates")
}

/// A run's formatting as layout draws it, in brief.
fn look_of(r: &Run) -> String {
    format!("{} {} {} {} {:?} {:?} {:?}", r.ascii, r.size, r.bold, r.italic, r.underline, r.color, r.style_id)
}

/// Every field marker, code and edge, symbol, absolute tab, date block, ruby and foreign content in `d`'s stories, by
/// paragraph in document order, each with its settings and formatting; fields by the order they begin in, a locked one
/// with no kind to evaluate.
fn text_objects(d: &Document) -> Vec<String> {
    let mut stories: Vec<&[Block]> = d.sections.iter().map(|s| s.blocks.as_slice()).collect();
    let mut ids: Vec<_> = d.stories.keys().collect();
    ids.sort_by_key(|id| id.0);
    stories.extend(ids.into_iter().map(|id| d.stories[id].as_slice()));
    let mut fields: Vec<crate::docx::model::FieldId> = Vec::new();
    let mut out = Vec::new();
    for p in stories.into_iter().flat_map(all_paras) {
        let mut n = |id| match fields.iter().position(|f| *f == id) {
            Some(k) => k,
            None => {
                fields.push(id);
                fields.len() - 1
            }
        };
        let mut code: Option<String> = None;
        for i in &p.inlines {
            out.push(match i {
                Inline::FieldBegin { id, kind, lock, dirty, form, run, .. } => {
                    code = Some(String::new());
                    // A locked field shows its result
                    let kind = kind.as_ref().filter(|_| !*lock || form.is_some());
                    format!("begin {} {kind:?} {lock} {dirty} {:?} {}", n(*id), form.as_ref().map(|f| &f.data), look_of(run))
                }
                Inline::Text(t, _) => {
                    if let Some(c) = &mut code {
                        c.push_str(t);
                    }
                    continue;
                }
                Inline::FieldSep { id, run } => format!("code {:?} sep {} {}", code.take(), n(*id), look_of(run)),
                Inline::FieldEnd { id, run } => format!("end {} {}", n(*id), look_of(run)),
                Inline::FieldEdge { edge, run } => format!("edge {:?} {}", edge.kind, look_of(run)),
                Inline::Sym { ch, font, run, control: None } => format!("symbol {ch:?} {font} {}", look_of(run)),
                Inline::PTab(t, run) => format!("tab {t:?} {}", look_of(run)),
                Inline::DateBlock(name, _, run) => format!("date {name} {}", look_of(run)),
                Inline::Ruby(r, run) => {
                    let runs = |v: &[(String, Run)]| v.iter().map(|(t, r)| format!("{t} {}", look_of(r))).collect::<Vec<_>>();
                    format!("ruby {:?} {:?} {} {} {:?} {}", runs(&r.base), runs(&r.text), r.align, r.raise, r.size, look_of(run))
                }
                Inline::Foreign(f) => format!("foreign {}", f.payload),
                _ => continue,
            });
        }
    }
    out
}

#[test]
fn built_fields_generate_a_package_that_reads_back_the_same() {
    let fonts = fonts();
    let mut e = with_fields();
    let objects = text_objects(e.document());
    for what in
        ["begin 0", "Some(Formula", "None true false", "FORMTEXT", "CheckBox", "DropDown", "HYPERLINK", "tab PTab", "PAGE", "edge Start", "edge End"]
    {
        assert!(objects.iter().any(|o| o.contains(what)), "{what}: {objects:#?}");
    }
    let (bytes, dropped) = crate::docx::write::generate_reporting(e.document()).expect("generates");
    assert!(dropped.is_empty(), "{dropped:?}");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(text_objects(back.document()), objects, "the same fields and text objects");
    crate::docx::write::generate(back.document()).expect("generates again");
}

/// A document read with what no command makes: date blocks, a page number element, a symbol, a ruby with formatted base text
/// and annotation, an equation, and a subdocument, which names its part by relationship. Generated, all but the
/// subdocument read back, which is reported as left out.
#[test]
fn read_text_objects_generate_a_package_that_reads_back_the_same() {
    let fonts = fonts();
    let m = "http://schemas.openxmlformats.org/officeDocument/2006/math";
    let body = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Today is </w:t></w:r><w:r><w:rPr><w:i/></w:rPr><w:dayLong/></w:r><w:r><w:monthShort/></w:r>"#,
        r#"<w:r><w:t xml:space="preserve">, page </w:t></w:r><w:r><w:rPr><w:b/></w:rPr><w:pgNum/></w:r><w:r><w:rPr><w:color w:val="C00000"/></w:rPr><w:sym w:font="Wingdings" w:char="F0E0"/></w:r></w:p>"#,
        r#"<w:p><w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="distributeSpace"/><w:hps w:val="10"/><w:hpsRaise w:val="18"/><w:hpsBaseText w:val="20"/><w:lid w:val="ja-JP"/></w:rubyPr>"#,
        r#"<w:rt><w:r><w:rPr><w:sz w:val="10"/></w:rPr><w:t>かん</w:t></w:r></w:rt><w:rubyBase><w:r><w:rPr><w:b/></w:rPr><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r></w:p>"#,
        r#"<w:p><w:r><w:t xml:space="preserve">So </w:t></w:r><m:oMath><m:r><m:t>x</m:t></m:r></m:oMath><w:subDoc r:id="rId99"/></w:p>"#,
    );
    // The main part's root binds the equation's namespace
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(with_strong_style(body))).expect("a package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for k in 0..z.len() {
        let mut f = z.by_index(k).expect("an entry");
        let name = f.name().expect("a name").to_string();
        let mut data = String::new();
        f.read_to_string(&mut data).expect("text");
        if name == "word/document.xml" {
            data = data.replacen("<w:document ", &format!("<w:document xmlns:m=\"{m}\" "), 1);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("writes");
        out.write_all(data.as_bytes()).expect("writes");
    }
    let mut e = Editor::open(&out.finish().expect("writes").into_inner(), fonts).expect("reads");
    let objects = text_objects(e.document());
    for what in ["date dayLong", "date monthShort", "Some(PgNum)", "symbol '\\u{f0e0}' Wingdings", "ruby", "foreign <m:oMath", "foreign <w:subDoc"] {
        assert!(objects.iter().any(|o| o.contains(what)), "{what}: {objects:#?}");
    }
    let (bytes, dropped) = crate::docx::write::generate_reporting(e.document()).expect("generates");
    assert_eq!(dropped.len(), 1, "{dropped:?}");
    assert!(dropped[0].0 == crate::docx::diagnostics::WarningCode::UnsupportedElement && dropped[0].1.contains("subDoc"), "{dropped:?}");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    let kept: Vec<String> = objects.iter().filter(|o| !o.contains("subDoc")).cloned().collect();
    let read: Vec<String> = text_objects(back.document());
    assert_eq!(read.len(), kept.len(), "{read:#?}");
    // The equation declares the namespace it uses, which the new package's main part doesn't bind
    let kept: Vec<String> = kept.iter().map(|o| o.replacen("<m:oMath", &format!("<m:oMath xmlns:m=\"{m}\""), 1)).collect();
    assert_eq!(read, kept);
    let text = |e: &mut Editor| crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts), e.document());
    assert_eq!(text(&mut e), text(&mut back), "laid out alike");
}

/// `pkg` with a web settings part holding `divs` (its `w:div` elements).
fn with_divisions(pkg: Vec<u8>, divs: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(pkg)).expect("a package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for k in 0..z.len() {
        let mut f = z.by_index(k).expect("an entry");
        let name = f.name().expect("a name").to_string();
        let mut data = String::new();
        f.read_to_string(&mut data).expect("text");
        if name == "word/_rels/document.xml.rels" {
            let rel = r#"<Relationship Id="rIdWeb" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/webSettings" Target="webSettings.xml"/>"#;
            data = data.replacen("</Relationships>", &format!("{rel}</Relationships>"), 1);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("writes");
        out.write_all(data.as_bytes()).expect("writes");
    }
    let w = crate::docx::xml::W;
    out.start_file("word/webSettings.xml", zip::write::SimpleFileOptions::default()).expect("writes");
    out.write_all(format!(r#"<w:webSettings xmlns:w="{w}"><w:divs>{divs}</w:divs></w:webSettings>"#).as_bytes()).expect("writes");
    out.finish().expect("writes").into_inner()
}

/// Each paragraph of `d`'s body (its tables' too), its frame (its own, its anchor lock and the one it resolves to) and
/// its division, with the formatting the divisions around it give it; each row's division; and the divisions.
fn frames_and_divisions(d: &Document) -> Vec<String> {
    let mut out: Vec<String> = all_paras(&d.sections[0].blocks)
        .into_iter()
        .map(|p| {
            let own = p.style.direct.get();
            let s = p.div.as_ref().map_or(&p.style, |e| e.over(&p.style));
            format!(
                "{:?} {:?} {:?} {:?} {} {} {} {} {:?}",
                own.frame, own.frame_locked, p.style.frame, p.style.div, s.ind_left, s.ind_right, s.space_before, s.space_after, s.div_boxes
            )
        })
        .collect();
    for b in &d.sections[0].blocks {
        if let Block::Table(t) = b {
            out.extend(t.rows.iter().map(|r| format!("row {:?} {:?}", r.direct.get().division, r.div)));
        }
    }
    let mut divs: Vec<_> = d.definitions.as_deref().expect("styles").cascade().divisions.iter().map(|(id, v)| format!("{id} {v:?}")).collect();
    divs.sort();
    out.extend(divs);
    out
}

/// A document read with HTML divisions, nested and bordered (one in a theme colour), around paragraphs and a table's
/// row, and a frame paragraph that stays in the flow (anchored to the text, last in the body) with its anchor locked.
fn divided() -> Editor {
    let divs = concat!(
        r#"<w:div w:id="7"><w:marLeft w:val="1440"/><w:marRight w:val="720"/><w:marTop w:val="240"/><w:marBottom w:val="120"/>"#,
        r#"<w:divBdr><w:top w:val="single" w:sz="12" w:space="6" w:color="1F4E79" w:themeColor="accent1" w:themeShade="80"/><w:bottom w:val="double" w:sz="4" w:space="1" w:color="FF0000"/></w:divBdr>"#,
        r#"<w:divsChild><w:div w:id="8"><w:marLeft w:val="360"/><w:marRight w:val="0"/><w:marTop w:val="0"/><w:marBottom w:val="0"/></w:div></w:divsChild></w:div>"#,
        r#"<w:div w:id="9"><w:marLeft w:val="-180"/><w:marRight w:val="180"/><w:marTop w:val="60"/><w:marBottom w:val="60"/></w:div>"#,
    );
    let body = concat!(
        r#"<w:p><w:r><w:t>Before.</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:divId w:val="7"/></w:pPr><w:r><w:t>In the outer division.</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:divId w:val="8"/></w:pPr><w:r><w:t>In the inner one.</w:t></w:r></w:p>"#,
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:trPr><w:divId w:val="8"/></w:trPr><w:tc><w:p><w:r><w:t>A row in it.</w:t></w:r></w:p></w:tc></w:tr></w:tbl>"#,
        r#"<w:p><w:pPr><w:divId w:val="9"/></w:pPr><w:r><w:t>In another.</w:t></w:r></w:p>"#,
        r#"<w:p><w:pPr><w:framePr w:w="2880" w:hSpace="180" w:wrap="around" w:vAnchor="text" w:hAnchor="page" w:x="1500" w:y="200" w:anchorLock="1"/></w:pPr><w:r><w:t>In a frame.</w:t></w:r></w:p>"#,
    );
    Editor::open(&with_divisions(with_strong_style(body), divs), fonts()).expect("reads")
}

/// The document with divisions and a frame, generated: the schema check validates it.
pub(crate) fn generated_divisions_package() -> Vec<u8> {
    crate::docx::write::generate(divided().document()).expect("generates")
}

/// Generated, the divisions are written in a new web settings part, and the divisions and the frame read back the same.
#[test]
fn divisions_and_frames_generate_a_package_that_reads_back_the_same() {
    let fonts = fonts();
    let mut e = divided();
    let held = frames_and_divisions(e.document());
    assert!(held.iter().any(|h| h.contains("Some(true) Some(FramePr")), "a frame in the flow, locked: {held:#?}");
    assert!(held.iter().any(|h| h.starts_with("row Some(8)")), "{held:#?}");
    assert!(held.iter().any(|h| h.contains("Accent(1)")), "{held:#?}");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).expect("a package");
    assert!(z.by_name("word/webSettings.xml").is_ok(), "a web settings part");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(frames_and_divisions(back.document()), held, "the same frames and divisions");
}

/// Division margins that are no whole number of twips (a universal measure, a fraction of a twip) generate as they
/// are, and read back the same.
#[test]
fn division_margins_off_whole_twips_generate_as_they_are() {
    let divs = r#"<w:div w:id="7"><w:marLeft w:val="2.5cm"/><w:marRight w:val="1417.5"/><w:marTop w:val="240"/><w:marBottom w:val="0.3in"/></w:div>"#;
    let body = r#"<w:p><w:pPr><w:divId w:val="7"/></w:pPr><w:r><w:t>In the division.</w:t></w:r></w:p>"#;
    let e = Editor::open(&with_divisions(with_strong_style(body), divs), fonts()).expect("reads");
    let held = frames_and_divisions(e.document());
    let back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts()).expect("reads back");
    assert_eq!(frames_and_divisions(back.document()), held, "the same divisions");
}

/// A section whose settings hold what the model doesn't type (a paper tray, right-to-left order, and printer settings
/// named by relationship), with a line grid and the gutter on the right, and a tracked change whose earlier settings
/// hold others and another grid.
fn with_kept_settings() -> Editor {
    let body = concat!(
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="360"/>"#,
        r#"<w:paperSrc w:first="1" w:other="2"/><w:bidi/><w:rtlGutter/><w:docGrid w:type="lines" w:linePitch="360"/><w:printerSettings r:id="rId99"/>"#,
        r#"<w:sectPrChange w:id="1" w:author="A" w:date="2024-01-01T00:00:00Z"><w:sectPr><w:pgSz w:w="15840" w:h="12240" w:orient="landscape"/>"#,
        r#"<w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/><w:paperSrc w:first="3"/><w:docGrid w:type="lines" w:linePitch="400"/></w:sectPr></w:sectPrChange>"#,
        r#"</w:sectPr></w:pPr><w:r><w:t>First section</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#,
    );
    Editor::open(&with_strong_style(body), fonts()).expect("reads")
}

/// A tracked section change whose earlier settings differ from the section's in what only an edit writes (page
/// numbering, the break, vertical alignment, line numbers, the notes' numbering) generates with them as they were.
#[test]
fn a_section_change_s_earlier_settings_generate_whole() {
    let body = concat!(
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>"#,
        r#"<w:sectPrChange w:id="1" w:author="A" w:date="2024-01-01T00:00:00Z"><w:sectPr><w:footnotePr><w:numFmt w:val="lowerRoman"/></w:footnotePr><w:type w:val="continuous"/>"#,
        r#"<w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>"#,
        r#"<w:lnNumType w:countBy="5" w:start="1" w:restart="newPage"/><w:pgNumType w:fmt="upperRoman" w:start="7"/><w:vAlign w:val="center"/></w:sectPr></w:sectPrChange>"#,
        r#"</w:sectPr></w:pPr><w:r><w:t>First section</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#,
    );
    let e = Editor::open(&with_strong_style(body), fonts()).expect("reads");
    let earlier = |d: &Document| d.sections[0].change.as_deref().map(|c| c.previous.clone()).expect("a tracked change");
    let was = earlier(e.document());
    assert_eq!((was.pg_start, was.pg_fmt.as_deref()), (Some(7), Some("upperRoman")), "read");
    let back = crate::docx::read(&crate::docx::write::generate(e.document()).expect("generates")).expect("reads back");
    let now = earlier(&back);
    assert_eq!((now.pg_start, &now.pg_fmt, &now.chapter), (was.pg_start, &was.pg_fmt, &was.chapter), "page numbering");
    assert_eq!((now.break_kind, now.v_align, now.line_numbers.is_some()), (was.break_kind, was.v_align, was.line_numbers.is_some()));
    assert_eq!(now.notes, was.notes, "the notes' numbering");
    let current = back.sections[0].page();
    assert_eq!((current.pg_start, current.pg_fmt.as_deref()), (None, None), "the section's own numbering as it is");
}

/// A document grid of lines and characters generates, and saves with its line pitch edited, as one `w:docGrid` with
/// its type and character pitch, in the section and before its tracked change alike.
#[test]
fn a_character_grid_generates_and_saves_with_its_type_and_pitch() {
    use crate::docx::model::{CharGrid, CharGridKind};
    let body = concat!(
        r#"<w:p><w:pPr><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>"#,
        r#"<w:docGrid w:type="linesAndChars" w:linePitch="360" w:charSpace="4096"/>"#,
        r#"<w:sectPrChange w:id="1" w:author="A" w:date="2024-01-01T00:00:00Z"><w:sectPr><w:pgSz w:w="12240" w:h="15840"/>"#,
        r#"<w:docGrid w:type="snapToChars" w:linePitch="400" w:charSpace="-1024"/></w:sectPr></w:sectPrChange>"#,
        r#"</w:sectPr></w:pPr><w:r><w:t>First section</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>"#,
    );
    let grids = |d: &Document| {
        let s = &d.sections[0];
        let c = s.change.as_deref().expect("a tracked change");
        (s.line_grid, s.char_grid, c.previous_grid.0, c.previous_chars)
    };
    let doc_grids = |b: &[u8]| {
        let xml = crate::docx::package::read(b, &[], "word/document.xml").expect("reads").expect("a main part");
        let dom = roxmltree::Document::parse(&xml).expect("well-formed");
        let w = crate::docx::xml::W;
        let sect = dom.descendants().find(|n| n.has_tag_name((w, "sectPr"))).expect("a section");
        let grids = |n: roxmltree::Node| {
            n.children()
                .filter(|g| g.has_tag_name((w, "docGrid")))
                .map(|g| (g.attribute((w, "type")).map(str::to_string), g.attribute((w, "charSpace")).map(str::to_string)))
                .collect::<Vec<_>>()
        };
        let earlier = sect.descendants().find(|n| n.has_tag_name((w, "sectPrChange"))).and_then(|c| c.first_element_child()).map(grids);
        (grids(sect), earlier)
    };
    let e = Editor::open(&with_strong_style(body), fonts()).expect("reads");
    let read = grids(e.document());
    let chars = |kind, space| CharGrid { kind: Some(kind), space: Some(space) };
    assert_eq!((read.1, read.3), (chars(CharGridKind::LinesAndChars, 4096), chars(CharGridKind::SnapToChars, -1024)), "read");
    let generated = crate::docx::write::generate(e.document()).expect("generates");
    assert_eq!(grids(&crate::docx::read(&generated).expect("reads back")), read, "generated");
    let one = |ty: &str, space: &str| vec![(Some(ty.to_string()), Some(space.to_string()))];
    assert_eq!(doc_grids(&generated), (one("linesAndChars", "4096"), Some(one("snapToChars", "-1024"))), "one grid each");
    // Its line pitch edited, then its character pitch taken off
    for space in [Some(4096), None] {
        let (mut doc, mut docx) = crate::docx::read_editable(&with_strong_style(body)).expect("reads");
        doc.sections[0].line_grid = Some(300 * 2048 / 10);
        doc.sections[0].char_grid.space = space;
        docx.edited_sections.insert(0);
        let saved = crate::docx::write::save(&doc, &docx).expect("saves");
        let back = crate::docx::read(&saved).expect("reads back");
        assert_eq!((back.sections[0].line_grid, back.sections[0].char_grid), (doc.sections[0].line_grid, doc.sections[0].char_grid), "{space:?}");
        let (now, _) = doc_grids(&saved);
        assert_eq!(now, vec![(Some("linesAndChars".to_string()), space.map(|v| v.to_string()))], "one grid, {space:?}");
    }
}

/// A ruby with no annotation size of its own generates with the `w:hps` and `w:hpsBaseText` the schema requires: its
/// annotation's size where that lays it out alike, else it isn't generated.
#[test]
fn a_ruby_with_no_size_of_its_own_generates_with_its_annotation_s() {
    let ruby = |align: &str, sizes: [u32; 2]| {
        let rt: String = sizes.iter().map(|s| format!(r#"<w:r><w:rPr><w:sz w:val="{s}"/></w:rPr><w:t>か</w:t></w:r>"#)).collect();
        let body = format!(
            r#"<w:p><w:r><w:ruby><w:rubyPr><w:rubyAlign w:val="{align}"/><w:hpsRaise w:val="18"/><w:lid w:val="ja-JP"/></w:rubyPr><w:rt>{rt}</w:rt><w:rubyBase><w:r><w:rPr><w:sz w:val="20"/></w:rPr><w:t>漢</w:t></w:r></w:rubyBase></w:ruby></w:r></w:p>"#
        );
        Editor::open(&with_strong_style(&body), fonts()).expect("reads")
    };
    let size = |d: &Document| {
        let Some(Inline::Ruby(r, _)) = para(d, 0).inlines.iter().find(|i| matches!(i, Inline::Ruby(..))) else { panic!("a ruby") };
        r.size
    };
    for (align, sizes) in [("distributeSpace", [10, 12]), ("rightVertical", [10, 10])] {
        let e = ruby(align, sizes);
        assert_eq!(size(e.document()), None, "read with none");
        let bytes = crate::docx::write::generate(e.document()).unwrap_or_else(|x| panic!("{align}: {x}"));
        let xml = crate::docx::package::read(&bytes, &[], "word/document.xml").expect("reads").expect("a main part");
        assert!(xml.contains(r#"<w:hps w:val="10"/>"#) && xml.contains(r#"<w:hpsBaseText w:val="20"/>"#), "{align}: {xml}");
        assert_eq!(size(&crate::docx::read(&bytes).expect("reads back")), Some(5.0), "{align}");
    }
    let e = ruby("rightVertical", [10, 12]);
    assert!(matches!(crate::docx::write::generate(e.document()), Err(GenerateError::Unsupported(_))), "no one size lays it out alike");
}

/// The section with settings the model doesn't type, generated: the schema check validates it.
pub(crate) fn generated_kept_settings_package() -> Vec<u8> {
    crate::docx::write::generate(with_kept_settings().document()).expect("generates")
}

/// Generated, the section and its tracked change read back with their settings, but the printer settings, which are
/// reported as left out.
#[test]
fn a_section_s_kept_settings_generate_in_it_and_before_its_change() {
    let fonts = fonts();
    let mut e = with_kept_settings();
    let settings = |d: &Document| {
        let s = &d.sections[0];
        let kept = |k: &[crate::docx::model::Foreign]| k.iter().map(|f| f.payload.to_string()).collect::<Vec<_>>();
        let c = s.change.as_deref().expect("a tracked change");
        (kept(&s.kept), s.line_grid, s.rtl_gutter, kept(&c.previous_kept), c.previous_grid)
    };
    let (kept, grid, rtl, earlier, earlier_grid) = settings(e.document());
    assert_eq!(kept, [r#"<w:paperSrc w:first="1" w:other="2"/>"#, "<w:bidi/>", r#"<w:printerSettings r:id="rId99"/>"#]);
    assert_eq!(earlier, [r#"<w:paperSrc w:first="3"/>"#]);
    assert!(grid.is_some() && rtl && earlier_grid.0.is_some() && earlier_grid.0 != grid && !earlier_grid.1, "{grid:?} {earlier_grid:?}");
    let (bytes, dropped) = crate::docx::write::generate_reporting(e.document()).expect("generates");
    assert!(dropped.len() == 1 && dropped[0].1.contains("printerSettings"), "{dropped:?}");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(settings(back.document()), (kept[..2].to_vec(), grid, rtl, earlier, earlier_grid), "the same settings, but the printer's");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    crate::docx::write::generate(back.document()).expect("generates again");
}

// Drawing

/// The test fixture `name` (`tests/fixtures`) read through the editor.
fn fixture(name: &str) -> Editor {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
    Editor::open(&std::fs::read(&path).expect("the fixture"), fonts()).expect("reads")
}

/// The built document with shapes made through the shape commands, with no XML behind them: a decorative star in a
/// gradient, shadowed and holding text; a text box holding text; an outlined rectangle and an ellipse grouped; and a
/// hexagon in line with text.
fn with_shapes() -> Editor {
    use serde_json::json;
    let fonts = fonts();
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    let typed = |e: &mut Editor, text: &str| assert!(matches!(e.execute(C::InsertText(text.into()), fonts), Outcome::Changed(_)), "{text}");
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertShape", "preset": "star5", "width": 96.0, "height": 72.0 }));
    let stops = json!([{ "colour": { "theme": "accent1" }, "position": 0.0 }, { "colour": { "rgb": "#FFFFFF" }, "position": 1.0 }]);
    changes(&mut e, json!({ "type": "setShapeFill", "value": { "type": "gradient", "kind": "linear", "angle": 45.0, "stops": stops } }));
    let shadow = json!({ "align": "bottomLeft", "blur": 4.5, "colour": { "rgb": "#000000" }, "direction": 45.0, "distance": 3.5,
        "rotateWithShape": false, "scaleX": 1.0, "scaleY": 1.0, "skewX": 0.0, "skewY": 0.0 });
    changes(&mut e, json!({ "type": "setShapeEffects", "outerShadow": shadow }));
    changes(&mut e, json!({ "type": "setShapeText", "anchor": "bottom" }));
    changes(&mut e, json!({ "type": "setAltText", "text": "", "decorative": true }));
    typed(&mut e, "Star");
    at_end_of(&mut e, 1);
    assert!(matches!(e.execute(C::InsertTextBox, fonts), Outcome::Changed(_)), "a text box");
    typed(&mut e, "Boxed");
    at_end_of(&mut e, 2);
    changes(&mut e, json!({ "type": "insertShape", "preset": "rect", "width": 48.0, "height": 36.0 }));
    changes(&mut e, json!({ "type": "setShapeFill", "value": { "type": "solid", "colour": { "rgb": "#70AD47" } } }));
    changes(&mut e, json!({ "type": "setShapeLine", "width": 2.5, "dash": "sysDot" }));
    let rect = e.selected_floats()[0].0;
    at_end_of(&mut e, 2);
    changes(&mut e, json!({ "type": "insertShape", "preset": "ellipse", "width": 36.0, "height": 36.0 }));
    changes(
        &mut e,
        json!({ "type": "setObjectPosition", "horizontal": { "relativeTo": "margin", "offset": 200.0 }, "vertical": { "relativeTo": "paragraph", "offset": 0.0 } }),
    );
    let ellipse = e.selected_floats()[0].0;
    for (f, extend) in [(rect, false), (ellipse, true)] {
        let select: Command =
            serde_json::from_value(json!({ "type": "selectObject", "object": { "float": f.to_string() }, "extend": extend })).expect("a command");
        e.execute(select, fonts);
    }
    assert_eq!(e.selected_floats().len(), 2, "the rectangle and the ellipse");
    changes(&mut e, json!({ "type": "groupObjects" }));
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertShape", "preset": "hexagon", "width": 24.0, "height": 24.0 }));
    changes(&mut e, json!({ "type": "setObjectWrap", "value": "inline" }));
    e.complete(fonts);
    e
}

/// The built document with shapes, generated: the schema check validates it.
pub(crate) fn generated_drawing_package() -> Vec<u8> {
    crate::docx::write::generate(with_shapes().document()).expect("generates")
}

/// `d`'s body, then each header and footer its sections show, in order.
fn drawn_stories(d: &Document) -> Vec<&[Block]> {
    let mut stories: Vec<&[Block]> = d.sections.iter().map(|s| s.blocks.as_slice()).collect();
    stories
        .extend(d.sections.iter().flat_map(|s| s.headers.iter().chain(&s.footers)).flatten().filter_map(|id| d.stories.get(id)).map(Vec::as_slice));
    stories
}

/// Each drawing in `d`'s stories, in order: an inline object's or a float's shape tree, its parts' boxes and its
/// story's text, but the ids reading gives them, with its images (its pictures' and its picture fills').
fn drawings(d: &Document) -> Vec<(Option<crate::drawing::Shape>, Vec<[f64; 4]>, String, Vec<Vec<u8>>)> {
    fn bare(s: &crate::drawing::Shape, images: &mut Vec<crate::docx::ResourceId>) -> crate::drawing::Shape {
        let mut s = s.clone();
        s.nv.id = 0;
        fn fill(f: &mut Option<crate::drawing::paint::Fill>, images: &mut Vec<crate::docx::ResourceId>) {
            if let Some(crate::drawing::paint::Fill::Blip(b)) = f {
                images.extend(b.image.take());
            }
        }
        fn walk(s: &mut crate::drawing::Shape, images: &mut Vec<crate::docx::ResourceId>) {
            match &mut s.kind {
                crate::drawing::ShapeKind::Pic(p) => images.extend(p.blip.image.take()),
                crate::drawing::ShapeKind::Sp(sp) => {
                    fill(&mut sp.fill, images);
                    if let Some(l) = &mut sp.line {
                        fill(&mut l.fill, images);
                    }
                }
                crate::drawing::ShapeKind::Group(g) => {
                    fill(&mut g.fill, images);
                    g.children.iter_mut().for_each(|c| walk(c, images));
                }
                crate::drawing::ShapeKind::Raw(_) => {}
            }
        }
        walk(&mut s, images);
        s
    }
    let text = |tb: Option<&crate::docx::model::TextBox>| tb.map_or(String::new(), |tb| story_text(&tb.blocks));
    let mut out = Vec::new();
    for p in drawn_stories(d).into_iter().flat_map(all_paras) {
        for i in &p.inlines {
            let mut images = Vec::new();
            let (shape, parts, story) = match i {
                Inline::Picture(pic, _) => {
                    (pic.shape.as_deref().map(|s| bare(s, &mut images)), Vec::new(), text(pic.text.as_ref().map(|t| &t.text_box)))
                }
                Inline::Float(f, _) => {
                    let parts = f.parts.iter().map(|p| p.rect).collect();
                    (f.shape.as_deref().map(|s| bare(s, &mut images)), parts, text(f.text_box.as_ref()))
                }
                _ => continue,
            };
            out.push((shape, parts, story, images.into_iter().filter_map(|k| d.images.get(k)).map(<[u8]>::to_vec).collect()));
        }
    }
    out
}

/// Generates `e`'s document, reads it back, and compares the dumps and the drawings; the editor read back.
fn drawn_back(e: &mut Editor) -> Editor {
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(drawings(e.document()), drawings(back.document()), "the same drawings");
    back
}

/// Shapes made through the shape commands generate a package that reads back with the same shape trees, their fill,
/// line, effects, text and groups, laid out alike.
#[test]
fn built_shapes_generate_a_package_that_reads_back_the_same() {
    let mut e = with_shapes();
    let made = drawings(e.document());
    assert_eq!(made.len(), 4, "the hexagon, the star, the text box and the group: {made:?}");
    assert!(made.iter().any(|(s, ..)| s.as_ref().is_some_and(|s| s.group().is_some())), "a group");
    assert!(made.iter().any(|(_, _, t, _)| t.trim_end() == "Star") && made.iter().any(|(_, _, t, _)| t.trim_end() == "Boxed"), "the shapes' text");
    drawn_back(&mut e);
    assert!(made.iter().any(|(s, ..)| s.as_ref().is_some_and(|s| s.nv.decorative)), "a decorative shape");

    // A floating picture control whose box has no drawing of its own: written as the writer draws one
    let mut e = labelled(built(), fonts());
    e.complete(fonts());
    at_end_of(&mut e, 2);
    e.execute(C::SetMode(crate::api::state::Mode::Design), fonts());
    let float = serde_json::json!({ "wrap": "square" });
    changes(&mut e, serde_json::json!({ "type": "insertControl", "kind": "picture", "options": { "width": 48.0, "height": 36.0 }, "float": float }));
    let mut doc = e.document().clone();
    for b in &mut doc.sections[0].blocks {
        if let Block::Para(p) = b {
            for i in &mut p.inlines {
                if let Inline::Float(f, _) = i {
                    f.shape = None;
                }
            }
        }
    }
    let mut e = Editor::with_document(doc, fonts());
    e.complete(fonts());
    let back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts()).expect("reads back");
    let boxes = |e: &Editor| {
        let d = e.document();
        all_paras(&d.sections[0].blocks)
            .into_iter()
            .flat_map(|p| &p.inlines)
            .filter(|i| matches!(i, Inline::Float(f, _) if f.picture_control(&d.controls).is_some()))
            .count()
    };
    assert_eq!((boxes(&e), boxes(&back)), (1, 1), "a picture control's box");
}

/// Drawings read from fixtures with no command to make them generate packages that read back the same: watermarks
/// (written as Word writes one), a VML float (from its markup), pictures with 3-D (kept as read), and a picture
/// bullet (its image under a new relationship).
#[test]
fn read_drawings_generate_packages_that_read_back_the_same() {
    for name in ["render/watermark-text.docx", "render/watermark-picture.docx", "render/picture-effects.docx", "layout/float-twips.docx"] {
        let mut e = fixture(name);
        let back = drawn_back(&mut e);
        let watermarks = |e: &Editor| -> Vec<(Option<crate::docx::watermark::TextMark>, Option<(Vec<u8>, bool)>)> {
            let d = e.document();
            let floats = drawn_stories(d).into_iter().flat_map(all_paras).flat_map(|p| &p.inlines);
            floats
                .filter_map(|i| if let Inline::Float(f, _) = i { crate::docx::watermark::of(f) } else { None })
                .map(|m| match m {
                    crate::docx::watermark::Watermark::Text(t) => (Some(t), None),
                    crate::docx::watermark::Watermark::Picture(p) => {
                        (None, Some((p.image.and_then(|k| d.images.get(k)).unwrap_or_default().to_vec(), p.washout)))
                    }
                })
                .collect()
        };
        assert_eq!(watermarks(&e), watermarks(&back), "{name}: its watermarks");
    }
}

/// Shapes and text boxes the object commands make generate packages that read back the same: two named shapes
/// restacked, one wrapped tight on edited then reset points, reflected, with upright text and a tiled picture fill;
/// and two text boxes, the text of the first going on in the second.
#[test]
fn objects_and_linked_text_boxes_made_by_commands_generate() {
    use serde_json::json;
    let fonts = fonts();
    let select = |e: &mut Editor, f: crate::document::ident::FloatId| {
        let c: Command =
            serde_json::from_value(json!({ "type": "selectObject", "object": { "float": f.0.to_string() }, "extend": false })).expect("a command");
        e.execute(c, fonts);
        assert_eq!(e.selected_floats(), [f], "selected");
    };
    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    at_end_of(&mut e, 0);
    changes(&mut e, json!({ "type": "insertShape", "preset": "star5" }));
    changes(&mut e, json!({ "type": "setObjectName", "value": "Star" }));
    let star = e.selected_floats()[0];
    changes(&mut e, json!({ "type": "insertShape", "preset": "rect" }));
    changes(&mut e, json!({ "type": "setObjectName", "value": "Box" }));
    let rect = e.selected_floats()[0];
    changes(&mut e, json!({ "type": "setObjectHidden", "object": { "float": star.0.to_string() }, "hidden": true }));
    changes(&mut e, json!({ "type": "undo" }));
    changes(&mut e, json!({ "type": "restackObject", "object": { "float": star.0.to_string() }, "inFrontOf": { "float": rect.0.to_string() } }));
    changes(&mut e, json!({ "type": "restackObject", "object": { "float": star.0.to_string() } }));
    select(&mut e, star);
    changes(&mut e, json!({ "type": "setObjectWrap", "value": "tight" }));
    changes(&mut e, json!({ "type": "setWrapPoints", "value": [{ "x": 0, "y": 0 }, { "x": 1, "y": 0 }, { "x": 1, "y": 1 }, { "x": 0, "y": 1 }] }));
    changes(&mut e, json!({ "type": "resetWrapPoints" }));
    let reflection = json!({ "size": 0.5, "transparency": 0.5, "blur": 0.5, "distance": 0, "direction": 90, "fadeDirection": 90,
        "scaleX": 1, "scaleY": -1, "skewX": 0, "skewY": 0, "align": "bottomLeft", "rotateWithShape": false });
    changes(&mut e, json!({ "type": "setShapeEffects", "reflection": reflection }));
    changes(&mut e, json!({ "type": "setShapeText", "upright": true }));
    let image = serde_json::to_value(crate::api::value::Bytes(image_fixture("pixel.png"))).expect("bytes");
    let tile = json!({ "offsetX": 0, "offsetY": 0, "scaleX": 0.5, "scaleY": 0.5, "align": "topLeft", "mirror": "horizontal" });
    changes(&mut e, json!({ "type": "setShapeFill", "value": { "type": "picture", "image": image, "tile": tile, "rotateWithShape": true } }));
    e.complete(fonts);
    let mut back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts).expect("reads back");
    // Its wrap points as the package holds them, in 21600ths of each side
    let mut held = e.document().clone();
    for b in &mut held.sections[0].blocks {
        if let Block::Para(p) = b {
            for i in &mut p.inlines {
                if let Inline::Float(f, _) = i {
                    f.poly =
                        f.poly.as_ref().map(|q| q.iter().map(|&(x, y)| ((x * 21600.0).round() / 21600.0, (y * 21600.0).round() / 21600.0)).collect());
                }
            }
        }
    }
    let mut held = Editor::with_document(held, fonts);
    held.complete(fonts);
    assert_eq!(dump(&mut held), dump(&mut back), "the same document, laid out alike");
    assert_eq!(drawings(e.document()), drawings(back.document()), "the same drawings");
    let named = |e: &Editor| -> Vec<(String, bool)> {
        let d = e.document();
        all_paras(&d.sections[0].blocks)
            .into_iter()
            .flat_map(|p| &p.inlines)
            .filter_map(|i| if let Inline::Float(f, _) = i { f.shape.as_deref().map(|s| (s.nv.name.clone(), f.behind)) } else { None })
            .collect()
    };
    assert_eq!(named(&e), named(&back), "the shapes' names, in their order");

    let mut e = labelled(built(), fonts);
    e.complete(fonts);
    at_end_of(&mut e, 0);
    assert!(matches!(e.execute(C::InsertTextBox, fonts), Outcome::Changed(_)), "a text box");
    assert!(matches!(e.execute(C::InsertText("Poured text".into()), fonts), Outcome::Changed(_)), "its text");
    e.execute(C::Escape, fonts);
    let first = e.selected_floats()[0];
    e.execute(C::Escape, fonts);
    assert!(matches!(e.execute(C::InsertTextBox, fonts), Outcome::Changed(_)), "another text box");
    e.execute(C::Escape, fonts);
    let second = e.selected_floats()[0];
    select(&mut e, first);
    changes(&mut e, json!({ "type": "linkTextBox", "value": { "float": second.0.to_string() } }));
    e.complete(fonts);
    let linked = |e: &Editor| {
        let d = e.document();
        all_paras(&d.sections[0].blocks)
            .into_iter()
            .flat_map(|p| &p.inlines)
            .filter(|i| matches!(i, Inline::Float(f, _) if f.shape.as_deref().and_then(|s| s.sp()).is_some_and(|sp| sp.chain.is_some() || matches!(sp.text, crate::drawing::ShapeText::Linked { .. }))))
            .count()
    };
    assert_eq!(linked(&e), 2, "two boxes in a chain");
    let back = drawn_back(&mut e);
    assert_eq!(linked(&back), 2, "the chain read back");
}

// Formatting

/// `body` in the blank package, with `styles` (`w:style` elements) at the end of its styles part.
fn with_styles(styles: &str, body: &str) -> Vec<u8> {
    let src = super::blank_body(body);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(src)).expect("the blank package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let name = f.name().expect("a name").to_string();
        let mut data = String::new();
        f.read_to_string(&mut data).expect("text");
        if name == "word/styles.xml" {
            data = data.replacen("</w:styles>", &format!("{styles}</w:styles>"), 1);
        }
        out.start_file(name, zip::write::SimpleFileOptions::default()).expect("writes");
        out.write_all(data.as_bytes()).expect("writes");
    }
    out.finish().expect("writes").into_inner()
}

/// Each table in `d`'s stories, its cells' too, as it lays out: its table style, borders (their theme colours too),
/// shading and grid, and each cell's borders, shading and margins; then its table styles' read-order facts (whether
/// each is frozen on a base read after it, whether it starts from Word's built-in run defaults) and the paragraph
/// styles' order; then its separator stories' paragraph formatting.
fn formatting_of(d: &Document) -> Vec<String> {
    fn tables(blocks: &[Block], out: &mut Vec<String>) {
        for b in blocks {
            if let Block::Table(t) = b {
                out.push(format!("{:?} {:?} {:?} {:?}", t.style_id, t.borders, t.shd, t.grid));
                for c in t.rows.iter().flat_map(|r| &r.cells) {
                    out.push(format!(
                        "  {:?} {:?} {:?} {:?} {:?} {:?}",
                        [&c.top, &c.left, &c.bottom, &c.right],
                        c.diagonals,
                        c.shading,
                        c.hatch,
                        c.margins,
                        c.v_align
                    ));
                    tables(&c.blocks, out);
                }
            }
        }
    }
    let mut out = Vec::new();
    let mut stories: Vec<&[Block]> = d.sections.iter().map(|s| s.blocks.as_slice()).collect();
    stories
        .extend(d.sections.iter().flat_map(|s| s.headers.iter().chain(&s.footers)).flatten().filter_map(|id| d.stories.get(id)).map(Vec::as_slice));
    let mut notes: Vec<_> = d.footnotes.iter().chain(&d.endnotes).collect();
    notes.sort_by_key(|(id, _)| **id);
    stories.extend(notes.into_iter().map(|(_, b)| b.as_slice()));
    stories.into_iter().for_each(|s| tables(s, &mut out));
    let c = d.definitions.as_deref().expect("styles").cascade();
    let mut styles: Vec<_> = c
        .styles
        .styles
        .iter()
        .filter(|(_, e)| e.style.kind == crate::format::StyleKind::Table)
        .map(|(id, e)| format!("{id} {} {}", e.frozen, e.word_run_defaults))
        .collect();
    styles.sort();
    out.extend(styles);
    out.push(format!("{:?}", c.styles.paragraph_order));
    let mut separators: Vec<_> = d.separators.iter().collect();
    separators.sort_by_key(|(k, _)| k.as_str());
    for (k, b) in separators {
        for p in all_paras(b) {
            let style = crate::docx::ParaStyle { direct: Default::default(), ..(*p.style).clone() };
            out.push(format!("{k} {style:?}"));
        }
    }
    out
}

/// Generates `e`'s document, reads it back, and compares the dumps and the formatting the dumps don't show; the
/// editor read back.
fn formatted_back(e: &mut Editor) -> Editor {
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(formatting_of(e.document()), formatting_of(back.document()), "the same formatting");
    back
}

/// A table style read before the style it is based on, which it is then worked out without; a table whose borders
/// are theme colours; a table in a content control; a footnote under Word's built-in separators, which the package
/// doesn't list.
fn formatted() -> Editor {
    let line = |name: &str| format!(r#"<w:{name} w:val="single" w:sz="4" w:space="0" w:color="45B0E1" w:themeColor="accent1" w:themeTint="99"/>"#);
    let styles = format!(
        r#"<w:style w:type="table" w:styleId="Zebra"><w:name w:val="Zebra"/><w:basedOn w:val="Alpha"/><w:tblPr><w:tblBorders>{}</w:tblBorders></w:tblPr><w:tblStylePr w:type="firstRow"><w:tcPr><w:shd w:val="clear" w:color="auto" w:fill="FF0000"/></w:tcPr></w:tblStylePr></w:style><w:style w:type="table" w:styleId="Alpha"><w:name w:val="Alpha"/><w:tblPr><w:tblCellMar><w:left w:w="400" w:type="dxa"/><w:right w:w="400" w:type="dxa"/></w:tblCellMar></w:tblPr></w:style>"#,
        line("top")
    );
    let cell = |text: &str| format!(r#"<w:tc><w:tcPr><w:tcW w:w="2000" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>{text}</w:t></w:r></w:p></w:tc>"#);
    let table = |pr: &str, text: &str| {
        format!(
            r#"<w:tbl><w:tblPr>{pr}<w:tblW w:w="4000" w:type="dxa"/><w:tblLook w:firstRow="1"/></w:tblPr><w:tblGrid><w:gridCol w:w="2000"/><w:gridCol w:w="2000"/></w:tblGrid><w:tr>{}{}</w:tr><w:tr>{}{}</w:tr></w:tbl><w:p/>"#,
            cell(text),
            cell("b"),
            cell("c"),
            cell("d")
        )
    };
    let body = [
        table(r#"<w:tblStyle w:val="Zebra"/>"#, "frozen"),
        table(&format!("<w:tblBorders>{}{}{}</w:tblBorders>", line("top"), line("bottom"), line("insideV")), "themed"),
        format!(
            r#"<w:sdt><w:sdtPr><w:id w:val="7"/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt><w:p/>"#,
            table("", "controlled").trim_end_matches("<w:p/>")
        ),
    ]
    .concat();
    let fonts = fonts();
    let mut e = Editor::open(&with_styles(&styles, &body), fonts).expect("reads");
    let c = e.document().definitions.as_deref().expect("styles").cascade();
    assert!(c.styles.styles.get("Zebra").is_some_and(|z| z.frozen), "worked out before its base");
    at_end_of(&mut e, 0);
    assert!(matches!(e.execute(C::InsertFootnote, fonts), Outcome::Changed(_)), "a footnote");
    e.complete(fonts);
    // Under the separators Word has built in: the package lists none
    let bytes = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let unlisted = edited_package(&bytes, "word/settings.xml", |x| {
        let at = x.find("<w:footnotePr>").map(|a| a..a + x[a..].find("</w:footnotePr>").expect("closed") + "</w:footnotePr>".len());
        at.map_or(x.to_string(), |r| format!("{}{}", &x[..r.start], &x[r.end..]))
    });
    let mut e = Editor::open(&unlisted, fonts).expect("reads");
    e.complete(fonts);
    e
}

/// `package` with its part `name` changed by `edit`.
fn edited_package(package: &[u8], name: &str, edit: impl Fn(&str) -> String) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(package)).expect("a package");
    let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    for i in 0..z.len() {
        let mut f = z.by_index(i).expect("an entry");
        let part = f.name().expect("a name").to_string();
        let mut data = Vec::new();
        f.read_to_end(&mut data).expect("reads");
        if part == name {
            data = edit(&String::from_utf8(data).expect("text")).into_bytes();
        }
        out.start_file(part, zip::write::SimpleFileOptions::default()).expect("writes");
        out.write_all(&data).expect("writes");
    }
    out.finish().expect("writes").into_inner()
}

/// The formatted document, generated: the schema check validates it.
pub(crate) fn generated_formatting_package() -> Vec<u8> {
    crate::docx::write::generate(formatted().document()).expect("generates")
}

/// A table style worked out before its base, theme-coloured table borders, a table in a content control and Word's
/// built-in note separators generate a package that reads back with the same formatting, laid out alike.
#[test]
fn built_formatting_generates_a_package_that_reads_back_the_same() {
    let mut e = formatted();
    let d = e.document();
    assert!(d.separators.contains_key("footnote:separator") && d.settings.listed_notes.is_empty(), "the built-in separators");
    let themed = d.sections[0].blocks.iter().filter_map(|b| if let Block::Table(t) = b { Some(t) } else { None }).nth(1).expect("the themed table");
    assert!(themed.borders[0].as_ref().is_some_and(|b| b.color_theme.is_some()), "a theme colour");
    let back = formatted_back(&mut e);
    assert!(back.document().settings.listed_notes.is_empty(), "left to the reader to make again");
}

/// Fixtures whose tables, table styles and note separators read back otherwise before generate the same packages.
#[test]
fn formatting_fixtures_generate_packages_that_read_back_the_same() {
    for name in [
        "tables.docx",
        "big.docx",
        "render/diagonals.docx",
        "render/table-shading.docx",
        "model/theme-references.docx",
        "model/style-toggles.docx",
        "editor/FX-STYLES.docx",
        "editor/FX-STYLES-LOCKED.docx",
        "editor/FX-CONTROLS.docx",
        "editor/review/FX-REVIEW-MOVES-STORIES.docx",
    ] {
        let mut e = fixture(name);
        let bytes = crate::docx::write::generate(e.document()).unwrap_or_else(|err| panic!("{name}: {err}"));
        let mut back = Editor::open(&bytes, fonts()).expect("reads back");
        assert_eq!(dump(&mut e), dump(&mut back), "{name}: the same document, laid out alike");
        assert_eq!(formatting_of(e.document()), formatting_of(back.document()), "{name}: the same formatting");
    }
}

// Controls and package parts

/// A package of the blank document's, its body `body` under a root binding `w14`, `w15` and `x` (`urn:x`) too.
fn with_namespaces(body: &str) -> Vec<u8> {
    let bytes = with_strong_style(body);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("the package");
    let mut xml = String::new();
    z.by_name("word/document.xml").expect("the main part").read_to_string(&mut xml).expect("text");
    let (w14, w15) = (crate::docx::xml::W14, crate::docx::xml::W15);
    let xml = xml.replacen("<w:document ", &format!(r#"<w:document xmlns:w14="{w14}" xmlns:w15="{w15}" xmlns:x="urn:x" "#), 1);
    let src = z.into_inner().into_inner();
    crate::docx::write::repackage(&src, &[("word/document.xml".into(), xml.into_bytes())], zip::CompressionMethod::Deflated).expect("repackages")
}

/// Content controls holding what the model keeps as read: a date control whose kind element the typed settings don't
/// write and a setting in another namespace (bound by the part's root), its content's formatting unmodelled children
/// (one in another namespace); a citation; a bibliography and an equation around paragraphs; and custom XML elements, in a paragraph and
/// around one.
fn with_kept_controls() -> Editor {
    let mut e = Editor::open(&with_namespaces(&kept_controls_body().replace(r#" w:uri="urn:invoice""#, "")), fonts()).expect("reads");
    e.complete(fonts());
    e
}

/// The body [`with_kept_controls`] reads, its custom XML element in a paragraph in a namespace (`urn:invoice`, which the
/// schema check's validator doesn't take).
fn kept_controls_body() -> String {
    let body = concat!(
        r#"<w:p><w:r><w:t xml:space="preserve">Due </w:t></w:r><w:sdt><w:sdtPr><w:rPr><w:b/><w:webHidden/><w14:props3d w14:extrusionH="0"/></w:rPr>"#,
        r#"<w:alias w:val="Due"/><w:tag w:val="due"/><w:id w:val="41"/><w15:webExtensionLinked/>"#,
        r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val="M/d/yyyy"/><w:lid w:val="en-US"/><w:storeMappedDataAs w:val="date"/>"#,
        r#"<w:calendar w:val="hijri"/></w:date></w:sdtPr><w:sdtContent><w:r><w:rPr><w:b/></w:rPr><w:t>1/1/2026</w:t></w:r>"#,
        r#"</w:sdtContent></w:sdt><w:r><w:t xml:space="preserve"> as </w:t></w:r><w:sdt><w:sdtPr><w:id w:val="42"/><w:citation/></w:sdtPr>"#,
        r#"<w:sdtContent><w:r><w:t>(Ada 1843)</w:t></w:r></w:sdtContent></w:sdt><w:r><w:t xml:space="preserve"> for </w:t></w:r>"#,
        r#"<w:customXml w:uri="urn:invoice" w:element="total"><w:customXmlPr><w:placeholder w:val="Total"/>"#,
        r#"<w:attr w:name="currency" w:val="EUR"/><w:attr w:uri="urn:x" w:name="exact" w:val="1"/></w:customXmlPr><w:r><w:t>12</w:t></w:r></w:customXml></w:p>"#,
        r#"<w:sdt><w:sdtPr><w:id w:val="43"/><w:bibliography/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>Works cited</w:t></w:r></w:p></w:sdtContent></w:sdt>"#,
        r#"<w:sdt><w:sdtPr><w:id w:val="44"/><w:equation/></w:sdtPr><w:sdtContent><w:p><w:r><w:t>E = mc</w:t></w:r></w:p></w:sdtContent></w:sdt>"#,
        r#"<w:customXml w:element="note"><w:p><w:r><w:t>A noted paragraph</w:t></w:r></w:p></w:customXml><w:p/>"#,
    );
    body.to_string()
}

/// The built document with content controls holding what the model keeps as read, generated: the schema check
/// validates it.
pub(crate) fn generated_controls_parts_package() -> Vec<u8> {
    crate::docx::write::generate(with_kept_controls().document()).expect("generates")
}

/// The content controls of `d`'s body in document order, each as its kind, what the editor keeps it as, its custom XML
/// element, tag, its content's formatting (with what it holds unmodelled), and what it keeps as read in canonical
/// form: its kind element and its other settings (but those written from their typed value), by name.
fn kept_controls(d: &Document) -> Vec<String> {
    let mut placed = Vec::new();
    for b in &d.sections[0].blocks {
        let p = match b {
            Block::Para(p) => p,
            Block::Table(_) => continue,
        };
        placed.extend(&p.controls);
        placed.extend(p.inlines.iter().filter_map(|i| if let Inline::ControlStart(c) = i { Some(*c) } else { None }));
    }
    let mut seen = std::collections::HashSet::new();
    placed.retain(|c| seen.insert(*c));
    let typed = ["rPr", "id", "placeholder", "temporary", "dataBinding", "appearance", "color"];
    placed
        .iter()
        .map(|c| {
            let p = &d.controls[c].props;
            let canonical = |x: &str| crate::docx::write::canonical(x, &p.kept_bindings);
            let kind = p.kind_xml.as_ref().map(|k| canonical(&k.xml));
            let rest: Vec<_> = p.rest.iter().filter(|(n, _)| !typed.contains(&n.as_str())).map(|(n, x)| (n.clone(), canonical(x))).collect();
            let run = p.run.as_ref().map(|r| r.props.clone());
            format!("{:?} {:?} {:?} {:?} {run:?} {kind:?} {rest:?}", p.kind, p.kept, p.custom_xml, p.tag)
        })
        .collect()
}

/// Content controls with what the model keeps as read generate a package that reads back with the same controls,
/// each keeping it, laid out alike: kind elements and settings the typed settings don't write (declaring the
/// namespaces they use), a citation, a bibliography and an equation, custom XML elements, and formatting of their
/// content the typed properties don't model; and so do read fixtures with such controls.
#[test]
fn kept_controls_generate_a_package_that_reads_back_the_same() {
    let mut e = Editor::open(&with_namespaces(&kept_controls_body()), fonts()).expect("reads");
    e.complete(fonts());
    let kept = kept_controls(e.document());
    assert_eq!(kept.len(), 6, "{kept:#?}");
    assert!(kept[0].contains("webExtensionLinked") && kept[0].contains("hijri"), "{}", kept[0]);
    assert!(
        kept[0].contains(r#"local: "webHidden""#) && kept[0].contains(r#"local: "props3d""#),
        "its content's formatting, unmodelled: {}",
        kept[0]
    );
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(kept_controls(back.document()), kept, "the controls read back with what they keep");
    let mut main = String::new();
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("the package");
    z.by_name("word/document.xml").expect("the main part").read_to_string(&mut main).expect("text");
    assert!(main.contains(r#"<w:customXml w:uri="urn:invoice" w:element="total">"#), "a custom XML element: {main}");
    crate::docx::write::generate(back.document()).expect("generates again");

    let root = crate::layout::tests::output::root().join("fixtures");
    for name in ["editor/FX-CHECKBOXES.docx", "model/namespace-dependencies.docx", "model/unknown-attributes.docx"] {
        let mut e = Editor::open(&std::fs::read(root.join(name)).expect("the fixture"), fonts()).expect("reads");
        let mut back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts()).expect("reads back");
        assert_eq!(dump(&mut e), dump(&mut back), "{name}: the same document, laid out alike");
        assert_eq!(kept_controls(back.document()), kept_controls(e.document()), "{name}: the same controls");
    }
}

/// The commented document, each comment's extensible data holding more than its durable id and date (an intelligent
/// placeholder flag) under another prefix, and document protection as Word 2010 writes it (its
/// password hashed as the legacy attributes name it, with its provider and algorithm class).
fn with_kept_review() -> Editor {
    use crate::docx::review::PasswordHash;
    let fonts = fonts();
    let mut doc = commented(fonts).document().clone();
    let cex = "http://schemas.microsoft.com/office/word/2018/wordml/cex";
    for (k, c) in doc.comments.by_id.values_mut().enumerate() {
        let d = *c.durable_id.get_or_insert(0x2A00_0000 + k as u32);
        let payload = format!(r#"<x:commentExtensible x:durableId="{d:08X}" x:intelligentPlaceholder="1"/>"#);
        let bindings: Rc<[(Rc<str>, Rc<str>)]> = Rc::from([(Rc::from("x"), Rc::from(cex))]);
        c.extensible = Some(crate::docx::model::Foreign {
            format: crate::docx::foreign::DOCX,
            payload: payload.into(),
            bindings,
            package_bound: false,
            equation: false,
        });
    }
    let p = crate::docx::review::Password::new("secret");
    let el = format!(
        r#"<w:documentProtection xmlns:w="{}" w:edit="readOnly" w:enforcement="1" w:cryptProviderType="rsaAES" w:cryptAlgorithmClass="hash" w:cryptAlgorithmType="typeAny" w:cryptAlgorithmSid="14" w:cryptSpinCount="{}" w:hash="{}" w:salt="{}"/>"#,
        crate::docx::xml::W,
        p.spin,
        p.hash,
        p.salt
    );
    let read = roxmltree::Document::parse(&el).expect("parses");
    let n = read.root_element();
    let mut protection = crate::docx::review::Protection {
        edit: crate::docx::review::ProtectionKind::ReadOnly,
        enforced: true,
        formatting: false,
        password: Some(crate::docx::review::Password { algorithm: "SHA-512".into(), ..p }),
        kept: None,
    };
    protection.kept = Some(crate::docx::model::Foreign {
        format: crate::docx::foreign::DOCX,
        payload: el[n.range()].into(),
        bindings: Rc::default(),
        package_bound: false,
        equation: false,
    });
    doc.settings.protection = Some(protection);
    let mut e = Editor::with_document(doc, fonts);
    e.complete(fonts);
    e
}

/// The commented and protected document with what it keeps as read, generated: the schema check validates it.
pub(crate) fn generated_review_parts_package() -> Vec<u8> {
    crate::docx::write::generate(with_kept_review().document()).expect("generates")
}

/// Each comment's extensible data (but its durable id and date, the model's), and the document protection's element, as
/// their attributes and children by name.
fn kept_review(d: &Document) -> (Vec<Vec<String>>, Vec<String>) {
    let names = |f: &crate::docx::model::Foreign| -> Vec<String> {
        let decls: String = f.bindings.iter().map(|(p, u)| format!(r#" xmlns:{p}="{u}""#)).collect();
        let x = format!("<r{decls}>{}</r>", f.payload);
        let dom = roxmltree::Document::parse(&x).expect("parses");
        let mut out = Vec::new();
        for n in dom.root_element().descendants().skip(1).filter(roxmltree::Node::is_element) {
            out.push(format!("{{{}}}{}", n.tag_name().namespace().unwrap_or(""), n.tag_name().name()));
            out.extend(n.attributes().filter(|a| !matches!(a.name(), "durableId" | "dateUtc")).map(|a| format!("{}={}", a.name(), a.value())));
        }
        out
    };
    let comments = d.comments.by_id.values().map(|c| c.extensible.as_ref().map(names).unwrap_or_default()).collect();
    (comments, d.settings.protection.as_ref().and_then(|p| p.kept.as_ref()).map(names).unwrap_or_default())
}

/// Comments' extensible data and document protection as read generate a package that reads back with them: the data
/// under the prefix it was read with, its durable ids written from the model; the protection's element as read, while
/// it holds the document's settings, its password still the one it was.
#[test]
fn kept_review_generates_a_package_that_reads_back_the_same() {
    use crate::docx::review::PasswordHash;
    let mut e = with_kept_review();
    let kept = kept_review(e.document());
    assert!(kept.0.iter().all(|c| c.contains(&"intelligentPlaceholder=1".to_string())) && kept.0.len() == 3, "{kept:?}");
    assert!(kept.1.contains(&"cryptProviderType=rsaAES".to_string()), "{kept:?}");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(kept_review(back.document()), kept, "the extensible data and the protection as read");
    let p = back.document().settings.protection.clone().expect("protection");
    assert!(p.password.as_ref().is_some_and(|pw| pw.matches("secret")) && p.enforced, "{p:?}");

    // Protection set since, its element as read no longer its settings: written from them
    let mut doc = e.document().clone();
    if let Some(p) = &mut doc.settings.protection {
        p.edit = crate::docx::review::ProtectionKind::Comments;
    }
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates")).expect("reads back");
    let p = back.settings.protection.expect("protection");
    assert_eq!(p.edit, crate::docx::review::ProtectionKind::Comments);
    assert!(p.kept.is_some_and(|k| !k.payload.contains("cryptProviderType")), "written from its settings");
}

/// A package of `bytes` with its settings part's `w:compat` holding `compat` too and its opening view `view`.
fn with_compat_and_view(bytes: Vec<u8>, compat: &str, view: &str) -> Vec<u8> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).expect("the package");
    let mut xml = String::new();
    z.by_name("word/settings.xml").expect("the settings part").read_to_string(&mut xml).expect("text");
    let xml = xml.replacen("<w:compat>", &format!("<w:compat>{compat}"), 1).replacen("<w:defaultTabStop", &format!("{view}<w:defaultTabStop"), 1);
    let src = z.into_inner().into_inner();
    crate::docx::write::repackage(&src, &[("word/settings.xml".into(), xml.into_bytes())], zip::CompressionMethod::Deflated).expect("repackages")
}

/// The compatibility options no field names, by their elements in canonical form, and the opening view.
fn kept_settings(d: &Document) -> (Vec<String>, (bool, bool, bool)) {
    let s = &d.settings;
    let options = s.policy.other.iter().filter_map(|f| crate::docx::write::canonical(&f.payload, &f.bindings)).collect();
    (options, (s.revision_view.insertions_deletions, s.hides_markup_area, s.hides_ink))
}

/// Compatibility options no field names (a `w:compat` child, an off one, and a `w:compatSetting`) and an opening view
/// hiding its markup area's indicators and ink annotations generate a package that reads back with them; a save of
/// the document read, its known options edited, keeps them as read.
#[test]
fn kept_settings_generate_a_package_that_reads_back_the_same() {
    let fonts = fonts();
    let compat = concat!(
        r#"<w:doNotSnapToGridInCell w:val="0"/><w:useFELayout/>"#,
        r#"<w:compatSetting w:name="differentiateMultirowTableHeaders" w:uri="http://schemas.microsoft.com/office/word" w:val="1"/>"#
    );
    let view = r#"<w:revisionView w:markup="false" w:insDel="0" w:inkAnnotations="0"/>"#;
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/editor/FX-STORIES.docx");
    let bytes = with_compat_and_view(std::fs::read(path).expect("the fixture"), compat, view);
    let mut e = Editor::open(&bytes, fonts).expect("reads");
    let kept = kept_settings(e.document());
    assert_eq!((kept.0.len(), kept.1), (3, (false, true, true)), "{kept:?}");
    let generated = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&generated, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(kept_settings(back.document()), kept, "the options and the view");
    crate::docx::write::generate(back.document()).expect("generates again");

    // Saved as read, its known options edited
    let (mut doc, docx) = crate::docx::read_editable(&bytes).expect("reads");
    doc.settings.policy.grow_autofit = true;
    let saved = crate::docx::read(&crate::docx::write::save(&doc, &docx).expect("saves")).expect("reads back");
    assert!(saved.settings.policy.grow_autofit);
    assert_eq!(kept_settings(&saved), kept);
}

/// A compatibility option of another namespace that its `w:compat` declares keeps its namespace when a save rewrites
/// the options, those kept as read and those the model keeps alike.
#[test]
fn a_compatibility_option_bound_on_its_wrapper_saves_bound() {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/editor/FX-STORIES.docx");
    let bytes = with_compat_and_view(std::fs::read(path).expect("the fixture"), r#"<x:option x:on="1"/><w:useFELayout/>"#, "");
    let bytes = edited_package(&bytes, "word/settings.xml", |x| x.replacen("<w:compat>", r#"<w:compat xmlns:x="urn:extension">"#, 1));
    let options = |d: &Document| {
        let (options, _) = kept_settings(d);
        options.iter().any(|o| o.contains("urn:extension") && o.contains("option")) && options.iter().any(|o| o.contains("useFELayout"))
    };
    for model in [false, true] {
        let (mut doc, docx) = crate::docx::read_editable(&bytes).expect("reads");
        assert!(options(&doc), "read");
        doc.settings.policy.grow_autofit = true;
        if model {
            doc.settings.policy.other = doc.settings.policy.other.iter().rev().cloned().collect();
        }
        let saved = crate::docx::write::save(&doc, &docx).expect("saves");
        let xml = crate::docx::package::read(&saved, &[], "word/settings.xml").expect("reads").expect("the settings part");
        let dom = roxmltree::Document::parse(&xml).unwrap_or_else(|e| panic!("well-formed ({model}): {e}"));
        assert!(dom.descendants().any(|n| n.tag_name().namespace() == Some("urn:extension") && n.tag_name().name() == "option"), "{model}: {xml}");
        let back = crate::docx::read(&saved).expect("reads back");
        assert!(back.settings.policy.grow_autofit && options(&back), "{model}");
    }
}

/// A compatibility option no field names that refers to the package it was read from (a relationship) is left out of
/// a generated package and reported; the others are written.
#[test]
fn a_kept_compatibility_option_naming_its_package_is_left_out_when_generated() {
    let compat = concat!(
        r#"<w:useFELayout/>"#,
        r#"<x:opt xmlns:x="urn:x" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" r:id="rId9"/>"#
    );
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/editor/FX-STORIES.docx");
    let bytes = with_compat_and_view(std::fs::read(path).expect("the fixture"), compat, "");
    let e = Editor::open(&bytes, fonts()).expect("reads");
    assert!(e.document().settings.policy.other.iter().any(|f| f.package_bound), "read as naming its package");
    let (generated, dropped) = crate::docx::write::generate_reporting(e.document()).expect("generates");
    let said: Vec<&str> = dropped.iter().map(|(_, m)| m.as_str()).collect();
    assert!(said.contains(&"x:opt refers to the package it was read from: left out"), "{said:?}");
    let back = crate::docx::read(&generated).expect("reads back");
    let (options, _) = kept_settings(&back);
    assert!(options.iter().any(|o| o.contains("useFELayout")) && !options.iter().any(|o| o.contains("opt")), "{options:?}");
}

/// `e`'s laid-out pages, but the numbers their paragraphs are known by (which follow the stories' order).
fn pages_of(e: &Editor) -> String {
    let text = crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts()), e.document());
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    while let Some(at) = rest.find("para") {
        let (head, tail) = rest.split_at(at);
        out.push_str(head);
        let name = if tail.starts_with("paras ") {
            "paras "
        } else if tail.starts_with("para ") {
            "para "
        } else {
            "para"
        };
        out.push_str(name);
        rest = tail[name.len()..].trim_start_matches(|c: char| name.ends_with(' ') && c.is_ascii_digit());
    }
    out.push_str(rest);
    out
}

/// Each note's kind and text, in the order the body refers to them.
fn notes_in_order(d: &Document) -> Vec<(crate::docx::NoteKind, String)> {
    let text = |b: &[Block]| {
        all_paras(b)
            .into_iter()
            .flat_map(|p| &p.inlines)
            .filter_map(|i| if let Inline::Text(t, _) = i { Some(t.as_str()) } else { None })
            .collect::<String>()
    };
    let mut out = Vec::new();
    for p in d.sections.iter().flat_map(|s| all_paras(&s.blocks)) {
        for i in &p.inlines {
            if let Inline::NoteRef { kind, id, .. } = i {
                let notes = if *kind == crate::docx::NoteKind::Foot { &d.footnotes } else { &d.endnotes };
                out.push((*kind, notes.get(id).map(|b| text(b)).unwrap_or_default()));
            }
        }
    }
    out
}

/// A note numbered as a separator (0) beside one numbered as high as an id goes generates numbered in the room below
/// it, its reference with it, laid out alike.
#[test]
fn a_note_numbered_as_a_separator_beside_the_largest_id_generates() {
    use crate::docx::NoteKind;
    let fonts = fonts();
    let mut doc = noted(fonts).document().clone();
    let mut ids: Vec<i64> = doc.footnotes.keys().copied().collect();
    ids.sort_unstable();
    let to: std::collections::HashMap<i64, i64> = ids.iter().zip([0, i64::MAX]).map(|(a, b)| (*a, b)).collect();
    doc.footnotes = doc.footnotes.drain().map(|(k, v)| (to.get(&k).copied().unwrap_or(k), v)).collect();
    let mut renumber = |p: &mut Paragraph| {
        for i in &mut p.inlines {
            if let Inline::NoteRef { kind: NoteKind::Foot, id, .. } | Inline::NoteMark(NoteKind::Foot, id, _) = i
                && let Some(n) = to.get(id)
            {
                *id = *n;
            }
        }
    };
    for b in doc.sections.iter_mut().map(|s| &mut s.blocks).chain(doc.footnotes.values_mut()) {
        crate::docx::fields::paras(b, &mut renumber);
    }
    let mut e = Editor::with_document(doc, fonts);
    e.complete(fonts);
    let back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts).expect("reads back");
    assert!(back.document().footnotes.keys().all(|id| *id >= 1), "{:?}", back.document().footnotes.keys());
    assert_eq!(notes_in_order(back.document()), notes_in_order(e.document()), "each note where it was");
    assert_eq!(pages_of(&back), pages_of(&e), "laid out alike");
}

/// Notes numbered as separators (0 and below, as a document read can number them) generate a package that reads back
/// with them numbered after the others, their references with them, laid out alike; a header a section shows as its
/// footer too generates as a header and a footer of the same content, and a footer no section shows any more is
/// written as the writer writes one and lays out nowhere.
#[test]
fn notes_numbered_as_separators_and_shared_stories_generate() {
    use crate::docx::NoteKind;
    let fonts = fonts();
    let mut doc = noted(fonts).document().clone();
    let mut ids: Vec<i64> = doc.footnotes.keys().copied().collect();
    ids.sort_unstable();
    let to: std::collections::HashMap<i64, i64> = ids.iter().zip([0, -1]).map(|(a, b)| (*a, b)).collect();
    doc.footnotes = doc.footnotes.drain().map(|(k, v)| (to.get(&k).copied().unwrap_or(k), v)).collect();
    let mut renumber = |p: &mut Paragraph| {
        for i in &mut p.inlines {
            if let Inline::NoteRef { kind: NoteKind::Foot, id, .. } | Inline::NoteMark(NoteKind::Foot, id, _) = i
                && let Some(n) = to.get(id)
            {
                *id = *n;
            }
        }
    };
    for b in doc.sections.iter_mut().map(|s| &mut s.blocks).chain(doc.footnotes.values_mut()) {
        crate::docx::fields::paras(b, &mut renumber);
    }
    assert!(doc.footnotes.keys().all(|id| *id < 1) && doc.footnotes.len() == 2, "{:?}", doc.footnotes.keys());
    let mut e = Editor::with_document(doc, fonts);
    e.complete(fonts);
    let back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts).expect("reads back");
    assert!(back.document().footnotes.keys().all(|id| *id >= 1), "{:?}", back.document().footnotes.keys());
    assert_eq!(notes_in_order(back.document()), notes_in_order(e.document()), "each note where it was");
    assert_eq!(pages_of(&back), pages_of(&e), "laid out alike");

    let mut doc = with_headers().document().clone();
    let (header, footer) = (doc.sections[0].headers[0].expect("a header"), doc.sections[0].footers[0].expect("a footer"));
    doc.sections[0].footers[0] = Some(header);
    doc.sections.iter_mut().for_each(|s| s.footers.iter_mut().filter(|f| **f == Some(footer)).for_each(|f| *f = Some(header)));
    let mut e = Editor::with_document(doc, fonts);
    e.complete(fonts);
    let back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts).expect("reads back");
    let d = back.document();
    let (h, f) = (d.sections[0].headers[0].expect("a header"), d.sections[0].footers[0].expect("a footer"));
    assert_ne!(h, f, "a footer of its own");
    let text = |b: &[Block]| {
        all_paras(b)
            .into_iter()
            .flat_map(|p| &p.inlines)
            .filter_map(|i| if let Inline::Text(t, _) = i { Some(t.clone()) } else { None })
            .collect::<String>()
    };
    assert_eq!(text(&d.stories[&h]), text(&d.stories[&f]), "of the header's content");
    assert_eq!(pages_of(&back), pages_of(&e), "laid out alike");
}

/// The test fixture `name` with its glossary, its body its first paragraph alone (the glossary's family is its building
/// blocks and their definitions).
fn glossary_fixture(name: &str) -> Editor {
    let mut doc = fixture(name).document().clone();
    let first = doc.sections[0].blocks.iter().find(|b| matches!(b, Block::Para(_))).cloned().expect("a paragraph");
    doc.sections.truncate(1);
    doc.sections[0].blocks = vec![first];
    let mut e = Editor::with_document(doc, fonts());
    e.complete(fonts());
    e
}

/// The document with sub-templates, its building blocks in a glossary with styles and lists of its own, generated: the
/// schema check validates it.
pub(crate) fn generated_glossary_package() -> Vec<u8> {
    crate::docx::write::generate(glossary_fixture("editor/FX-SUBTEMPLATES.docx").document()).expect("generates")
}

/// Each building block of `d`'s glossary: its name, category and gallery, and each body paragraph's style and text.
fn building_blocks_of(d: &Document) -> Vec<(String, String, crate::docx::Gallery, Vec<(Option<String>, String)>)> {
    let paras = |b: &[Block]| {
        all_paras(b)
            .into_iter()
            .map(|p| {
                let text = p.inlines.iter().filter_map(|i| if let Inline::Text(t, _) = i { Some(t.as_str()) } else { None }).collect();
                (p.style.style_id.clone(), text)
            })
            .collect()
    };
    let parts = d.glossary.iter().flat_map(|g| &g.parts).filter(|b| b.state != crate::docx::PartState::Removed);
    parts.map(|b| (b.name.clone(), b.category.clone(), b.gallery.clone(), paras(&b.body))).collect()
}

/// A glossary generates a glossary part with styles and lists of its own that reads back with the same building
/// blocks, of the same bodies in the same styles, the glossary's styles and lists joining the document's as they did,
/// laid out alike; one removed since reading is left out.
#[test]
fn glossaries_generate_a_package_that_reads_back_the_same() {
    for name in ["editor/FX-SUBTEMPLATES.docx", "editor/FX-MERGE-CONTROLS.docx"] {
        let mut e = glossary_fixture(name);
        let made = building_blocks_of(e.document());
        assert!(!made.is_empty(), "{name}: building blocks");
        let bytes = crate::docx::write::generate(e.document()).expect("generates");
        let mut back = Editor::open(&bytes, fonts()).expect("reads back");
        assert_eq!(dump(&mut e), dump(&mut back), "{name}: the same document, laid out alike");
        assert_eq!(building_blocks_of(back.document()), made, "{name}: the same building blocks");
        let glossary_styles = |e: &Editor| {
            let d = e.document().definitions.clone().expect("styles");
            let mut v: Vec<String> = d
                .cascade()
                .styles
                .styles
                .values()
                .filter(|s| s.origin == crate::format::DefinedIn::Glossary)
                .map(|s| s.style.id.to_string())
                .collect();
            v.sort();
            v
        };
        assert_eq!(glossary_styles(&back), glossary_styles(&e), "{name}: the glossary's styles");
    }
    let mut doc = glossary_fixture("editor/FX-SUBTEMPLATES.docx").document().clone();
    let g = doc.glossary.as_mut().expect("a glossary");
    let gone = g.parts[0].name.clone();
    g.parts[0].state = crate::docx::PartState::Removed;
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates")).expect("reads back");
    let names: Vec<&str> = back.glossary.iter().flat_map(|g| &g.parts).map(|b| b.name.as_str()).collect();
    assert!(!names.contains(&gone.as_str()) && names.len() + 1 == doc.glossary.as_ref().map_or(0, |g| g.parts.len()), "{names:?}");
}

/// A package of the blank document's with a paragraph before and after imported HTML (`café`, bold), text over two
/// lines and a document keeping its own formatting, each a `w:altChunk` naming a part of its own.
fn with_imports() -> Vec<u8> {
    let body = concat!(
        r#"<w:p><w:r><w:t>Before</w:t></w:r></w:p><w:altChunk r:id="rIdA1"/><w:altChunk r:id="rIdA2"/>"#,
        r#"<w:altChunk r:id="rIdA3"><w:altChunkPr><w:matchSrc/></w:altChunkPr></w:altChunk><w:p><w:r><w:t>After</w:t></w:r></w:p>"#
    );
    let src = with_strong_style(body);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(src.clone())).expect("the package");
    let mut text = |name: &str| {
        let mut s = String::new();
        z.by_name(name).expect("a part").read_to_string(&mut s).expect("text");
        s
    };
    let (rels, types) = (text("word/_rels/document.xml.rels"), text("[Content_Types].xml"));
    let rel = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/aFChunk";
    let chunks = [
        ("rIdA1", "afchunk.htm", "text/html"),
        ("rIdA2", "afchunk.txt", "text/plain"),
        ("rIdA3", "afchunk.docx", "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"),
    ];
    let added: String = chunks.iter().map(|(id, t, _)| format!(r#"<Relationship Id="{id}" Type="{rel}" Target="{t}"/>"#)).collect();
    let rels = rels.replacen("</Relationships>", &format!("{added}</Relationships>"), 1);
    let added: String = chunks.iter().map(|(_, t, c)| format!(r#"<Override PartName="/word/{t}" ContentType="{c}"/>"#)).collect();
    let types = types.replacen("</Types>", &format!("{added}</Types>"), 1);
    let inner = with_strong_style(r#"<w:p><w:pPr><w:pStyle w:val="Strong"/></w:pPr><w:r><w:t>An imported document</w:t></w:r></w:p>"#);
    let parts = [
        ("word/_rels/document.xml.rels".to_string(), rels.into_bytes()),
        ("[Content_Types].xml".to_string(), types.into_bytes()),
        ("word/afchunk.htm".to_string(), "<html><body><p>Imported <b>HTML</b>, caf\u{e9}</p></body></html>".as_bytes().to_vec()),
        ("word/afchunk.txt".to_string(), b"Plain line one\r\nline two".to_vec()),
        ("word/afchunk.docx".to_string(), inner),
    ];
    crate::docx::write::repackage(&src, &parts, zip::CompressionMethod::Deflated).expect("repackages")
}

/// What `d` imports, in order: HTML and text as read, and whether each document keeps its own formatting.
fn imports(d: &Document) -> Vec<Result<Rc<str>, bool>> {
    d.alt_chunks
        .iter()
        .map(|c| match &c.content {
            crate::docx::AltContent::Html(t) | crate::docx::AltContent::Text(t) => Ok(t.clone()),
            crate::docx::AltContent::Document { match_src, .. } => Err(*match_src),
        })
        .collect()
}

/// A document read with imported content (`w:altChunk`) the editor hasn't brought in generates a package importing the
/// same, each as a part of its own in its placeholder's place: HTML and text as read, a document generated, keeping
/// its own formatting as it did; opened, each brings in what the document read does.
#[test]
fn imported_content_generates_as_parts_of_its_own() {
    let src = with_imports();
    let doc = crate::docx::read(&src).expect("reads");
    let held = imports(&doc);
    assert_eq!(held.len(), 3, "{held:?}");
    assert!(matches!(&held[0], Ok(h) if h.contains("caf\u{e9}")) && held[2] == Err(true), "{held:?}");
    let bytes = crate::docx::write::generate(&doc).expect("generates");
    let back = crate::docx::read(&bytes).expect("reads back");
    assert_eq!(imports(&back), held, "the same imports");
    let (mut a, mut b) = (Editor::open(&src, fonts()).expect("opens"), Editor::open(&bytes, fonts()).expect("opens"));
    assert!(a.document().alt_chunks.is_empty() && b.document().alt_chunks.is_empty(), "brought in");
    assert_eq!(dump(&mut a), dump(&mut b), "the same content brought in, laid out alike");
}

// Drawing leftovers

/// Frames its paragraphs' `w:framePr` makes floats of: two groups placed by the page and the margin, one before a
/// table (anchored at the end of the paragraph before it), one ending the body, one after a page break and one in a
/// cell.
fn framed_body() -> String {
    let frame = |anchor: &str, y: u32, text: &str| {
        format!(
            r#"<w:p><w:pPr><w:framePr w:w="2880" w:h="720" w:hRule="exact" w:hSpace="180" w:wrap="around" w:vAnchor="{anchor}" w:hAnchor="page" w:x="1500" w:y="{y}"/><w:suppressOverlap/></w:pPr><w:r><w:t>{text}</w:t></w:r></w:p>"#
        )
    };
    let para = |text: &str| format!("<w:p><w:r><w:t>{text}</w:t></w:r></w:p>");
    let table = |content: &str| format!(r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc>{content}</w:tc></w:tr></w:tbl>"#);
    let broken = r#"<w:p><w:pPr><w:pageBreakBefore/><w:framePr w:w="1440" w:wrap="notBeside" w:vAnchor="margin" w:hAnchor="margin" w:xAlign="center" w:y="400"/></w:pPr><w:r><w:t>After a break</w:t></w:r></w:p>"#;
    [
        frame("page", 2000, "First"),
        frame("page", 2000, "Its second paragraph"),
        frame("margin", 400, "Another"),
        para("Anchor"),
        frame("page", 6000, "Before a table"),
        table(&para("Cell")),
        para("Between"),
        broken.to_string(),
        para("Broken"),
        table(&format!("{}{}", frame("page", 9000, "In a cell"), para("Cell anchor"))),
        para("Last"),
        frame("margin", 1200, "Ending the body"),
    ]
    .concat()
}

/// A document read with frames ([`framed_body`]).
fn framed() -> Editor {
    Editor::open(&with_strong_style(&framed_body()), fonts()).expect("reads")
}

/// Drawings and frames the model holds with no command to make them, generated: the schema check validates it.
pub(crate) fn generated_drawing2_package() -> Vec<u8> {
    // But the effect of another namespace, which the schema has no place for
    let body = format!("{}{}{}", kept_drawings_body().replace(r#"<x:twinkle xmlns:x="urn:x" val="2"/>"#, ""), word_art_body(), framed_body());
    let e = Editor::open(&with_strong_style(&body), fonts()).expect("reads");
    crate::docx::write::generate(e.document()).expect("generates")
}

/// Each frame in `d`'s sections (their tables' too), in order: where its float is placed and how it wraps, and each of
/// its paragraphs' own frame and text.
fn frames(d: &Document) -> Vec<String> {
    let mut out = Vec::new();
    for p in d.sections.iter().flat_map(|s| all_paras(&s.blocks)) {
        for i in &p.inlines {
            let Inline::Float(f, _) = i else { continue };
            let Some(tb) = f.text_box.as_ref().filter(|_| crate::docx::origin::FloatOrigin::is_frame(&**f)) else { continue };
            let paras: Vec<String> = all_paras(&tb.blocks)
                .into_iter()
                .map(|q| format!("{:?} {}", q.style.direct.get().frame, story_text(&[Block::Para(q.clone())]).trim_end()))
                .collect();
            out.push(format!(
                "{} {} {} {:?} {:?} {:?} {} {:?} {:?} {} {:?} {:?} {} {paras:?}",
                f.w,
                f.h,
                f.auto_w,
                f.h_relative,
                f.h_align,
                f.v_relative,
                f.v_offset,
                f.v_align,
                f.wrap,
                f.allow_overlap,
                f.dist,
                tb.auto_fit,
                f.h_offset
            ));
        }
    }
    out
}

/// Generated, frames read as floats are written as the paragraphs they were read from, each with its `w:framePr`, and
/// read back as the same floats where they were; so are a fixture's.
#[test]
fn frames_generate_as_their_paragraphs() {
    let fonts = fonts();
    let mut e = framed();
    let held = frames(e.document());
    assert_eq!(held.len(), 6, "{held:#?}");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(frames(back.document()), held, "the same frames");
    for name in ["layout/suppress-overlap-c15.docx", "layout/vertical-directions.docx"] {
        let mut e = fixture(name);
        let held = frames(e.document());
        assert!(!held.is_empty(), "{name}: frames");
        let mut back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts).expect("reads back");
        assert_eq!(dump(&mut e), dump(&mut back), "{name}: the same document, laid out alike");
        assert_eq!(frames(back.document()), held, "{name}: the same frames");
    }
}

/// A picture whose bytes are of no image type the writer knows generates with its bytes as they are, in a part of its
/// own typed by its name, and reads back the same.
#[test]
fn a_picture_of_an_unknown_type_generates_with_its_bytes() {
    let mut e = fixture("editor/FX-bad-image.docx");
    let images = |d: &Document| pictures(d).into_iter().map(|(_, bytes)| bytes).collect::<Vec<_>>();
    let held = images(e.document());
    assert!(held.len() == 1 && crate::docx::image::image_type(&held[0]).is_none(), "an unknown image: {held:?}");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).expect("a package");
    let mut types = String::new();
    z.by_name("[Content_Types].xml").expect("content types").read_to_string(&mut types).expect("text");
    assert!(types.contains(r#"<Override PartName="/word/media/ceimage1.bin" ContentType="application/octet-stream"/>"#), "{types}");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(images(back.document()), held, "the same bytes");
}

/// `graphic` in a floating drawing at `x`, `y` points (`w` by `h`), its graphic data of `uri`, its namespaces declared
/// on it.
fn drawing_of(x: i64, y: i64, w: i64, h: i64, id: u32, uri: &str, graphic: &str) -> String {
    use crate::layout::tests::shapes::anchor;
    const NS: &str = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape" xmlns:wpg="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup" xmlns:wpc="http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas""#;
    anchor(x, y, w, h, id, false, id, graphic)
        .replacen("<w:drawing>", &format!("<w:drawing {NS}>"), 1)
        .replace(r#"uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#, &format!(r#"uri="{uri}""#))
        .replace(r#"uri="http://schemas.microsoft.com/office/word/2010/wordprocessingGroup""#, &format!(r#"uri="{uri}""#))
}

/// Drawings holding what the model keeps as DOCX remainders: a shape with a text warp, 3-D text, 3-D, an effect of
/// another namespace and an overlay naming a picture by relationship; a chart and a diagram without its drawing, each
/// naming its parts by relationship; a group holding a decorative shape, a graphic frame of its own data and a group
/// without shapes; a drawing canvas holding a group and a graphic frame; a shape of a custom geometry whose adjust
/// values share a name; and groups nested 70 deep.
fn kept_drawings_body() -> String {
    use crate::layout::tests::shapes::sp;
    const WPS: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingShape";
    const WPG: &str = "http://schemas.microsoft.com/office/word/2010/wordprocessingGroup";
    let warped = sp(0, 0, 144, 72, "rect", "", "FF0000")
        .replace(
            "<wps:bodyPr/>",
            r#"<wps:bodyPr anchor="t"><a:prstTxWarp prst="textArchUp"><a:avLst/></a:prstTxWarp><a:noAutofit/><a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d><a:sp3d extrusionH="12700"/></wps:bodyPr>"#,
        )
        .replace(
            "</a:ln></wps:spPr>",
            concat!(
                r#"</a:ln><a:effectLst><a:blur rad="12700"/><a:fillOverlay blend="mult"><a:blipFill><a:blip r:embed="rId77"/></a:blipFill></a:fillOverlay>"#,
                r#"<x:twinkle xmlns:x="urn:x" val="2"/></a:effectLst><a:scene3d><a:camera prst="isometricTopUp"/><a:lightRig rig="flat" dir="t"/></a:scene3d><a:sp3d><a:bevelT w="12700"/></a:sp3d></wps:spPr>"#
            ),
        );
    let chart = r#"<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId11"/>"#;
    let diagram =
        r#"<dgm:relIds xmlns:dgm="http://schemas.openxmlformats.org/drawingml/2006/diagram" r:dm="rId12" r:lo="rId13" r:qs="rId14" r:cs="rId15"/>"#;
    let frame = concat!(
        r#"<wpg:graphicFrame><wpg:cNvPr id="31" name="Frame"/><wpg:cNvFrPr/><wpg:xfrm><a:off x="914400" y="0"/><a:ext cx="914400" cy="457200"/></wpg:xfrm>"#,
        r#"<a:graphic><a:graphicData uri="urn:x-test"><x:thing xmlns:x="urn:x" n="1"/></a:graphicData></a:graphic></wpg:graphicFrame>"#
    );
    let empty = r#"<wpg:grpSp><wpg:cNvPr id="32" name="Empty"/><wpg:cNvGrpSpPr/><wpg:grpSpPr><a:xfrm><a:off x="0" y="457200"/><a:ext cx="457200" cy="457200"/></a:xfrm></wpg:grpSpPr></wpg:grpSp>"#;
    let group = |inner: &str| {
        format!(
            r#"<wpg:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="1828800" cy="914400"/><a:chOff x="0" y="0"/><a:chExt cx="1828800" cy="914400"/></a:xfrm></wpg:grpSpPr>{inner}"#
        )
    };
    let decorative = r#"<wps:wsp><wps:cNvPr id="30" name="Decorative"><a:extLst><a:ext uri="{C183D7F6-B498-43B3-948B-1728B52AA6E4}"><adec:decorative xmlns:adec="http://schemas.microsoft.com/office/drawing/2017/decorative" val="1"/></a:ext></a:extLst></wps:cNvPr>"#;
    let deco = sp(0, 0, 72, 36, "rect", "", "00FF00").replacen("<wps:wsp>", decorative, 1);
    let framed = format!("<wpg:wgp><wpg:cNvGrpSpPr/>{}</wpg:wgp>", group(&format!("{deco}{frame}{empty}")));
    let inner = format!(
        r#"<wpg:wgp><wpg:cNvPr id="40" name="Inner"/><wpg:cNvGrpSpPr/>{}</wpg:wgp>"#,
        group(&format!("{}{}", sp(0, 0, 72, 36, "rect", "", "FF00FF"), sp(80, 0, 36, 36, "ellipse", "", "00FFFF")))
    );
    let canvas = format!(
        r#"<wpc:wpc><wpc:bg><a:noFill/></wpc:bg>{}{inner}{}</wpc:wpc>"#,
        sp(0, 300, 72, 36, "rect", "", "FFFF00"),
        frame.replace("wpg:graphicFrame", "wpc:graphicFrame")
    );
    let custom = sp(0, 0, 144, 72, "rect", "", "808080").replace(
        r#"<a:prstGeom prst="rect"><a:avLst/></a:prstGeom>"#,
        concat!(
            r#"<a:custGeom><a:avLst><a:gd name="adj" fmla="val 5000"/><a:gd name="adj" fmla="val 7000"/></a:avLst><a:gdLst><a:gd name="g" fmla="*/ h adj 100000"/></a:gdLst>"#,
            r#"<a:ahLst/><a:cxnLst/><a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="0" y="0"/></a:moveTo><a:lnTo><a:pt x="100" y="g"/></a:lnTo><a:lnTo><a:pt x="0" y="100"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#
        ),
    );
    let mut nested = sp(0, 0, 72, 36, "ellipse", "", "0000FF");
    for k in 0..70 {
        nested = format!(r#"<wpg:grpSp><wpg:cNvPr id="{}" name="Level {k}"/><wpg:cNvGrpSpPr/>{}</wpg:grpSp>"#, 100 + k, group(&nested));
    }
    let nested = format!("<wpg:wgp><wpg:cNvGrpSpPr/>{}</wpg:wgp>", group(&nested));
    format!(
        "<w:p><w:r><w:t>Drawings</w:t></w:r>{}{}{}{}{}{}{}</w:p>",
        drawing_of(100, 100, 144, 72, 1, WPS, &warped),
        drawing_of(100, 200, 144, 72, 2, "http://schemas.openxmlformats.org/drawingml/2006/chart", chart),
        drawing_of(300, 200, 144, 72, 3, "http://schemas.openxmlformats.org/drawingml/2006/diagram", diagram),
        drawing_of(100, 300, 144, 72, 4, WPG, &framed),
        drawing_of(100, 400, 144, 72, 5, WPG, &nested),
        drawing_of(300, 400, 216, 144, 6, "http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas", &canvas),
        drawing_of(300, 600, 144, 72, 7, WPS, &custom),
    )
}

/// A document read with drawings holding DOCX remainders ([`kept_drawings_body`]).
fn kept_drawings() -> Editor {
    Editor::open(&with_strong_style(&kept_drawings_body()), fonts()).expect("reads")
}

/// `d` with what its drawings keep naming the package it was read from left out, as generating leaves it out.
fn unbound(d: &Document) -> Document {
    let mut d = d.clone();
    for s in &mut d.sections {
        for b in &mut s.blocks {
            if let Block::Para(p) = b {
                for i in &mut p.inlines {
                    if let Inline::Float(f, _) = i
                        && let Some(s) = f.shape.as_deref_mut()
                    {
                        crate::docx::drawing::unbound(s);
                    }
                }
            }
        }
    }
    d
}

/// Generated, what drawings keep as DOCX remainders is written from the model (a text warp and 3-D text in the text
/// body, effects in the effect list, 3-D in the properties, a graphic frame's data), but what names the package it was
/// read from (a chart, a diagram, a picture in an overlay), which is reported as left out; the chart and the diagram
/// read back as the graphics they were, empty, taking their place as they did. Groups nest as deep as reading reads.
#[test]
fn drawings_generate_with_what_they_keep() {
    let mut e = kept_drawings();
    let made = drawings(e.document());
    assert_eq!(made.len(), 7, "{made:#?}");
    let children = |k: usize| made[k].0.as_ref().and_then(|s| s.group()).map(|g| g.children.clone()).unwrap_or_default();
    assert!(children(3)[0].nv.decorative, "a decorative shape in a group");
    let canvas: Vec<bool> = children(5).iter().map(|c| c.group().is_some()).collect();
    assert_eq!(canvas, [false, true, false], "a canvas holding a group");
    let custom = made[6].0.as_ref().and_then(|s| s.sp()).map(|s| s.geom.clone());
    assert!(matches!(custom, Some(crate::drawing::geom::Geometry::Custom(g)) if g.av_names == ["adj", "adj"]), "a custom geometry");
    let raw = |s: &Option<crate::drawing::Shape>| match s.as_ref().map(|s| &s.kind) {
        Some(crate::drawing::ShapeKind::Raw(r)) => r.data.as_ref().map(|d| (d.uri.to_string(), d.content.len())),
        _ => None,
    };
    assert_eq!(raw(&made[1].0), Some(("http://schemas.openxmlformats.org/drawingml/2006/chart".into(), 1)));
    let sp = made[0].0.as_ref().and_then(|s| s.sp()).expect("the warped shape");
    assert_eq!((sp.body.kept.len(), sp.effects.as_ref().map(|e| e.kept.len()), sp.kept.len()), (3, Some(2), 2));
    let depth = |s: &crate::drawing::Shape| s.walk().iter().filter(|(_, c)| c.group().is_some()).count();
    assert_eq!(made[4].0.as_ref().map(depth), Some(71), "groups 71 deep");
    let (bytes, dropped) = crate::docx::write::generate_reporting(e.document()).expect("generates");
    let names: Vec<&str> = dropped.iter().map(|(_, m)| m.split(' ').next().unwrap_or("")).collect();
    assert_eq!(names, ["a:fillOverlay", "c:chart", "dgm:relIds"], "{dropped:?}");
    assert!(dropped.iter().all(|(c, _)| *c == crate::docx::diagnostics::WarningCode::UnsupportedElement));
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    let held = drawings(&unbound(e.document()));
    assert_eq!(raw(&held[1].0), Some(("http://schemas.openxmlformats.org/drawingml/2006/chart".into(), 0)), "the chart's data left out");
    assert_eq!(drawings(back.document()), held, "the same drawings, but what names the package");
    crate::docx::write::generate(back.document()).expect("generates again");
}

/// WordArt in line with text: a VML text path, which DrawingML can't say.
fn word_art_body() -> String {
    concat!(
        r#"<w:p><w:r><w:t>Art: </w:t></w:r><w:r><w:pict xmlns:v="urn:schemas-microsoft-com:vml" xmlns:o="urn:schemas-microsoft-com:office:office">"#,
        r#"<v:shapetype id="_x0000_t136" coordsize="21600,21600" o:spt="136" adj="10800" path="m@7,l@8,m@5,21600l@6,21600e"><v:path textpathok="t"/><v:textpath on="t" fitshape="t"/></v:shapetype>"#,
        r##"<v:shape id="WordArt" type="#_x0000_t136" style="width:144pt;height:36pt" fillcolor="#c00000" stroked="f"><v:textpath style="font-family:&quot;Arial Black&quot;;font-size:36pt;font-weight:bold" string="Hello"/></v:shape>"##,
        r#"</w:pict></w:r><w:r><w:t> after.</w:t></w:r></w:p>"#
    )
    .to_string()
}

/// Generated, WordArt in line with text is written from its markup as VML, and reads back with the same text path,
/// laid out alike.
#[test]
fn word_art_in_line_generates_from_its_markup() {
    let mut e = Editor::open(&with_strong_style(&word_art_body()), fonts()).expect("reads");
    let art = |d: &Document| {
        drawings(d)
            .into_iter()
            .filter_map(|(s, ..)| s.and_then(|s| s.sp().and_then(|sp| sp.text_path.as_deref().cloned())))
            .collect::<Vec<crate::drawing::TextPath>>()
    };
    let held = art(e.document());
    assert!(held.len() == 1 && held[0].string == "Hello" && held[0].family == "Arial Black" && held[0].bold, "{held:?}");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.as_slice())).expect("a package");
    let mut xml = String::new();
    z.by_name("word/document.xml").expect("the body").read_to_string(&mut xml).expect("text");
    assert!(xml.contains("<v:textpath") && !xml.contains("<w:drawing"), "as VML: {xml}");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(drawings(back.document()), drawings(e.document()), "the same drawing");
    assert_eq!(art(back.document()), held);
}

/// Generated, an inline shape holding text reads back as the same shape with the same story, laid out alike: the
/// story's id is an identity reading gives afresh.
#[test]
fn an_inline_shape_with_text_generates_a_package_that_reads_back_the_same() {
    let mut e = fixture("docx-feature-showcase.docx");
    let inline_text = |d: &crate::docx::Document| {
        all_paras(&d.sections[0].blocks).iter().flat_map(|p| &p.inlines).filter(|i| matches!(i, Inline::Picture(p, _) if p.text.is_some())).count()
    };
    assert!(inline_text(e.document()) > 0, "an inline shape with text");
    let mut back = Editor::open(&crate::docx::write::generate(e.document()).expect("generates"), fonts()).expect("reads back");
    assert_eq!(inline_text(back.document()), inline_text(e.document()), "the same shapes with text");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
}

/// Generated, a document's font table reads back as it was: each family's class, pitch, PANOSE classification and
/// character set, and so the generic families its runs fall back to.
#[test]
fn a_font_table_generates_and_reads_back_the_same() {
    let e = fixture("tables.docx");
    let held = &e.document().font_descriptions;
    assert!(held.values().any(|d| d.class.is_some() && d.panose.is_some()), "a described family");
    let back = crate::docx::read(&crate::docx::write::generate(e.document()).expect("generates")).expect("reads back");
    assert_eq!(&back.font_descriptions, held);
    let families = |d: &crate::docx::Document| {
        let mut out = Vec::new();
        for p in all_paras(&d.sections[0].blocks) {
            out.extend(p.inlines.iter().filter_map(Inline::run).map(|r| r.categories));
        }
        out
    };
    assert!(families(e.document()).iter().any(|c| c.iter().any(Option::is_some)), "runs with a generic family");
    assert_eq!(families(&back), families(e.document()));
}

// Joined paragraphs

/// Each paragraph in `d`'s body (in cells and text boxes too) with paragraphs hidden marks joined onto it: where each
/// ends, whether its mark is a style separator, whether it is the paragraph's own, and its authored properties.
fn joins(d: &Document) -> Vec<Vec<(u32, bool, bool, crate::format::ParaProps)>> {
    let part = |j: &crate::docx::JoinedPart| (j.end, j.spec_vanish, j.own, (**j.ppr.get()).clone());
    let paras = d.sections.iter().flat_map(|s| all_paras(&s.blocks));
    paras.filter(|p| !p.joined.is_empty()).map(|p| p.joined.iter().map(part).collect()).collect()
}

/// Generates `e`'s document and reads it back: the same document, laid out alike, its paragraphs joined as they were,
/// with the same hidden marks. The joins read back.
fn joined_back(e: &mut Editor) -> Vec<Vec<(u32, bool, bool, crate::format::ParaProps)>> {
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(e), dump(&mut back), "the same document, laid out alike");
    let held = joins(e.document());
    assert_eq!(joins(back.document()), held, "joined as it was");
    let marks = |e: &Editor| all_paras(&e.document().sections[0].blocks).iter().map(|p| e.hidden_marks(ParaId(p.id))).collect::<Vec<_>>();
    assert_eq!(marks(&back), marks(e), "the same hidden marks");
    held
}

/// The style separator fixtures, compat 12 and 15, generate the paragraphs their joined paragraphs were read as, which
/// read back joined as they were: style separators among them, a separator ending an empty paragraph.
#[test]
fn paragraphs_joined_through_hidden_marks_generate_as_they_were_read() {
    for name in ["layout/spec-vanish-c12.docx", "layout/spec-vanish-c15.docx"] {
        let mut e = fixture(name);
        let held = joined_back(&mut e);
        assert!(held.len() >= 3 && held.iter().flatten().all(|j| j.1), "{name}: style separators: {held:?}");
        assert!(held.iter().flatten().any(|j| j.0 == 0), "{name}: an empty paragraph's");
    }
}

/// A package of the blank document's with a heading run into its paragraph through a vanished mark, in the body and
/// in a table cell, and a paragraph whose own mark is vanished before the table.
fn with_joins() -> Vec<u8> {
    let joined = r#"<w:p><w:pPr><w:pStyle w:val="Strong"/><w:rPr><w:vanish/></w:rPr></w:pPr><w:r><w:t xml:space="preserve">Head </w:t></w:r></w:p><w:p><w:pPr><w:ind w:left="720"/></w:pPr><w:r><w:t>Body</w:t></w:r></w:p>"#;
    let own = r#"<w:p><w:pPr><w:rPr><w:vanish/><w:specVanish/></w:rPr></w:pPr><w:r><w:t>Before the table</w:t></w:r></w:p>"#;
    let cell = format!(
        r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:tcPr><w:tcW w:w="4000" w:type="dxa"/></w:tcPr>{joined}</w:tc></w:tr></w:tbl>"#
    );
    with_strong_style(&format!("{joined}{own}{cell}<w:p/>"))
}

/// An edit typed into a joined paragraph's first part moves where it ends; generated, the paragraphs it is written as
/// end there, in the body and in a cell; a paragraph whose own mark is vanished keeps it.
#[test]
fn a_joined_paragraph_edited_generates_with_its_parts_where_the_edit_moved_them() {
    let mut e = Editor::open(&with_joins(), fonts()).expect("opens");
    let before = joins(e.document());
    assert_eq!(before.len(), 3, "{before:?}");
    assert!(before[1].last().is_some_and(|j| j.2), "its own mark among its joins: {before:?}");
    let heads: Vec<u64> =
        all_paras(&e.document().sections[0].blocks).into_iter().filter(|p| p.joined.len() == 1 && !p.joined[0].own).map(|p| p.id).collect();
    assert_eq!(heads.len(), 2, "in the body and the cell");
    for id in heads {
        e.select_range(ParaId(id), Unit(4), Unit(4), fonts());
        assert!(matches!(e.execute(Command::InsertText("ing".into()), fonts()), Outcome::Changed(_)));
    }
    let after = joined_back(&mut e);
    assert_eq!([after[0][0].0, after[2][0].0], [8, 8], "\"Heading \" ends at 8: {after:?}");
}

/// A style separator made by its command (Ctrl+Alt+Enter) and read again joins its paragraphs, which generate as the
/// paragraphs they were, the first one's mark a style separator.
#[test]
fn a_style_separator_generates_as_the_paragraphs_it_joins() {
    let body =
        r#"<w:p><w:pPr><w:pStyle w:val="Strong"/></w:pPr><w:r><w:t>Run-in heading.</w:t></w:r></w:p><w:p><w:r><w:t>Its paragraph.</w:t></w:r></w:p>"#;
    let mut e = Editor::open(&with_strong_style(body), fonts()).expect("opens");
    let first = all_paras(&e.document().sections[0].blocks)[0].id;
    e.select_range(ParaId(first), Unit(15), Unit(15), fonts());
    assert!(matches!(e.insert_style_separator(fonts()), Outcome::Changed(_)), "a style separator");
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let mut e = Editor::open(&saved, fonts()).expect("reopens");
    let held = joined_back(&mut e);
    assert_eq!(held.len(), 1, "one paragraph: {held:?}");
    assert_eq!((held[0][0].0, held[0][0].1, held[0][0].2), (15, true, false), "the heading's mark a style separator");
    assert_eq!(held[0][0].3.style.as_deref(), Some("Strong"), "the heading's style");
}

/// The joined paragraphs of the body and a cell generated: the schema check validates it.
pub(crate) fn generated_joined_package() -> Vec<u8> {
    crate::docx::write::generate(Editor::open(&with_joins(), fonts()).expect("opens").document()).expect("generates")
}

// Field result formatting

/// A field whose value is an error shows it in its result's run with bold toggled, which reading gives its start
/// again from what it is written with; generated, it reads back so, laid out alike: a code Word takes for a bookmark
/// that isn't there (as the sub-template fixture's), in a bold paragraph and a plain one.
#[test]
fn a_field_s_error_generates_in_the_run_its_value_shows_in() {
    let field = r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> SUBTEMPLATE Violation </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#;
    let body = format!(r#"<w:p><w:pPr><w:pStyle w:val="Strong"/></w:pPr>{field}</w:p><w:p>{field}</w:p>"#);
    let mut e = Editor::open(&with_strong_style(&body), fonts()).expect("opens");
    let starts = |d: &Document| -> Vec<(bool, Option<String>)> {
        let begins = all_paras(&d.sections[0].blocks).into_iter().flat_map(|p| p.inlines.iter());
        begins.filter_map(|i| if let Inline::FieldBegin { run, value, .. } = i { Some((run.bold, value.clone())) } else { None }).collect()
    };
    let error = Some("Error! Bookmark not defined.".to_string());
    assert_eq!(starts(e.document()), [(false, error.clone()), (true, error)], "bold toggled over each result's run");
    let bytes = crate::docx::write::generate(e.document()).expect("generates");
    let mut back = Editor::open(&bytes, fonts()).expect("reads back");
    assert_eq!(dump(&mut e), dump(&mut back), "the same document, laid out alike");
    assert_eq!(starts(back.document()), starts(e.document()));
}

// Guards

/// `body` in [`with_strong_style`]'s package, its last section's settings opening with `sect`, with the parts `added`
/// (name, content type, bytes; no type for a relationships part), the main part naming each of `rels` (id, type,
/// target).
fn guarded(body: &str, sect: &str, rels: &[(&str, &str, &str)], added: &[(&str, &str, &[u8])]) -> Vec<u8> {
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let src = with_strong_style(body);
    let text = |name: &str| {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(src.clone())).expect("the package");
        let mut s = String::new();
        z.by_name(name).expect("a part").read_to_string(&mut s).expect("text");
        s
    };
    let mut document = text("word/document.xml");
    let at = document.rfind("<w:sectPr>").expect("the last section's settings") + "<w:sectPr>".len();
    document.insert_str(at, sect);
    let named: String = rels.iter().map(|(id, kind, target)| format!(r#"<Relationship Id="{id}" Type="{REL}/{kind}" Target="{target}"/>"#)).collect();
    let rels = text("word/_rels/document.xml.rels").replacen("</Relationships>", &format!("{named}</Relationships>"), 1);
    let typed: String = added
        .iter()
        .filter(|(_, ct, _)| !ct.is_empty())
        .map(|(name, ct, _)| format!(r#"<Override PartName="/{name}" ContentType="{ct}"/>"#))
        .collect();
    let types = text("[Content_Types].xml").replacen("</Types>", &format!("{typed}</Types>"), 1);
    let mut parts = vec![
        ("word/document.xml".to_string(), document.into_bytes()),
        ("word/_rels/document.xml.rels".to_string(), rels.into_bytes()),
        ("[Content_Types].xml".to_string(), types.into_bytes()),
    ];
    parts.extend(added.iter().map(|(n, _, b)| (n.to_string(), b.to_vec())));
    crate::docx::write::repackage(&src, &parts, zip::CompressionMethod::Deflated).expect("repackages")
}

/// The namespaces of a header part, a footer part and a glossary part's root.
const PART_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;

/// A header's content type.
const HEADER_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.header+xml";

/// Two sections, the first showing a header of its own; the second a header whose part is missing and a footer whose
/// part isn't XML, which take their places and draw nothing there (not the first section's header); with `glossary`,
/// the building blocks of [`glossary_xml`].
fn unloaded_stories(glossary: bool) -> Vec<u8> {
    let page = r#"<w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/>"#;
    let body = format!(
        r#"<w:p><w:pPr><w:sectPr><w:headerReference w:type="default" r:id="rIdH1"/>{page}</w:sectPr></w:pPr><w:r><w:t>One</w:t></w:r></w:p><w:p><w:r><w:t>Two</w:t></w:r></w:p>"#
    );
    let header = format!(r#"<w:hdr {PART_NS}><w:p><w:r><w:t>First header</w:t></w:r></w:p></w:hdr>"#);
    const FOOTER: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.footer+xml";
    let mut rels = vec![("rIdH1", "header", "header1.xml"), ("rIdH2", "header", "header2.xml"), ("rIdF2", "footer", "footer2.xml")];
    let mut parts: Vec<(&str, &str, &[u8])> = vec![("word/header1.xml", HEADER_TYPE, header.as_bytes()), ("word/footer2.xml", FOOTER, b"not XML")];
    let terms = glossary_xml();
    if glossary {
        rels.push(("rIdG", "glossaryDocument", "glossary/document.xml"));
        parts.push(("word/glossary/document.xml", GLOSSARY_TYPE, terms.as_bytes()));
    }
    guarded(&body, r#"<w:headerReference w:type="default" r:id="rIdH2"/><w:footerReference w:type="default" r:id="rIdF2"/>"#, &rels, &parts)
}

/// Art page borders only the earlier settings of a tracked section change have name their pictures by relationship
/// too: generated, they are left out and reported as the earlier settings'.
#[test]
fn earlier_section_settings_art_borders_are_reported_left_out() {
    let earlier = r#"<w:sectPrChange w:id="1" w:author="A" w:date="2024-01-01T00:00:00Z"><w:sectPr><w:pgSz w:w="12240" w:h="15840"/><w:pgMar w:top="1440" w:right="1440" w:bottom="1440" w:left="1440" w:header="720" w:footer="720" w:gutter="0"/><w:pgBorders><w:top w:val="apples" w:sz="20" w:space="24" r:id="rId9"/></w:pgBorders></w:sectPr></w:sectPrChange>"#;
    let src = guarded("<w:p><w:r><w:t>Body</w:t></w:r></w:p>", earlier, &[], &[]);
    let doc = crate::docx::read(&src).expect("reads");
    let change = doc.sections[0].change.as_deref().expect("a tracked section change");
    assert!(
        change.previous.page_borders_direct.get().as_deref().and_then(|b| b.foreign.as_deref()).is_some(),
        "the earlier art borders' picture kept"
    );
    let (bytes, dropped) = crate::docx::write::generate_reporting(&doc).expect("generates");
    let said: Vec<&str> = dropped.iter().map(|(_, m)| m.as_str()).collect();
    assert_eq!(said, ["section 1: its earlier settings' page borders' pictures left out"]);
    let back = crate::docx::read(&bytes).expect("reads back");
    let earlier = back.sections[0].change.as_deref().expect("still tracked");
    let kept = earlier.previous.page_borders_direct.get().clone().and_then(|b| b.foreign.clone());
    assert!(kept.is_none_or(|f| f.attributes.iter().all(|a| &*a.name.ns != crate::docx::xml::R)), "no relationship");
}

/// A header or footer whose part didn't load (missing, or not XML) takes its place and draws nothing; generated, it is
/// an empty story of the document's default paragraph, which takes the place as it did, reported: laid out alike.
#[test]
fn a_header_or_footer_whose_part_did_not_load_generates_empty() {
    let src = unloaded_stories(false);
    let doc = crate::docx::read(&src).expect("reads");
    let second = &doc.sections[1];
    let ids = [second.headers[0], second.footers[0]];
    assert!(
        ids.iter().all(|id| id.is_some_and(|id| !doc.stories.contains_key(&id))),
        "each takes its place without content: {:?} {:?}",
        doc.sections.iter().map(|s| (s.headers, s.footers)).collect::<Vec<_>>(),
        doc.stories.keys().collect::<Vec<_>>()
    );
    let (bytes, dropped) = crate::docx::write::generate_reporting(&doc).expect("generates");
    let said: Vec<&str> = dropped.iter().map(|(_, m)| m.as_str()).collect();
    assert_eq!(said, ["section 2: a header part that didn't load, written empty", "section 2: a footer part that didn't load, written empty"]);
    assert!(dropped.iter().all(|(c, _)| *c == crate::docx::diagnostics::WarningCode::UnsupportedElement));
    let back = crate::docx::read(&bytes).expect("reads back");
    let res = back.definitions.as_deref().expect("styles");
    let default = res.cascade().styles.default_paragraph.clone();
    for id in [back.sections[1].headers[0], back.sections[1].footers[0]] {
        let story = id.and_then(|id| back.stories.get(&id)).expect("a story");
        assert!(
            matches!(story.as_slice(), [Block::Para(p)] if p.inlines.is_empty() && p.style.style_id.as_deref() == default.as_deref()),
            "an empty paragraph of the default style: {story:?}"
        );
    }
    // Laid out alike but for the empty stories, which draw nothing and move nothing: the dump lists them, and their
    // empty lines in their places
    let (mut a, mut b) = (Editor::open(&src, fonts()).expect("opens"), Editor::open(&bytes, fonts()).expect("opens"));
    let (a, b) = (drawn_text(&mut a), drawn_text(&mut b));
    assert_eq!(a, b, "the same text drawn in the same places");
    assert_eq!(a.iter().filter(|l| l.contains("First header")).count(), 1, "the first section's header, on its page alone");
    crate::docx::write::generate(&back).expect("generates again");
}

/// `e`'s body paragraphs as the dump lists them, then each page and the text drawn on it, where, but by which paragraph
/// and line.
fn drawn_text(e: &mut Editor) -> Vec<String> {
    let v = crate::editing::inspect::inspect(e, "dump", true);
    let pages = crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts()), e.document());
    let drawn = pages.lines().filter(|l| l.starts_with("page") || l.starts_with("G ") && !l.contains(r#"chars """#)).map(|l| {
        match (l.find(" para "), l.find(" glyphs ")) {
            (Some(a), Some(b)) => format!("{}{}", &l[..a], &l[b..]),
            _ => l.to_string(),
        }
    });
    std::iter::once(v["dump"]["paragraphs"].to_string()).chain(drawn).collect()
}

/// A glossary's content type.
const GLOSSARY_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml";

/// A glossary part of four building blocks: one plain, one ending with section settings of its own (a landscape page),
/// one with section settings naming a header in the package, and one without a name, which reading leaves out.
fn glossary_xml() -> String {
    let part = |name: &str, body: &str| {
        format!(
            r#"<w:docPart><w:docPartPr>{name}<w:category><w:name w:val="General"/><w:gallery w:val="autoTxt"/></w:category></w:docPartPr><w:docPartBody>{body}</w:docPartBody></w:docPart>"#
        )
    };
    let named = |n: &str| format!(r#"<w:name w:val="{n}"/>"#);
    let parts = [
        part(&named("Plain"), r#"<w:p><w:r><w:t>Plain body</w:t></w:r></w:p>"#),
        part(
            &named("Landscape"),
            r#"<w:p><w:r><w:t>Wide body</w:t></w:r></w:p><w:sectPr w:rsidR="00A1B2C3"><w:pgSz w:w="15840" w:h="12240" w:orient="landscape"/></w:sectPr>"#,
        ),
        part(
            &named("Headed"),
            r#"<w:p><w:r><w:t>Headed body</w:t></w:r></w:p><w:sectPr><w:headerReference w:type="default" r:id="rId9"/></w:sectPr>"#,
        ),
        part("", r#"<w:p><w:r><w:t>Nameless</w:t></w:r></w:p>"#),
    ];
    format!(r#"<w:glossaryDocument {PART_NS}><w:docParts>{}</w:docParts></w:glossaryDocument>"#, parts.concat())
}

/// [`glossary_xml`]'s building blocks in a package of their own.
fn glossary_with_sections() -> Vec<u8> {
    let xml = glossary_xml();
    guarded("<w:p/>", "", &[("rIdG", "glossaryDocument", "glossary/document.xml")], &[("word/glossary/document.xml", GLOSSARY_TYPE, xml.as_bytes())])
}

/// A building block's section settings are held as read and generated at the end of its body: those naming the
/// package they were read from (a header) left out and reported, the building block then editable; a building block
/// reading left out (without a name) reported too. Saved unedited, the package is as read.
#[test]
fn building_blocks_generate_with_their_section_settings() {
    let src = glossary_with_sections();
    let (doc, session) = crate::docx::read_editable(&src).expect("reads");
    assert_eq!(crate::docx::write::save(&doc, &session).expect("saves"), src, "saved unedited, as read");
    let g = doc.glossary.as_ref().expect("a glossary");
    let held = |g: &crate::docx::Glossary| -> Vec<(String, bool, Option<(String, bool)>)> {
        g.parts.iter().map(|b| (b.name.clone(), b.editable, b.section.as_deref().map(|s| (s.payload.to_string(), s.package_bound)))).collect()
    };
    let wide = r#"<w:sectPr w:rsidR="00A1B2C3"><w:pgSz w:w="15840" w:h="12240" w:orient="landscape"/></w:sectPr>"#.to_string();
    let headed = r#"<w:sectPr><w:headerReference w:type="default" r:id="rId9"/></w:sectPr>"#.to_string();
    assert_eq!(
        held(g),
        [("Plain".into(), true, None), ("Landscape".into(), false, Some((wide.clone(), false))), ("Headed".into(), false, Some((headed, true)))]
    );
    assert_eq!(g.unread, 1, "the nameless one left out");
    let (bytes, dropped) = crate::docx::write::generate_reporting(&doc).expect("generates");
    let said: Vec<&str> = dropped.iter().map(|(_, m)| m.as_str()).collect();
    assert_eq!(
        said,
        [
            "building block Headed: its section settings refer to the package it was read from: left out",
            "a building block without a name or a body: left out"
        ]
    );
    let back = crate::docx::read(&bytes).expect("reads back");
    let g = back.glossary.as_ref().expect("a glossary");
    assert_eq!(held(g), [("Plain".into(), true, None), ("Landscape".into(), false, Some((wide, false))), ("Headed".into(), true, None)]);
    assert_eq!(g.unread, 0);
    let (mut a, mut b) = (Editor::open(&src, fonts()).expect("opens"), Editor::open(&bytes, fonts()).expect("opens"));
    assert_eq!(dump(&mut a), dump(&mut b), "laid out alike");
    let (_, again) = crate::docx::write::generate_reporting(&back).expect("generates again");
    assert!(again.is_empty(), "nothing more left out: {again:?}");
}

/// A glossary whose building blocks were all removed since reading generates as no glossary, and reads back with none.
#[test]
fn a_glossary_of_removed_building_blocks_generates_none() {
    let mut doc = crate::docx::read(&glossary_with_sections()).expect("reads");
    let g = doc.glossary.as_mut().expect("a glossary");
    g.parts.iter_mut().for_each(|b| b.state = crate::docx::PartState::Removed);
    g.unread = 0;
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates")).expect("reads back");
    assert!(back.glossary.is_none(), "no glossary");
}

/// The headers and footers whose parts didn't load and the building blocks of [`unloaded_stories`], generated: the
/// schema check validates it.
pub(crate) fn generated_guards_package() -> Vec<u8> {
    let src = unloaded_stories(true);
    crate::docx::write::generate(&crate::docx::read(&src).expect("reads")).expect("generates")
}

/// A header ending with imported HTML and a cell ending with imported text, as reading reads them: the story closes
/// with their placeholders.
fn imports_ending_stories() -> Vec<u8> {
    let header = format!(r#"<w:hdr {PART_NS}><w:p><w:r><w:t>Head</w:t></w:r></w:p><w:altChunk r:id="rIdA"/></w:hdr>"#);
    let rels = r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rIdA" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/aFChunk" Target="afchunk.htm"/></Relationships>"#;
    let cell = r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p><w:r><w:t>Cell</w:t></w:r></w:p><w:altChunk r:id="rIdB"/></w:tc></w:tr></w:tbl><w:p/>"#;
    let html = "<html><body><p>Imported <b>HTML</b></p></body></html>";
    guarded(
        cell,
        r#"<w:headerReference w:type="default" r:id="rIdH"/>"#,
        &[("rIdH", "header", "header1.xml"), ("rIdB", "aFChunk", "afchunk.txt")],
        &[
            ("word/header1.xml", HEADER_TYPE, header.as_bytes()),
            ("word/_rels/header1.xml.rels", "", rels.as_bytes()),
            ("word/afchunk.htm", "text/html", html.as_bytes()),
            ("word/afchunk.txt", "text/plain", b"Imported text"),
        ],
    )
}

/// Whether the last block of each of `d`'s headers and of its first table's cell is a placeholder of imported content.
fn ending_imports(d: &Document) -> Vec<bool> {
    let placeholder = |b: &[Block]| matches!(b.last(), Some(Block::Para(p)) if d.alt_chunks.iter().any(|c| c.para == p.id));
    let cell = d.sections[0].blocks.iter().find_map(|b| if let Block::Table(t) = b { Some(&t.rows[0].cells[0].blocks) } else { None });
    d.stories.values().map(|s| placeholder(s)).chain(cell.map(|c| placeholder(c))).collect()
}

/// Imported content ending a header and a cell, as reading reads it, generates where it was: those stories end with
/// it again, importing the same; opened, each brings in what the document read does.
#[test]
fn imported_content_ending_a_story_generates_where_it_was() {
    let src = imports_ending_stories();
    let doc = crate::docx::read(&src).expect("reads");
    assert_eq!(ending_imports(&doc), [true, true], "the header and the cell end with their placeholders");
    let bytes = crate::docx::write::generate(&doc).expect("generates");
    let back = crate::docx::read(&bytes).expect("reads back");
    assert_eq!(ending_imports(&back), [true, true]);
    assert_eq!(imports(&back), imports(&doc), "the same imports");
    let (mut a, mut b) = (Editor::open(&src, fonts()).expect("opens"), Editor::open(&bytes, fonts()).expect("opens"));
    assert_eq!(dump(&mut a), dump(&mut b), "the same content brought in, laid out alike");
}

/// A header importing content that a section shows as its footer too generates as a header and a footer of their own,
/// each importing it in its placeholder's place.
#[test]
fn imported_content_in_a_shared_story_generates_in_both_copies() {
    let mut doc = crate::docx::read(&imports_ending_stories()).expect("reads");
    let header = doc.sections[0].headers.iter().flatten().next().copied().expect("a header");
    doc.sections[0].footers[0] = Some(header);
    let held = imports(&doc);
    let in_header = doc.alt_chunks.iter().filter(|c| doc.stories[&header].iter().any(|b| matches!(b, Block::Para(p) if p.id == c.para))).count();
    assert!(in_header > 0, "the header imports content");
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates")).expect("reads back");
    let footer = back.sections[0].footers[0].expect("a footer");
    assert_ne!(Some(footer), back.sections[0].headers[0], "a footer of its own");
    assert_eq!(ending_imports(&back), [true, true, true], "the header, the footer and the cell end with their placeholders");
    assert_eq!(imports(&back).len(), held.len() + in_header, "the footer imports the header's content too");
}

/// Imported content ending a section another follows, as a hidden section mark after it reads (refused before, as
/// such marks are), can't be written: that section's last paragraph holds its settings.
#[test]
fn imported_content_ending_a_section_another_follows_is_named() {
    let mut doc = crate::docx::read(&with_imports()).expect("reads");
    let is_import = |b: &Block| matches!(b, Block::Para(p) if doc.alt_chunks.iter().any(|c| c.para == p.id));
    let at = doc.sections[0].blocks.iter().position(is_import).expect("an import");
    let mut rest = doc.sections[0].clone();
    rest.blocks = doc.sections[0].blocks.split_off(at + 1);
    doc.sections.push(rest);
    assert_eq!(crate::docx::write::generate(&doc), Err(GenerateError::Unsupported("imported content ending a section another follows")));
}

/// A document importing one whose header and footer parts didn't load generates reporting what generating the import
/// left out, each named by the import it is in.
#[test]
fn an_imported_documents_omissions_are_reported_with_it() {
    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    let body = r#"<w:altChunk r:id="rIdA"/><w:p><w:r><w:t>After</w:t></w:r></w:p>"#;
    let inner = unloaded_stories(false);
    let src = guarded(body, "", &[("rIdA", "aFChunk", "afchunk.docx")], &[("word/afchunk.docx", DOCX, &inner)]);
    let doc = crate::docx::read(&src).expect("reads");
    assert!(matches!(doc.alt_chunks.first().map(|c| &c.content), Some(crate::docx::AltContent::Document { .. })), "an imported document");
    let (_, dropped) = crate::docx::write::generate_reporting(&doc).expect("generates");
    let said: Vec<&str> = dropped.iter().map(|(_, m)| m.as_str()).collect();
    assert_eq!(
        said,
        [
            "imported document 1: section 2: a header part that didn't load, written empty",
            "imported document 1: section 2: a footer part that didn't load, written empty"
        ]
    );
}

/// A package importing a document importing a document, `depth` documents down to one importing HTML.
fn nested_imports(depth: usize) -> Vec<u8> {
    const DOCX: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml";
    let body = r#"<w:altChunk r:id="rIdA"/><w:p><w:r><w:t>After</w:t></w:r></w:p>"#;
    let html = "<html><body><p>Deepest</p></body></html>";
    let mut bytes = guarded(body, "", &[("rIdA", "aFChunk", "afchunk.htm")], &[("word/afchunk.htm", "text/html", html.as_bytes())]);
    for _ in 0..depth {
        bytes = guarded(body, "", &[("rIdA", "aFChunk", "afchunk.docx")], &[("word/afchunk.docx", DOCX, &bytes)]);
    }
    bytes
}

/// What `d` imports, and what each document it imports does, in order, as deep as they go.
fn nested(d: &Document) -> Vec<Vec<Result<Rc<str>, bool>>> {
    let mut out = vec![imports(d)];
    if let Some(crate::docx::AltContent::Document { doc, .. }) = d.alt_chunks.first().map(|c| &c.content) {
        out.extend(nested(doc));
    }
    out
}

/// Imported documents nest as deep as reading nests them, the deepest importing HTML: generated, each imports what it
/// did.
#[test]
fn imports_nested_as_deep_as_reading_reads_them_generate() {
    let src = nested_imports(8);
    let doc = crate::docx::read(&src).expect("reads");
    let held = nested(&doc);
    assert_eq!(held.len(), 9, "{held:?}");
    assert!(matches!(held[8].as_slice(), [Ok(h)] if h.contains("Deepest")), "{held:?}");
    let back = crate::docx::read(&crate::docx::write::generate(&doc).expect("generates")).expect("reads back");
    assert_eq!(nested(&back), held);
}

/// A shape in line with text of a custom geometry naming adjust values as a number (`0`, `5`), a division of the box
/// (`wd2`) and nothing, which its formulas also use, spelled otherwise (`+5`, `wd02`, an argument left out), and its
/// path the nameless one, by an attribute.
fn odd_geometry() -> String {
    let geom = concat!(
        r#"<a:custGeom><a:avLst><a:gd name="0" fmla="val 100"/><a:gd name="wd2" fmla="val 200"/><a:gd name="5" fmla="val 300"/><a:gd name="" fmla="val 400"/></a:avLst>"#,
        r#"<a:gdLst><a:gd name="g" fmla="+- 0 wd02 +5"/><a:gd name="k" fmla="*/ w 1"/></a:gdLst><a:ahLst/><a:cxnLst/><a:rect l="l" t="t" r="r" b="b"/>"#,
        r#"<a:pathLst><a:path w="100" h="100"><a:moveTo><a:pt x="" y="g"/></a:moveTo><a:lnTo><a:pt x="k" y="5"/></a:lnTo><a:lnTo><a:pt x="0" y="100"/></a:lnTo><a:close/></a:path></a:pathLst></a:custGeom>"#
    );
    let (wp, a, wps) = (
        "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing",
        "http://schemas.openxmlformats.org/drawingml/2006/main",
        "http://schemas.microsoft.com/office/word/2010/wordprocessingShape",
    );
    format!(
        r#"<w:p><w:r><w:drawing><wp:inline xmlns:wp="{wp}"><wp:extent cx="914400" cy="914400"/><wp:docPr id="1" name="Shape 1"/><a:graphic xmlns:a="{a}"><a:graphicData uri="{wps}"><wps:wsp xmlns:wps="{wps}"><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="914400" cy="914400"/></a:xfrm>{geom}<a:solidFill><a:srgbClr val="FF0000"/></a:solidFill></wps:spPr><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:inline></w:drawing></w:r></w:p>"#
    )
}

/// The geometry of `d`'s first picture or shape in line with text.
fn first_geometry(d: &Document) -> Option<crate::drawing::geom::Geometry> {
    let paras = d.sections[0].blocks.iter().filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None });
    paras.flat_map(|p| &p.inlines).find_map(|i| match i {
        Inline::Picture(pic, _) => pic.shape.as_deref().and_then(|s| s.sp()).map(|s| s.geom.clone()),
        _ => None,
    })
}

/// A custom geometry whose adjust values are named as numbers, divisions of its box and nothing, and that uses those
/// otherwise, generates with each spelled as reads back as it: the same geometry, laid out alike.
#[test]
fn a_custom_geometry_naming_its_values_as_built_ins_generates() {
    let src = with_strong_style(&odd_geometry());
    let doc = crate::docx::read(&src).expect("reads");
    let geom = first_geometry(&doc).expect("a shape");
    let crate::drawing::geom::Geometry::Custom(g) = &geom else { panic!("a custom geometry: {geom:?}") };
    use crate::drawing::geom::{Arg, Var};
    assert_eq!(g.gd[0].a, [Arg::Adj(0), Arg::Var(Var::Wd(2)), Arg::Const(5)], "named apart from the adjust values");
    assert_eq!(g.gd[1].a[2], Arg::Const(0), "an argument left out");
    let bytes = crate::docx::write::generate(&doc).expect("generates");
    let back = crate::docx::read(&bytes).expect("reads back");
    assert_eq!(first_geometry(&back), Some(geom));
    let (mut a, mut b) = (Editor::open(&src, fonts()).expect("opens"), Editor::open(&bytes, fonts()).expect("opens"));
    assert_eq!(dump(&mut a), dump(&mut b), "laid out alike");
}

/// The `w:id` of each revision element in `bytes`'s `part`, in document order.
pub(super) fn revision_element_ids(bytes: &[u8], part: &str) -> Vec<String> {
    const REVISIONS: [&str; 16] = [
        "ins",
        "del",
        "moveFrom",
        "moveTo",
        "rPrChange",
        "pPrChange",
        "tblPrChange",
        "trPrChange",
        "tcPrChange",
        "sectPrChange",
        "cellIns",
        "cellDel",
        "cellMerge",
        "numberingChange",
        "tblGridChange",
        "tblPrExChange",
    ];
    let w = crate::docx::xml::W;
    let xml = crate::docx::package::read(bytes, &[], part).expect("reads").expect("the part");
    let dom = roxmltree::Document::parse(&xml).expect("well-formed");
    dom.descendants()
        .filter(|n| n.tag_name().namespace() == Some(w) && REVISIONS.contains(&n.tag_name().name()))
        .map(|n| n.attribute((w, "id")).expect("a revision element's id").to_string())
        .collect()
}

/// The ids `ids` holds more than once.
pub(super) fn repeated(ids: &[String]) -> Vec<&str> {
    let mut seen = std::collections::HashMap::<&str, usize>::new();
    ids.iter().for_each(|id| *seen.entry(id).or_default() += 1);
    let mut out: Vec<&str> = seen.into_iter().filter(|(_, n)| *n > 1).map(|(id, _)| id).collect();
    out.sort_unstable();
    out
}

/// Each revision element saved, or generated with no source, has an id of its own, as the schema requires: tracked
/// edits record one revision over several elements (a table's rows, paragraph marks and runs).
#[test]
fn revision_elements_save_and_generate_with_ids_of_their_own() {
    let e = tracked(fonts());
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let generated = crate::docx::write::generate(e.document()).expect("generates");
    for (bytes, how) in [(&saved, "saved"), (&generated, "generated")] {
        let ids = revision_element_ids(bytes, "word/document.xml");
        assert!(ids.len() > 1, "{how}: revision elements, {ids:?}");
        assert_eq!(repeated(&ids), Vec::<&str>::new(), "{how}");
    }
    let back = Editor::open(&saved, fonts()).expect("reads back");
    assert_eq!(tracked_changes(back.document()).len(), tracked_changes(e.document()).len(), "the same changes");
}
