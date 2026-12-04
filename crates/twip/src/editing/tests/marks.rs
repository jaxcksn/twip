//! Formatting marks and hidden text display

use super::super::Editor;
use super::super::view::{MarkKind, MarkOptions};
use super::{blank_body, fonts, open, para_id};
use crate::layout::Unit;

fn lay(body: &str) -> Editor {
    let mut e = Editor::open(&blank_body(body), fonts()).expect("opens");
    e.complete(fonts());
    e
}

/// The x of each laid-out unit of paragraph `n` on page 0.
fn stops(e: &mut Editor, n: usize) -> Vec<(Unit, f64)> {
    let para = para_id(e, n);
    let g = e.page_geometries().into_iter().next().expect("a page").1;
    g.lines.iter().flat_map(|l| l.stops.iter()).filter(|s| s.para == para).map(|s| (s.unit, s.x)).collect()
}

fn kinds(e: &mut Editor, o: MarkOptions) -> Vec<MarkKind> {
    e.formatting_marks_with(0..1, o).into_iter().map(|m| m.kind).collect()
}

const HIDDEN: &str = r#"<w:p><w:r><w:t xml:space="preserve">Shown </w:t></w:r><w:r><w:rPr><w:vanish/></w:rPr><w:t>secret</w:t></w:r><w:r><w:t xml:space="preserve"> end</w:t></w:r></w:p>"#;

#[test]
fn hidden_text_is_laid_out_and_underlined_while_it_shows() {
    let mut e = lay(HIDDEN);
    let laid = |e: &mut Editor| stops(e, 0).iter().any(|(u, _)| u.0 == 8);
    assert!(!laid(&mut e), "hidden text isn't laid out");
    assert!(!kinds(&mut e, MarkOptions::ALL).contains(&MarkKind::Hidden));
    e.set_mark_options(MarkOptions { hidden: true, ..MarkOptions::default() });
    e.complete(fonts());
    assert!(laid(&mut e), "hidden text shows");
    let marks: Vec<MarkKind> = e.shown_marks(0..1).into_iter().map(|m| m.kind).collect();
    assert!(marks.contains(&MarkKind::Hidden) && !marks.contains(&MarkKind::Space), "{marks:?}");
    // The caret steps through it.
    let p = para_id(&e, 0);
    e.select_range(p, Unit(6), Unit(6), fonts());
    e.execute(
        super::super::commands::Command::MoveSelection(crate::api::command::MoveSelection {
            by: crate::api::command::MoveUnit::Character,
            direction: crate::api::value::Direction::Forward,
            extend: Some(true),
        }),
        fonts(),
    );
    assert_eq!(e.selection.focus().and_then(|f| f.para_offset()).map(|(_, u)| u), Some(Unit(7)), "into the hidden text");
    e.select_range(p, Unit(0), Unit(16), fonts());
    assert_eq!(e.selected_text(), "Shown secret end", "the selection's text has the shown hidden text");
    let copied = e.copy_fragment().expect("a copy").text();
    assert_eq!(copied, "Shown secret end", "and so does its plain text");
    e.set_mark_options(MarkOptions::default());
    e.select_range(p, Unit(0), Unit(16), fonts());
    assert_eq!(e.selected_text(), "Shown  end", "hidden again, it isn't read");
    assert_eq!(e.copy_fragment().expect("a copy").text(), "Shown  end");
    e.complete(fonts());
    assert!(!laid(&mut e), "hidden again");
}

#[test]
fn optional_hyphens_show_as_not_signs_with_their_width() {
    let mut e = lay("<w:p><w:r><w:t>ab</w:t><w:softHyphen/><w:t>cd</w:t></w:r></w:p>");
    let end = |e: &mut Editor| stops(e, 0).iter().find(|(u, _)| u.0 == 5).map(|s| s.1).expect("laid out");
    let was = end(&mut e);
    e.set_mark_options(MarkOptions { optional_hyphens: true, ..MarkOptions::default() });
    e.complete(fonts());
    assert!(end(&mut e) > was + 1.0, "the not sign's width");
    e.set_mark_options(MarkOptions::default());
    e.complete(fonts());
    assert_eq!(end(&mut e), was);
}

#[test]
fn each_mark_kind_shows_on_its_own_and_breaks_cells_and_anchors_have_marks() {
    let mut e =
        lay(r#"<w:p><w:r><w:t xml:space="preserve">a b	c</w:t></w:r><w:r><w:t>&#160;d&#8209;e</w:t></w:r><w:r><w:br w:type="page"/></w:r></w:p>"#);
    let only = |o: MarkOptions, e: &mut Editor| kinds(e, o);
    assert_eq!(only(MarkOptions::default(), &mut e), []);
    assert_eq!(only(MarkOptions { spaces: true, ..MarkOptions::default() }, &mut e), [MarkKind::Space, MarkKind::NonBreakingSpace]);
    assert_eq!(only(MarkOptions { tabs: true, ..MarkOptions::default() }, &mut e), [MarkKind::Tab]);
    let all: Vec<MarkKind> = e.formatting_marks_with(0..2, MarkOptions::ALL).into_iter().map(|m| m.kind).collect();
    for k in [MarkKind::NonBreakingHyphen, MarkKind::PageBreak, MarkKind::Paragraph] {
        assert!(all.contains(&k), "{k:?} {all:?}");
    }
    let mut e = open("FX-TBL-BASIC.docx");
    e.complete(fonts());
    let all = kinds(&mut e, MarkOptions { paragraphs: true, ..MarkOptions::default() });
    assert!(all.contains(&MarkKind::CellEnd) && all.contains(&MarkKind::RowEnd), "{all:?}");
    let mut e = open("FX-SECTIONS.docx");
    e.complete(fonts());
    let all: Vec<MarkKind> =
        (0..e.page_geometries().len()).flat_map(|p| e.formatting_marks_with(p..p + 1, MarkOptions::ALL)).map(|m| m.kind).collect();
    assert!(all.iter().any(|k| matches!(k, MarkKind::SectionBreak(_))), "{all:?}");
}

#[test]
fn only_the_selected_floats_anchor_shows_while_object_anchors_are_on() {
    use super::super::selection::{ObjectRef, Selection};
    let mut e = open("FX-OBJ.docx");
    e.complete(fonts());
    let f = e.page_geometries().iter().flat_map(|(_, g)| g.stories.iter().filter_map(|s| s.float)).next().expect("a float");
    assert!(e.view(0..1).anchor.is_none(), "no anchor without a selected object");
    e.set_selection(Selection::Object(ObjectRef::Floating(f)));
    assert!(e.view(0..1).anchor.is_some(), "the selected float's anchor shows by default");
    e.set_mark_options(MarkOptions { anchors: false, ..MarkOptions::default() });
    assert!(e.view(0..1).anchor.is_none(), "Object anchors off");
    e.set_mark_options(MarkOptions { all: true, anchors: false, ..MarkOptions::default() });
    assert!(e.view(0..1).anchor.is_some(), "Show/Hide shows it");
}

#[test]
fn a_style_separator_shows_its_paragraphs_apart_while_hidden_text_shows() {
    let body = r#"<w:p><w:pPr><w:jc w:val="center"/><w:spacing w:after="480"/><w:rPr><w:vanish/><w:specVanish/></w:rPr></w:pPr><w:r><w:t>Heading</w:t></w:r></w:p><w:p><w:pPr><w:ind w:left="720"/></w:pPr><w:r><w:t>Body text after it.</w:t></w:r></w:p>"#;
    let mut e = lay(body);
    assert_eq!(super::texts(&e).len(), 1, "the reader joins them");
    let lines = |e: &mut Editor| {
        let para = para_id(e, 0);
        let g = e.page_geometries().into_iter().next().expect("a page").1;
        g.lines
            .iter()
            .filter(|l| l.shows(para))
            .map(|l| (l.top, l.bottom, l.stops.first().map_or(0.0, |s| s.x), l.stops.last().map(|s| s.unit)))
            .collect::<Vec<_>>()
    };
    assert_eq!(lines(&mut e).len(), 1, "one line while hidden text doesn't show");
    e.set_mark_options(MarkOptions { hidden: true, paragraphs: true, ..MarkOptions::default() });
    e.complete(fonts());
    let shown = lines(&mut e);
    assert_eq!(shown.len(), 2, "{shown:?}");
    let (first, second) = (shown[0], shown[1]);
    assert_eq!(first.3, Some(Unit(7)), "the first ends at its vanished mark");
    assert!(second.0 - first.1 >= 24.0 - 0.01, "its space after between them: {shown:?}");
    assert!(first.2 > second.2 + 100.0, "centered over the indented second: {shown:?}");
    assert!((second.2 - 72.0 - 36.0).abs() < 0.5, "the second's own indent: {shown:?}");
    let marks = e.shown_marks(0..1);
    let hidden: Vec<_> = marks.iter().filter(|m| m.kind == MarkKind::HiddenParagraph).collect();
    assert_eq!(hidden.len(), 1, "{marks:?}");
    assert!(marks.iter().any(|m| m.kind == MarkKind::Paragraph), "the last mark");
    e.set_mark_options(MarkOptions::default());
    e.complete(fonts());
    assert_eq!(lines(&mut e).len(), 1, "joined again");
}

#[test]
fn a_mark_hidden_by_editing_shows_its_paragraphs_apart_while_hidden_text_shows() {
    use crate::api::command::{Command, MoveSelection, MoveUnit};
    use crate::api::value::Direction;
    use crate::editing::position::{Position, StoryId};
    use crate::editing::selection::{Granularity, Selection};
    let mut e = lay("<w:p><w:r><w:t>First</w:t></w:r></w:p><w:p><w:r><w:t>Second</w:t></w:r></w:p>");
    let (a, b) = (para_id(&e, 0), para_id(&e, 1));
    let at = |p, u| Position::text(StoryId::Body, p, Unit(u));
    e.set_selection(Selection::range(at(a, 5), at(b, 0), Granularity::Char));
    e.execute(Command::SetHidden(true), fonts());
    let Some(crate::docx::Block::Para(p)) = e.document().sections[0].blocks.first() else { panic!("a paragraph") };
    assert!(p.mark.hidden, "the mark is hidden");
    e.complete(fonts());
    let lines = |e: &mut Editor| {
        let g = e.page_geometries().into_iter().next().expect("a page").1;
        let both = g.lines.iter().any(|l| l.shows(a) && l.shows(b));
        let apart = g.lines.iter().any(|l| l.shows(a) && !l.shows(b)) && g.lines.iter().any(|l| l.shows(b) && !l.shows(a));
        (both, apart)
    };
    assert_eq!(lines(&mut e), (true, false), "joined while hidden text doesn't show");
    e.set_mark_options(MarkOptions { hidden: true, paragraphs: true, ..MarkOptions::default() });
    e.complete(fonts());
    assert_eq!(lines(&mut e), (false, true), "shown apart");
    let marks = e.shown_marks(0..1);
    assert_eq!(marks.iter().filter(|m| m.kind == MarkKind::HiddenParagraph).count(), 1, "{marks:?}");
    assert_eq!(marks.iter().filter(|m| m.kind == MarkKind::Paragraph).count(), 1, "the last mark: {marks:?}");
    e.set_selection(Selection::Caret(at(a, 5)));
    e.execute(Command::MoveSelection(MoveSelection { by: MoveUnit::Character, direction: Direction::Forward, extend: None }), fonts());
    assert_eq!(e.selection(), Selection::Caret(at(b, 0)), "the caret moves past the hidden mark");
    e.set_mark_options(MarkOptions::default());
    e.complete(fonts());
    assert_eq!(lines(&mut e), (true, false), "joined again");
}

#[test]
fn a_chain_of_joins_longer_than_the_parts_bound_stops_adding_parts_and_shows_joined() {
    let n = crate::format::resolve::MAX_PARTS + 40;
    let joined = r#"<w:p><w:pPr><w:rPr><w:vanish/></w:rPr></w:pPr><w:r><w:t>a</w:t></w:r></w:p>"#.repeat(n);
    let mut e = lay(&format!("{joined}<w:p><w:r><w:t>end</w:t></w:r></w:p>"));
    let Some(crate::docx::Block::Para(p)) = e.document().sections[0].blocks.first() else { panic!("a paragraph") };
    assert_eq!(p.joined.len(), n, "one paragraph");
    assert_eq!(p.style.parts.len(), crate::format::resolve::MAX_PARTS, "the parts stop growing");
    e.set_mark_options(MarkOptions { hidden: true, ..MarkOptions::default() });
    e.complete(fonts());
    let lines = e.page_geometries().into_iter().map(|(_, g)| g.lines.len()).sum::<usize>();
    assert!(lines < 10, "shown joined: {lines} lines");
}

#[test]
fn a_deletions_stand_in_is_no_space() {
    use crate::docx::review::TextMark;
    let del = r#"w:id="1" w:author="A" w:date="2026-01-01T00:00:00Z""#;
    let mut e =
        lay(&format!(r#"<w:p><w:r><w:t>ab</w:t></w:r><w:del {del}><w:r><w:delText>g</w:delText></w:r></w:del><w:r><w:t>cd</w:t></w:r></w:p>"#));
    let mut style = e.review().markup.style.clone();
    style.deletions.mark = TextMark::Caret;
    e.set_markup_style(style);
    e.complete(fonts());
    assert!(stops(&mut e, 0).iter().any(|(u, _)| u.0 == 2), "the caret stands in for the deletion");
    assert!(!kinds(&mut e, MarkOptions::ALL).contains(&MarkKind::Space));
}

/// Two paragraphs read as one before a table, both marks vanished, the last with nothing after it to join: its hidden
/// marks are both, and a paragraph formatting edit keeps the first one's indent, as reading the saved document does.
#[test]
fn a_paragraph_whose_own_mark_is_vanished_keeps_the_paragraphs_joined_onto_it_through_an_edit() {
    let head = r#"<w:p><w:pPr><w:ind w:left="1440"/><w:rPr><w:vanish/></w:rPr></w:pPr><w:r><w:t>Head</w:t></w:r></w:p>"#;
    let tail = r#"<w:p><w:pPr><w:rPr><w:vanish/></w:rPr></w:pPr><w:r><w:t>Tail</w:t></w:r></w:p>"#;
    let table = r#"<w:tbl><w:tblGrid><w:gridCol w:w="4000"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    let mut e = lay(&format!("{head}{tail}{table}"));
    let p = para_id(&e, 0);
    assert_eq!(e.hidden_marks(p), [(Unit(4), false), (Unit(8), false)], "both marks");
    e.select_range(p, Unit(6), Unit(6), fonts());
    e.execute(super::super::commands::Command::SetAlignment(crate::api::value::Alignment::Center), fonts());
    let indent = |e: &Editor| e.index.para(&e.doc, para_id(e, 0)).map(|p| p.style.ind_left);
    assert_eq!(indent(&e), Some(72.0), "the first one's indent");
    let mut again = Editor::open(&crate::docx::write::save(e.document(), e.docx()).expect("saves"), fonts()).expect("opens");
    again.complete(fonts());
    assert_eq!(indent(&again), indent(&e), "as reading it again gives");
}

// Paragraphs vanished marks joined, split and joined again

/// A paragraph of authored properties `ppr`, its mark's `mark` (none when empty) and text `text`.
fn para_xml(ppr: &str, mark: &str, text: &str) -> String {
    let rpr = if mark.is_empty() { String::new() } else { format!("<w:rPr>{mark}</w:rPr>") };
    let run = if text.is_empty() { String::new() } else { format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#) };
    format!("<w:p><w:pPr>{ppr}{rpr}</w:pPr>{run}</w:p>")
}

const FIRST: &str = r#"<w:spacing w:after="240"/><w:ind w:left="1440"/><w:jc w:val="center"/>"#;
const SECOND: &str = r#"<w:ind w:left="720"/>"#;
const LAST: &str = r#"<w:ind w:firstLine="360"/>"#;
const VANISH: &str = "<w:vanish/>";
const SEPARATOR: &str = "<w:vanish/><w:specVanish/>";

/// The blank package with `body` for its body, in compatibility mode 15 when `c15`, else 14.
fn in_compat(body: &str, c15: bool) -> Vec<u8> {
    use std::io::Read;
    const REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
    let src = blank_body(body);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(&src[..])).expect("a package");
    let mut part = |name: &str| {
        let mut s = String::new();
        z.by_name(name).expect("a part").read_to_string(&mut s).expect("text");
        s
    };
    let types = part("[Content_Types].xml").replace(
        "</Types>",
        r#"<Override PartName="/word/settings.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.settings+xml"/></Types>"#,
    );
    let rels = part("word/_rels/document.xml.rels")
        .replace("</Relationships>", &format!(r#"<Relationship Id="rId9" Type="{REL}/settings" Target="settings.xml"/></Relationships>"#));
    let mode = if c15 { 15 } else { 14 };
    let settings = format!(
        r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:compat><w:compatSetting w:name="compatibilityMode" w:uri="http://schemas.microsoft.com/office/word" w:val="{mode}"/></w:compat></w:settings>"#
    );
    let parts = [
        ("[Content_Types].xml".to_string(), types.into_bytes()),
        ("word/_rels/document.xml.rels".to_string(), rels.into_bytes()),
        ("word/settings.xml".to_string(), settings.into_bytes()),
    ];
    crate::docx::write::repackage(&src, &parts, zip::CompressionMethod::Deflated).expect("repackages")
}

/// The document dump, the pages laid out with hidden text not shown and shown, and each paragraph's joins (where each
/// part ends, whether its mark is a style separator, whether it is the paragraph's own, its authored properties).
fn as_laid_out(e: &mut Editor) -> String {
    let dump = crate::editing::inspect::inspect(e, "dump", true);
    let doc = e.document();
    let pages = |show_hidden| {
        let view = crate::docx::review::ReviewView { show_hidden, ..crate::layout::tests::view(doc) };
        crate::layout::dump::page_text(&crate::layout::layout(doc, &view, fonts()), doc)
    };
    let joins: Vec<Vec<_>> = doc.sections[0]
        .blocks
        .iter()
        .filter_map(|b| if let crate::docx::Block::Para(p) = b { Some(p) } else { None })
        .map(|p| p.joined.iter().map(|j| (j.end, j.spec_vanish, j.own, (**j.ppr.get()).clone())).collect())
        .collect();
    let dump = serde_json::to_string_pretty(&dump["dump"]).expect("a dump");
    format!("{dump}\n{}\n{}\n{joins:#?}", pages(false), pages(true))
}

fn read_in(body: &str, c15: bool) -> String {
    as_laid_out(&mut lay_package(&in_compat(body, c15)))
}

fn lay_package(bytes: &[u8]) -> Editor {
    let mut e = Editor::open(bytes, fonts()).expect("opens");
    e.complete(fonts());
    e
}

/// Enter in a paragraph three read as one, two vanished marks joining them (the second a style separator): in the
/// middle of the first part, at the first part's end and in the last, in compat 14 and 15. Each split lays out as the
/// paragraphs Word writes for it read again, hidden text shown and not: the new mark at the caret, the vanished ones
/// where they were, the parts before the caret in the first paragraph and the rest in the second. Undone and redone,
/// Backspace joining them again, and generated and read back, each is what was there.
#[test]
fn enter_in_a_paragraph_vanished_marks_joined_splits_its_parts_at_the_caret() {
    use super::super::commands::Command;
    use crate::api::command::DeleteOptions;
    use crate::api::value::Direction;
    let read = [para_xml(FIRST, VANISH, "Alpha beta"), para_xml(SECOND, SEPARATOR, "gamma delta"), para_xml(LAST, "", "epsilon zeta eta")].concat();
    let split = [
        (
            4,
            [
                para_xml(FIRST, "", "Alph"),
                para_xml(FIRST, VANISH, "a beta"),
                para_xml(SECOND, SEPARATOR, "gamma delta"),
                para_xml(LAST, "", "epsilon zeta eta"),
            ],
        ),
        (
            10,
            [
                para_xml(FIRST, VANISH, "Alpha beta"),
                para_xml(SECOND, "", ""),
                para_xml(SECOND, SEPARATOR, "gamma delta"),
                para_xml(LAST, "", "epsilon zeta eta"),
            ],
        ),
        (
            30,
            [
                para_xml(FIRST, VANISH, "Alpha beta"),
                para_xml(SECOND, SEPARATOR, "gamma delta"),
                para_xml(LAST, "", "epsilon z"),
                para_xml(LAST, "", "eta eta"),
            ],
        ),
    ];
    for c15 in [false, true] {
        let was = read_in(&read, c15);
        for (at, written) in &split {
            let want = read_in(&written.concat(), c15);
            let case = format!("Enter at {at}, compat {}", if c15 { 15 } else { 14 });
            let mut e = lay_package(&in_compat(&read, c15));
            let p = para_id(&e, 0);
            e.select_range(p, Unit(*at), Unit(*at), fonts());
            e.execute(Command::InsertParagraph, fonts());
            assert_eq!(as_laid_out(&mut e), want, "{case}");
            e.execute(Command::Undo(Default::default()), fonts());
            assert_eq!(as_laid_out(&mut e), was, "{case}, undone");
            e.execute(Command::Redo(Default::default()), fonts());
            assert_eq!(as_laid_out(&mut e), want, "{case}, redone");
            // Backspace joins rather than takes an indent back
            e.indent_keys = false;
            e.execute(Command::Delete(DeleteOptions { direction: Direction::Backward, unit: None }), fonts());
            assert_eq!(as_laid_out(&mut e), was, "{case}, Backspace");
            e.execute(Command::Undo(Default::default()), fonts());
            assert_eq!(as_laid_out(&mut e), want, "{case}, Backspace undone");
            let bytes = crate::docx::write::generate(e.document()).expect("generates");
            assert_eq!(as_laid_out(&mut lay_package(&bytes)), want, "{case}, generated and read back");
        }
    }
}

/// The style separator fixtures, compat 12 and 15: Enter in each paragraph vanished marks joined, in its first part
/// and in its last, generates as paragraphs that read back as they were split; undone, each is as it was read.
#[test]
fn enter_in_a_read_paragraph_vanished_marks_joined_generates_and_undoes() {
    use super::super::commands::Command;
    for name in ["layout/spec-vanish-c12.docx", "layout/spec-vanish-c15.docx"] {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(name);
        let mut e = lay_package(&std::fs::read(path).expect("the fixture"));
        let was = as_laid_out(&mut e);
        let joined: Vec<(crate::layout::ParaId, u32, u32)> = e.document().sections[0]
            .blocks
            .iter()
            .filter_map(|b| if let crate::docx::Block::Para(p) = b { Some(p) } else { None })
            .filter(|p| p.joined.iter().any(|j| j.end > 0))
            .map(|p| (crate::layout::ParaId(p.id), p.joined.iter().find(|j| j.end > 0).map_or(0, |j| j.end), super::super::step::para_len(p).0))
            .collect();
        assert!(!joined.is_empty(), "{name}: joined paragraphs");
        for (para, first_end, len) in joined {
            for at in [first_end / 2, (first_end + len).div_ceil(2)] {
                e.select_range(para, Unit(at), Unit(at), fonts());
                e.execute(Command::InsertParagraph, fonts());
                let split = as_laid_out(&mut e);
                let bytes = crate::docx::write::generate(e.document()).expect("generates");
                assert_eq!(as_laid_out(&mut lay_package(&bytes)), split, "{name}: Enter at {at}, generated and read back");
                e.execute(Command::Undo(Default::default()), fonts());
                assert_eq!(as_laid_out(&mut e), was, "{name}: Enter at {at}, undone");
            }
        }
    }
}

/// The ends of the parts joined onto the first paragraph of `blocks` (`None` when it is a table).
fn part_ends(blocks: &[crate::docx::Block]) -> Option<Vec<u32>> {
    let Some(crate::docx::Block::Para(p)) = blocks.first() else { return None };
    Some(p.joined.iter().map(|j| j.end).collect())
}

/// A copy of part of a paragraph vanished marks joined holds the parts ending in it, where they end in its text.
#[test]
fn a_copy_of_a_joined_paragraph_holds_its_parts_where_they_end_in_it() {
    let read = [para_xml(FIRST, VANISH, "Alpha beta"), para_xml(SECOND, SEPARATOR, "gamma delta"), para_xml(LAST, "", "epsilon zeta eta")].concat();
    let mut e = lay_package(&in_compat(&read, true));
    let p = para_id(&e, 0);
    for (a, b, ends) in [(4, 30, vec![6, 17]), (12, 30, vec![9]), (0, 37, vec![10, 21]), (2, 8, vec![])] {
        e.select_range(p, Unit(a), Unit(b), fonts());
        let copied = e.copy_fragment().expect("a copy");
        assert_eq!(part_ends(&copied.blocks), Some(ends), "{a}..{b}");
    }
}

/// A tracked deletion of a paragraph vanished marks joined takes out the insertions its author made in it, and its
/// parts end where they did before them.
#[test]
fn a_tracked_deletion_of_a_joined_paragraph_keeps_its_parts_where_its_text_ends_them() {
    use super::super::commands::Command;
    use crate::editing::position::{Position, StoryId};
    use crate::editing::selection::{Granularity, Selection};
    let joined = [para_xml(FIRST, VANISH, "Alpha beta"), para_xml(SECOND, SEPARATOR, "gamma delta"), para_xml(LAST, "", "epsilon zeta eta")].concat();
    let body = format!("{}{joined}{}", para_xml("", "", "Before"), para_xml("", "", "After"));
    let mut e = lay_package(&in_compat(&body, true));
    let ends = |e: &Editor| part_ends(&e.document().sections[0].blocks[1..]);
    e.execute(Command::SetTrackChanges(true), fonts());
    e.select_range(para_id(&e, 1), Unit(2), Unit(2), fonts());
    e.execute(Command::InsertText("xyz".into()), fonts());
    assert_eq!(ends(&e), Some(vec![13, 24]), "past the insertion");
    let at = |e: &Editor, n, u| Position::text(StoryId::Body, para_id(e, n), Unit(u));
    e.set_selection(Selection::range(at(&e, 0, 3), at(&e, 2, 2), Granularity::Char));
    e.execute(Command::Delete(crate::api::command::DeleteOptions { direction: crate::api::value::Direction::Forward, unit: None }), fonts());
    assert_eq!(ends(&e), Some(vec![10, 21]), "the insertion taken out");
}

/// Typing over a selection from a paragraph vanished marks joined to another one takes the second one's vanished marks
/// inside it, as it takes the paragraph marks: the paragraph left has the first one's own properties.
#[test]
fn typing_over_joined_paragraphs_takes_the_vanished_marks_it_covers() {
    use super::super::commands::Command;
    let right = r#"<w:jc w:val="right"/>"#;
    let body =
        [para_xml(FIRST, SEPARATOR, ""), para_xml(SECOND, "", "Head body"), para_xml(LAST, SEPARATOR, ""), para_xml(right, "", "Tail")].concat();
    for c15 in [false, true] {
        let mut e = lay_package(&in_compat(&body, c15));
        let own = |e: &Editor| e.index.para(&e.doc, para_id(e, 0)).map(|p| (**p.style.direct.get()).clone());
        let first = own(&e);
        e.execute(Command::SelectAll, fonts());
        e.execute(Command::InsertText("Replaced".into()), fonts());
        assert_eq!(super::texts(&e), ["Replaced"], "compat 15: {c15}");
        assert_eq!(own(&e), first, "the first one's own properties, compat 15: {c15}");
    }
}

/// Removing a table of contents a vanished mark is in keeps the paragraph's parts where its text ends them, and
/// undoes to what was there.
#[test]
fn removing_a_table_of_contents_across_a_vanished_mark_keeps_its_parts_in_its_text() {
    use super::super::commands::{Command, Outcome};
    let field = concat!(
        r#"<w:r><w:t xml:space="preserve">Alpha </w:t></w:r><w:r><w:fldChar w:fldCharType="begin"/></w:r>"#,
        r#"<w:r><w:instrText xml:space="preserve"> TOC \o "1-3" </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r>"#,
        r#"<w:r><w:t>Entry one</w:t></w:r>"#
    );
    let body = format!(
        r#"<w:p><w:pPr>{FIRST}<w:rPr>{VANISH}</w:rPr></w:pPr>{field}</w:p><w:p><w:pPr>{SECOND}</w:pPr><w:r><w:t>Entry two</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
    );
    for c15 in [false, true] {
        let mut e = lay_package(&in_compat(&body, c15));
        let before = as_laid_out(&mut e);
        let t = e.tables_of_contents().remove(0);
        assert!(matches!(e.remove_table_of_contents(&t, fonts()), Outcome::Changed(_)), "removed");
        for b in &e.document().sections[0].blocks {
            let crate::docx::Block::Para(p) = b else { continue };
            let len = p.inlines.iter().map(crate::docx::Inline::units).sum::<usize>() as u32;
            assert!(p.joined.iter().all(|j| j.end <= len), "parts in its text: {:?} of {len}", p.joined);
        }
        crate::docx::write::generate(e.document()).expect("generates");
        e.execute(Command::Undo(Default::default()), fonts());
        assert_eq!(as_laid_out(&mut e), before, "undone");
    }
}

/// A note separator of text made after a separator paragraph vanished marks joined is a paragraph of its own, in the
/// own style of that paragraph's last part, and the document generates.
#[test]
fn a_separator_made_after_a_joined_paragraph_is_a_paragraph_of_its_own() {
    use crate::docx::{Block, NoteKind, NoteSeparator};
    let read = [para_xml(FIRST, VANISH, "Alpha beta"), para_xml(SECOND, SEPARATOR, "gamma delta"), para_xml(LAST, "", "epsilon zeta eta")].concat();
    let mut e = lay_package(&in_compat(&read, true));
    let Some(Block::Para(joined)) = e.document().sections[0].blocks.first().cloned() else { panic!("a paragraph") };
    assert_eq!(joined.joined.len(), 2, "joined as read");
    e.doc.separators.insert(NoteSeparator::Separator.key(NoteKind::Foot), vec![Block::Para(joined.clone())]);
    assert!(matches!(e.set_note_separator(NoteKind::Foot, NoteSeparator::Notice, Some("Continued"), fonts()), crate::editing::Outcome::Changed(_)));
    let made = &e.document().separators[&NoteSeparator::Notice.key(NoteKind::Foot)];
    let Some(Block::Para(p)) = made.first() else { panic!("a paragraph") };
    assert!(p.joined.is_empty(), "no parts");
    let own = joined.style.parts.last().expect("its parts");
    assert!(p.style.layout_eq(own) && p.style.authored_eq(own), "the last part's own style");
    crate::docx::write::generate(e.document()).expect("generates");
}

/// A paragraph vanished marks joined, pasted whole as a new paragraph, saves and generates as the paragraphs it was
/// read as: the copy's parts read back where they end in it.
#[test]
fn a_pasted_copy_of_a_joined_paragraph_saves_and_generates_its_parts() {
    use super::super::index::Container;
    let joined = [para_xml(FIRST, VANISH, "Alpha beta"), para_xml(SECOND, SEPARATOR, "gamma delta"), para_xml(LAST, "", "epsilon zeta eta")].concat();
    let body = format!("{joined}{}", para_xml("", "", "After"));
    let mut e = lay_package(&in_compat(&body, true));
    e.select_range(para_id(&e, 0), Unit(0), Unit(37), fonts());
    let copied = e.copy_fragment().expect("a copy");
    assert!(e.paste_blocks(&copied, Container::Section(0), 2, &[], fonts()).is_some(), "pastes");
    let ends = |e: &Editor| e.document().sections[0].blocks.iter().map(|b| part_ends(std::slice::from_ref(b))).collect::<Vec<_>>();
    let want = ends(&e);
    assert_eq!(want.get(2), Some(&Some(vec![10, 21])), "the copy's parts");
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    assert_eq!(ends(&lay_package(&saved)), want, "saved and read back");
    let generated = crate::docx::write::generate(e.document()).expect("generates");
    assert_eq!(ends(&lay_package(&generated)), want, "generated and read back");
}

/// A header a section shows as its footer too, its paragraph one vanished marks joined, generates as a header and a
/// footer whose paragraphs read back joined as it is.
#[test]
fn a_shared_story_of_a_joined_paragraph_generates_its_parts_in_both() {
    use crate::docx::{Block, HeaderFooterId};
    let read = [para_xml(FIRST, VANISH, "Alpha beta"), para_xml(SECOND, SEPARATOR, "gamma delta"), para_xml(LAST, "", "epsilon zeta eta")].concat();
    let e = lay_package(&in_compat(&read, true));
    let mut doc = e.document().clone();
    let id = HeaderFooterId::next();
    doc.stories.insert(id, doc.sections[0].blocks.iter().map(Block::fresh_identity).collect());
    doc.sections[0].headers[0] = Some(id);
    doc.sections[0].footers[0] = Some(id);
    let back = lay_package(&crate::docx::write::generate(&doc).expect("generates"));
    let d = back.document();
    let (h, f) = (d.sections[0].headers[0].expect("a header"), d.sections[0].footers[0].expect("a footer"));
    assert_ne!(h, f, "a footer of its own");
    for (what, story) in [("header", h), ("footer", f)] {
        assert_eq!(part_ends(&d.stories[&story]), Some(vec![10, 21]), "the {what}'s parts");
    }
}

/// A deletion across several vanished marks moves their parts' ends, and where each part's own style starts, to one
/// unit; undone, each style start is where it was (compat 14), not the first of the parts' ends.
#[test]
fn undoing_a_deletion_across_vanished_marks_puts_each_style_start_back() {
    use super::super::commands::Command;
    use crate::api::command::DeleteOptions;
    use crate::api::value::Direction;
    let read =
        [para_xml(FIRST, VANISH, "aaaa"), para_xml(SECOND, VANISH, "bbbb"), para_xml(LAST, VANISH, "cccc"), para_xml(FIRST, "", "dddd")].concat();
    let mut e = lay_package(&in_compat(&read, false));
    let starts = |e: &Editor| match e.document().sections[0].blocks.first() {
        Some(crate::docx::Block::Para(p)) => {
            (p.joined.iter().map(|j| j.end).collect::<Vec<_>>(), p.style.joined.iter().map(|(at, _)| *at).collect::<Vec<_>>())
        }
        _ => panic!("a paragraph"),
    };
    let was = starts(&e);
    assert_eq!(was, (vec![4, 8, 12], vec![4, 8, 12]), "as read");
    let laid = as_laid_out(&mut e);
    e.select_range(para_id(&e, 0), Unit(4), Unit(12), fonts());
    e.execute(Command::Delete(DeleteOptions { direction: Direction::Forward, unit: None }), fonts());
    assert_eq!(starts(&e), (vec![4, 4, 4], vec![4, 4, 4]), "deleted");
    e.execute(Command::Undo(Default::default()), fonts());
    assert_eq!(starts(&e), was, "undone");
    assert_eq!(as_laid_out(&mut e), laid, "laid out as read");
}
