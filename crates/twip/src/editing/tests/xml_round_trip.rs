//! Property and definition XML through the typed parse and serializer: every element of its kind in every fixture
//! round trips, and each representative edit's authored result is what a hand-written patch of the property XML as
//! read gives, its undo and redo restoring the XML

use std::rc::Rc;

use super::super::Editor;
use super::super::commands::{Command, Outcome};
use super::{fonts, texts_ids};
use crate::api::command::{Command as C, DeleteOptions, FontChoice, Indents, MoveSelection, MoveUnit, PasteOptions, VerticalDirection};
use crate::api::drawing::{ColourTransform, ColourValue, ThemeColour, TransformKind};
use crate::api::styles::{StyleChange, StyleModification};
use crate::api::value::{Alignment, AutoOr, Direction, HighlightColor, Points, StyleId, UnderlineStyle};
use crate::docx::char_props::RunXml;
use crate::docx::definitions::{ListHolders, StyleHolders, TypedDefsXml};
use crate::docx::list_xml::{Element, ListXml, NumberingXml};
use crate::docx::page_borders::PageBordersXml;
use crate::docx::para_props::ParaXml;
use crate::docx::props::{ParaProps, RunProps, ThemeColours};
use crate::docx::style_xml::{StyleXml, StylesPart};
use crate::docx::table_props::TableXml;
use crate::docx::write::props::{Cx, Props};
use crate::docx::xml::{attr, children, is_w};
use crate::docx::{Block, Document, Inline, Paragraph, RunStyle, Session};
use crate::docx::{char_props, page_borders, para_props, style_xml_tests};
use crate::format::Color;
use crate::layout::{ParaId, Unit};

fn model(name: &str) -> Vec<u8> {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/model").join(name);
    std::fs::read(&path).unwrap_or_else(|e| panic!("fixture {}: {e}", path.display()))
}

fn cx(dx: &Session) -> Cx {
    Cx::of_xml(&dx.source.as_ref().expect("read for editing").xml)
}

// Re-resolution from the property XML each node holds

/// `d`'s theme colours.
fn colours(d: &Document) -> ThemeColours {
    d.definitions.as_ref().map(|r| r.colours()).unwrap_or_default()
}

/// The styles part's namespaces, and every style (the glossary's too) and the document defaults as `d`'s definitions
/// write them.
fn style_elements(d: &Document) -> (Cx, Vec<String>) {
    let t = d.definitions.as_ref().expect("definitions").typed();
    let mut out: Vec<String> = t.cascade.styles.styles.keys().filter_map(|id| t.style_xml(id).map(|x| x.into_owned())).collect();
    out.extend(t.styles.defaults.as_ref().map(|x| x.xml(&t.cascade.colours, &t.styles.cx()).into_owned()));
    (t.styles.cx(), out)
}

/// A run's `w:rPr` as the document writes it: as read while its authored properties are those, else written from
/// them (a typed command's result, whose properties the edit's own check holds against the hand-written patch).
fn written(colours: &ThemeColours, cx: &Cx, r: &RunStyle) -> Option<String> {
    r.direct.xml(colours, cx).map(std::borrow::Cow::into_owned)
}

/// Each body paragraph's authored XML: its own, its mark's and its text runs', in order.
type Authored = Vec<(u64, Option<Rc<str>>, Option<Rc<str>>, Vec<Option<Rc<str>>>)>;

fn authored(d: &Document, dx: &Session) -> Authored {
    fn walk(colours: &ThemeColours, cx: &Cx, blocks: &[Block], out: &mut Authored) {
        let rpr = |r: &RunStyle| written(colours, cx, r).map(|x| Rc::from(x.as_str()));
        for b in blocks {
            match b {
                Block::Para(p) => out.push((
                    p.id,
                    p.style.direct.xml(colours, cx).map(|x| Rc::from(&*x)),
                    rpr(&p.mark),
                    p.inlines.iter().filter_map(|i| if let Inline::Text(_, r) = i { Some(rpr(r)) } else { None }).collect(),
                )),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(colours, cx, &c.blocks, out)),
            }
        }
    }
    let (colours, cx) = (colours(d), cx(dx));
    let mut out = Vec::new();
    d.sections.iter().for_each(|s| walk(&colours, &cx, &s.blocks, &mut out));
    out
}

// The representative edits

/// Where an edit applies: the paragraph whose text starts with the label.
#[derive(Clone, Copy)]
enum At {
    /// Its text.
    Text(&'static str),
    /// Its text and its mark.
    Whole(&'static str),
    /// A caret at its start.
    Start(&'static str),
    /// A caret after this many units.
    Inside(&'static str, u32),
}

/// What an edit should do to the property XML as read, of each selected run or of the paragraph.
type Patch = fn(&mut Props, &Cx);

struct Edit {
    name: &'static str,
    fixture: &'static str,
    at: At,
    commands: Vec<Command>,
    runs: Option<Patch>,
    para: Option<Patch>,
    /// Paragraphs other than the target keep their authored XML.
    local: bool,
}

fn edit(name: &'static str, fixture: &'static str, at: At, commands: Vec<Command>) -> Edit {
    Edit { name, fixture, at, commands, runs: None, para: None, local: true }
}

impl Edit {
    fn runs(self, p: Patch) -> Edit {
        Edit { runs: Some(p), ..self }
    }
    fn para(self, p: Patch) -> Edit {
        Edit { para: Some(p), ..self }
    }
    fn reaching(self) -> Edit {
        Edit { local: false, ..self }
    }
}

fn el(cx: &Cx, local: &str, attrs: &[(&str, &str)]) -> String {
    let a: String = attrs.iter().map(|(k, v)| format!(" {}{k}=\"{v}\"", cx.w)).collect();
    format!("<{}{local}{a}/>", cx.w)
}

fn on(p: &mut Props, cx: &Cx, local: &str) {
    p.set(local, el(cx, local, &[]));
}

fn off(p: &mut Props, cx: &Cx, local: &str) {
    p.set(local, el(cx, local, &[("val", "0")]));
}

fn style(id: &str, formatting: Command) -> Command {
    C::ModifyStyle(StyleModification { id: StyleId(id.into()), change: StyleChange { formatting: vec![formatting], ..Default::default() } })
}

fn theme(slot: ThemeColour, transforms: Vec<ColourTransform>) -> ColourValue {
    ColourValue { theme: Some(slot), transforms, ..Default::default() }
}

fn rgb(r: u8, g: u8, b: u8) -> ColourValue {
    ColourValue { rgb: Some(crate::api::value::Color(u32::from_be_bytes([0, r, g, b]))), ..Default::default() }
}

const OFF: &str = "explicit-off.docx";
const TOGGLES: &str = "style-toggles.docx";
const THEME: &str = "theme-references.docx";
const UNKNOWN: &str = "unknown-attributes.docx";

fn edits() -> Vec<Edit> {
    vec![
        // Toggles
        edit("bold on", OFF, At::Text("Underlined character style"), vec![C::SetBold(true)]).runs(|p, cx| {
            on(p, cx, "b");
            on(p, cx, "bCs");
        }),
        edit("bold off over a bold style", OFF, At::Text("Bold paragraph style, nothing"), vec![C::SetBold(false)]).runs(|p, cx| {
            off(p, cx, "b");
            off(p, cx, "bCs");
        }),
        edit("italic in a bold character style", TOGGLES, At::Text("Chain level one"), vec![C::SetItalic(true)]).runs(|p, cx| {
            on(p, cx, "i");
            on(p, cx, "iCs");
        }),
        edit("clear direct formatting", TOGGLES, At::Text("Direct bold over a bold paragraph"), vec![C::ClearFormatting]).runs(|p, _| p.kids.clear()),
        // Values
        edit("size", OFF, At::Text("Coloured character style"), vec![C::SetFontSize(Points(18.0))]).runs(|p, cx| {
            p.set("sz", el(cx, "sz", &[("val", "36")]));
            p.set("szCs", el(cx, "szCs", &[("val", "36")]));
        }),
        edit("character spacing", OFF, At::Text("Coloured character style"), vec![C::SetCharacterSpacing(Points(1.5))])
            .runs(|p, cx| p.set("spacing", el(cx, "spacing", &[("val", "30")]))),
        edit(
            "underline style and colour",
            OFF,
            At::Text("Coloured character style"),
            vec![C::SetUnderline(UnderlineStyle::Double), C::SetUnderlineColor(AutoOr::Value(rgb(0xC0, 0, 0)))],
        )
        .runs(|p, cx| p.set("u", el(cx, "u", &[("val", "double"), ("color", "C00000")]))),
        edit("highlight", OFF, At::Text("Highlight unset"), vec![C::SetHighlight(Some(HighlightColor::Yellow))])
            .runs(|p, cx| p.set("highlight", el(cx, "highlight", &[("val", "yellow")]))),
        edit("colour to automatic", OFF, At::Text("Coloured character style, nothing"), vec![C::SetFontColor(AutoOr::Auto)])
            .runs(|p, cx| p.set("color", el(cx, "color", &[("val", "auto")]))),
        // Fonts
        edit("a named family", OFF, At::Text("Coloured character style"), vec![C::SetFont(FontChoice::Name("Cambria".into()))]).runs(|p, cx| {
            p.set("rFonts", el(cx, "rFonts", &[("ascii", "Cambria"), ("hAnsi", "Cambria"), ("eastAsia", "Cambria"), ("cs", "Cambria")]))
        }),
        edit(
            "a theme family replaced by a named one",
            THEME,
            At::Text("Direct minor fonts"),
            vec![C::SetFont(FontChoice::Name("Times New Roman".into()))],
        )
        .runs(|p, cx| {
            let f = "Times New Roman";
            p.set("rFonts", el(cx, "rFonts", &[("ascii", f), ("hAnsi", f), ("eastAsia", f), ("cs", f)]));
        }),
        edit(
            "a named family over an empty East Asian theme slot",
            THEME,
            At::Text("Empty major East Asian slot over a named family"),
            vec![C::SetFont(FontChoice::Name("MS Mincho".into()))],
        )
        .runs(|p, cx| {
            let f = "MS Mincho";
            p.set("rFonts", el(cx, "rFonts", &[("ascii", f), ("hAnsi", f), ("eastAsia", f), ("cs", f)]));
        }),
        // Theme references
        edit(
            "a theme colour replaced by RGB",
            THEME,
            At::Text("Text in accent 1 darker"),
            vec![C::SetFontColor(AutoOr::Value(rgb(0x2F, 0x54, 0x96)))],
        )
        .runs(|p, cx| p.set("color", el(cx, "color", &[("val", "2F5496")]))),
        edit(
            "RGB replaced by a theme colour with a tint",
            OFF,
            At::Text("Coloured character style, nothing"),
            vec![C::SetFontColor(AutoOr::Value(theme(ThemeColour::Accent2, vec![ColourTransform { kind: TransformKind::Tint, value: 0.4 }])))],
        ),
        // Styles
        edit("apply a character style", OFF, At::Text("Underlined character style"), vec![C::ApplyCharacterStyle(Some(StyleId("BoldChar".into())))]),
        edit("remove a character style", OFF, At::Text("Bold character style, nothing"), vec![C::ApplyCharacterStyle(None)]),
        edit("apply a paragraph style", OFF, At::Whole("Underlined character style"), vec![C::SetParagraphStyle(StyleId("BoldPara".into()))])
            .para(|p, cx| p.set("pStyle", el(cx, "pStyle", &[("val", "BoldPara")]))),
        edit("a base style's bold", TOGGLES, At::Start("Bold paragraph style alone"), vec![style("BoldPara", C::SetBold(false))]),
        // Paragraphs and lists
        edit("alignment", OFF, At::Whole("Coloured character style"), vec![C::SetAlignment(Alignment::Center)])
            .para(|p, cx| p.set("jc", el(cx, "jc", &[("val", "center")]))),
        edit(
            "indent zero over a style",
            OFF,
            At::Whole("Indented paragraph style, nothing"),
            vec![C::SetIndents(Indents { left: Some(Points(0.0)), first_line: Some(Points(0.0)), ..Default::default() })],
        )
        .para(|p, cx| p.set("ind", el(cx, "ind", &[("left", "0"), ("firstLine", "0")]))),
        edit("remove a list inherited from a style", OFF, At::Whole("List paragraph style, nothing"), vec![C::SetList(None)]).reaching(),
        edit("clear a tab stop", OFF, At::Whole("Style tab, nothing"), vec![C::DeleteTabStop(Points(252.0))]),
        // Tables
        edit("cell shading", THEME, At::Start("Unbanded row"), vec![C::SetCellShading(Some(rgb(0xFF, 0xF2, 0xCC)))]),
        edit("a row moved between bands", THEME, At::Start("Band in accent 1"), vec![C::MoveRows(VerticalDirection::Down)]).reaching(),
        edit("table style", THEME, At::Start("Cell borders in accent 2"), vec![C::SetTableStyle(StyleId("ThemeGrid".into()))]).reaching(),
        // Structure
        edit("split", OFF, At::Inside("Coloured character style, nothing", 9), vec![C::InsertParagraph]).reaching(),
        edit("join", OFF, At::Start("Colour auto over"), vec![C::Delete(DeleteOptions { direction: Direction::Backward, unit: None })]).reaching(),
        edit(
            "paste within the part",
            TOGGLES,
            At::Text("Chain level three in a bold"),
            vec![
                Command::Copy,
                C::MoveSelection(MoveSelection { by: MoveUnit::Document, direction: Direction::Forward, extend: None }),
                C::Paste(PasteOptions::default()),
            ],
        )
        .reaching(),
        // Review
        edit(
            "a tracked format change, accepted",
            OFF,
            At::Text("Underlined character style"),
            vec![C::SetTrackChanges(true), C::SetBold(true), C::AcceptAllRevisions(Default::default())],
        )
        .reaching(),
        edit(
            "a tracked format change, rejected",
            OFF,
            At::Text("Underlined character style"),
            vec![C::SetTrackChanges(true), C::SetBold(true), C::RejectAllRevisions(Default::default())],
        )
        .reaching(),
        // Unmodelled markup beside an edited property
        edit("bold beside unread children and attributes", UNKNOWN, At::Text("Bold run whose unread"), vec![C::SetItalic(true)]).runs(|p, cx| {
            on(p, cx, "i");
            on(p, cx, "iCs");
        }),
        edit(
            "alignment beside unread paragraph children",
            UNKNOWN,
            At::Whole("Paragraph with adjustRightInd"),
            vec![C::SetAlignment(Alignment::Right)],
        )
        .para(|p, cx| p.set("jc", el(cx, "jc", &[("val", "right")]))),
    ]
}

fn para_by_label<'a>(d: &'a Document, ids: &[ParaId], label: &str) -> (usize, &'a Paragraph) {
    let text = |p: &Paragraph| p.inlines.iter().filter_map(|i| if let Inline::Text(t, _) = i { Some(&**t) } else { None }).collect::<String>();
    ids.iter()
        .enumerate()
        .find_map(|(n, id)| {
            let p = find(d, id.0)?;
            text(p).starts_with(label).then_some((n, p))
        })
        .unwrap_or_else(|| panic!("no paragraph starts {label:?}"))
}

fn find(d: &Document, id: u64) -> Option<&Paragraph> {
    fn walk(blocks: &[Block], id: u64) -> Option<&Paragraph> {
        blocks.iter().find_map(|b| match b {
            Block::Para(p) => (p.id == id).then_some(p),
            Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).find_map(|c| walk(&c.blocks, id)),
        })
    }
    d.sections.iter().find_map(|s| walk(&s.blocks, id))
}

fn select(e: &mut Editor, at: At) -> u64 {
    let ids = texts_ids(e);
    let label = match at {
        At::Text(l) | At::Whole(l) | At::Start(l) | At::Inside(l, _) => l,
    };
    let (n, p) = para_by_label(e.document(), &ids, label);
    let (id, target) = (ParaId(p.id), p.id);
    match at {
        At::Text(_) => e.select_range(id, Unit(0), Unit(u32::MAX), fonts()),
        At::Whole(_) => e.select_between((id, Unit(0)), (ids[n + 1], Unit(0)), fonts()),
        At::Start(_) => e.select_range(id, Unit(0), Unit(0), fonts()),
        At::Inside(_, u) => e.select_range(id, Unit(u), Unit(u), fonts()),
    };
    target
}

/// The run properties at each character of the paragraph's text, parsed from their XML (after `patch`).
fn run_props(colours: &ThemeColours, cx: &Cx, p: &Paragraph, patch: Option<Patch>) -> Vec<RunProps> {
    let parse = |raw: Option<&str>| raw.and_then(|x| cx.parse(x, |_, el| RunProps::parse(Some(el), colours))).unwrap_or_default();
    p.inlines
        .iter()
        .filter_map(|i| if let Inline::Text(t, r) = i { Some((t, r)) } else { None })
        .flat_map(|(t, r)| {
            let raw = match patch {
                Some(f) => {
                    let mut props = Props::parse(r.direct.as_read().map(|x| &**x), "rPr", cx);
                    f(&mut props, cx);
                    props.xml()
                }
                None => written(colours, cx, r),
            };
            std::iter::repeat_n(parse(raw.as_deref()), t.chars().count())
        })
        .collect()
}

fn para_props(colours: &ThemeColours, cx: &Cx, p: &Paragraph, patch: Option<Patch>) -> ParaProps {
    let raw = match patch {
        Some(f) => {
            let mut props = Props::parse(p.style.direct.as_read().map(|x| &**x), "pPr", cx);
            f(&mut props, cx);
            props.xml()
        }
        None => p.style.direct.xml(colours, cx).map(String::from),
    };
    raw.and_then(|x| cx.parse(&x, |_, el| ParaProps::parse(Some(el), colours))).unwrap_or_default()
}

fn run(edit: &Edit) {
    let what = edit.name;
    let mut e = Editor::open(&model(edit.fixture), fonts()).expect("opens");
    e.complete(fonts());
    let read = authored(e.document(), e.docx());
    let target = select(&mut e, edit.at);
    let before = find(e.document(), target).expect("the target").clone();
    let mut steps = 0;
    for c in &edit.commands {
        match e.execute(c.clone(), fonts()) {
            Outcome::Changed(_) => steps += 1,
            Outcome::Moved => {}
            out => panic!("{what}: {c:?} gave {out:?}"),
        }
    }
    e.complete(fonts());
    let edited = authored(e.document(), e.docx());
    let d = e.document();
    let (colours, cx) = (colours(d), cx(e.docx()));
    if edit.runs.is_some() || edit.para.is_some() {
        let after = find(d, target).expect("the target");
        if edit.runs.is_some() {
            assert_eq!(run_props(&colours, &cx, after, None), run_props(&colours, &cx, &before, edit.runs), "{what}: the runs' authored properties");
        }
        if edit.para.is_some() {
            assert_eq!(
                para_props(&colours, &cx, after, None),
                para_props(&colours, &cx, &before, edit.para),
                "{what}: the paragraph's authored properties"
            );
        }
    }
    if edit.local {
        let others = |a: &Authored| a.iter().filter(|p| p.0 != target).cloned().collect::<Authored>();
        assert_eq!(others(&edited), others(&read), "{what}: other paragraphs keep their authored XML");
    }
    for n in 0..steps {
        assert!(matches!(e.execute(Command::Undo(Default::default()), fonts()), Outcome::Changed(_)), "{what}: undo {n}");
    }
    e.complete(fonts());
    assert_eq!(authored(e.document(), e.docx()), read, "{what}: undo restores the authored XML as read");
    for n in 0..steps {
        assert!(matches!(e.execute(Command::Redo(Default::default()), fonts()), Outcome::Changed(_)), "{what}: redo {n}");
    }
    e.complete(fonts());
    assert_eq!(authored(e.document(), e.docx()), edited, "{what}: redo restores the edited XML");
}

#[test]
fn each_representative_edit_writes_what_a_patch_of_its_xml_gives() {
    for edit in edits() {
        run(&edit);
    }
}

/// Runs pasted from a document that binds the main namespace to another prefix keep their formatting and are written
/// in this document's prefixes.
#[test]
fn runs_pasted_from_another_prefix_are_written_in_this_ones() {
    let mut src = Editor::open(&model("foreign-content-copy-source.docx"), fonts()).expect("opens");
    src.execute(Command::SelectAll, fonts());
    let frag = src.copy().expect("copies");
    let mut dst = Editor::open(&model("foreign-content-copy-destination.docx"), fonts()).expect("opens");
    let first = texts_ids(&dst)[0];
    dst.select_range(first, Unit(0), Unit(0), fonts());
    assert!(matches!(dst.paste_fragment(&frag, fonts()), Outcome::Changed(_)), "pasted");
    let d = dst.document();
    let (colours, cx) = (colours(d), cx(dst.docx()));
    let mut styled = 0;
    for p in d.sections.iter().flat_map(|s| &s.blocks).filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None }) {
        for r in std::iter::once(&p.mark).chain(p.inlines.iter().filter_map(Inline::run)) {
            let Some(x) = written(&colours, &cx, r) else { continue };
            let read = cx.parse(&x, |_, el| char_props::parse(el).0);
            assert_eq!(read.as_ref(), r.direct.props().map(|p| &**p), "{x} reads as written here");
            styled += usize::from(r.style_id.as_deref() == Some("SourceMark"));
        }
    }
    assert!(styled > 0, "the pasted run keeps its character style");
    let quote = |d: &Document| {
        let paras = d.sections.iter().flat_map(|s| &s.blocks).filter_map(|b| if let Block::Para(p) = b { Some(p) } else { None });
        paras.filter(|p| p.style.style_id.as_deref() == Some("SourceQuote")).count()
    };
    assert_eq!(quote(d), 1, "the pasted paragraph keeps its style");
    let saved = crate::docx::write::save(d, dst.docx()).expect("saves");
    let (again, _) = crate::docx::read_editable(&saved).expect("reads back");
    assert_eq!(quote(&again), 1, "the pasted paragraph keeps its style, saved");
    let main = crate::docx::package::read(&saved, &[], "word/document.xml").expect("reads").expect("the main part");
    assert!(main.contains("<m:oMath xmlns:m="), "the equation comes, its namespace declared");
}

/// Every fixture's documents read for editing that have definitions and a source package.
fn fixtures() -> impl Iterator<Item = (std::path::PathBuf, Document, Session)> {
    let mut paths = Vec::new();
    crate::layout::tests::output::fixtures(&crate::layout::tests::output::root().join("fixtures"), &mut paths);
    paths.into_iter().filter_map(|path| {
        let (d, dx) = crate::docx::read_editable(&std::fs::read(&path).expect("reads")).ok()?;
        (d.definitions.is_some() && dx.source.is_some()).then_some((path, d, dx))
    })
}

/// `rpr`'s typed properties and revisions, written again by the typed serializer, parse to the same typed properties
/// and revisions, and to the same properties on the XML path, and the writing holds every element, text and
/// attribute value of `rpr` (whatever its prefixes and order); converting the XML path's properties gives the typed
/// ones but for what that path doesn't read.
fn typed_round_trip(rpr: roxmltree::Node, cx: &Cx, colours: &ThemeColours, what: &str) {
    let typed = char_props::parse(rpr);
    let xml = char_props::serialize(&typed.0, &typed.1, colours, cx);
    let again = cx.parse(&xml, |_, el| char_props::parse(el)).unwrap_or_else(|| panic!("{what}: written as {xml}, parses"));
    assert_eq!(again, typed, "{what}: typed, written as {xml}");
    let lost = cx.parse(&xml, |_, el| char_props::tests::lost(rpr, el)).unwrap_or_default();
    assert!(lost.is_empty(), "{what}: written as {xml}, loses {lost:?}");
    let read = RunProps::parse(Some(rpr), colours);
    assert_eq!(cx.parse(&xml, |_, el| RunProps::parse(Some(el), colours)), Some(read.clone()), "{what}: on the XML path, written as {xml}");
    let mut typed = typed.0;
    (typed.foreign, typed.lang.complex, typed.spec_vanish) = (None, None, None);
    let auto = |c: &mut Option<Color>| *c = c.filter(|c| *c != Color::Auto);
    if let Some(u) = &mut typed.underline {
        auto(&mut u.color);
    }
    if let Some(s) = &mut typed.shading {
        auto(&mut s.color);
        auto(&mut s.fill);
    }
    if let Some(b) = &mut typed.border {
        auto(&mut b.color);
    }
    assert_eq!(char_props::from_run_props(&read), typed, "{what}: converted from the XML path");
}

/// `ppr`'s typed properties, written again by the typed serializer with the children other nodes own, parse to the
/// same typed properties, and to the same properties on the XML path, and the writing holds every element, text and
/// attribute value of `ppr`; converting the XML path's properties gives the typed ones but for what that path doesn't
/// read.
fn typed_ppr_round_trip(ppr: roxmltree::Node, cx: &Cx, colours: &ThemeColours, what: &str) {
    let typed = para_props::parse(ppr);
    let text = ppr.document().input_text();
    let own = |name| crate::docx::xml::child(ppr, name).map(|c| &text[c.range()]);
    let owned = para_props::Owned { mark: own("rPr"), section: own("sectPr"), change: own("pPrChange") };
    let xml = para_props::serialize(&typed, owned, colours, cx);
    let again = cx.parse(&xml, |_, el| para_props::parse(el)).unwrap_or_else(|| panic!("{what}: written as {xml}, parses"));
    assert_eq!(again, typed, "{what}: typed, written as {xml}");
    let lost = cx.parse(&xml, |_, el| char_props::tests::lost(ppr, el)).unwrap_or_default();
    assert!(lost.is_empty(), "{what}: written as {xml}, loses {lost:?}");
    let read = ParaProps::parse(Some(ppr), colours);
    assert_eq!(cx.parse(&xml, |_, el| ParaProps::parse(Some(el), colours)), Some(read.clone()), "{what}: on the XML path, written as {xml}");
    let mut typed = typed;
    typed.foreign = None;
    let auto = |c: &mut Option<Color>| *c = c.filter(|c| *c != Color::Auto);
    if let Some(s) = &mut typed.shading {
        auto(&mut s.color);
        auto(&mut s.fill);
    }
    let b = &mut typed.borders;
    for side in [&mut b.top, &mut b.bottom, &mut b.left, &mut b.right, &mut b.between].into_iter().flatten() {
        auto(&mut side.color);
    }
    assert_eq!(para_props::from_para_props(&read), typed, "{what}: converted from the XML path");
}

/// Every `w:pgBorders` in every fixture's main part (a section's, and a tracked change's earlier one) is the one its
/// section writes while unchanged; its typed borders, written again by the typed serializer, parse to the same typed
/// borders and draw the same borders, and the writing holds every element, text and attribute value of it.
#[test]
fn page_border_xml_round_trips_through_the_typed_writer() {
    let mut n = 0;
    for (path, d, dx) in fixtures() {
        let cx = cx(&dx);
        let colours = &colours(&d);
        let src = &dx.source.as_ref().expect("a source").xml;
        let doc = roxmltree::Document::parse(src).expect("the main part parses");
        let what = |raw: &str| format!("{}: {raw}", path.display());
        let (mut body, mut earlier) = (Vec::new(), Vec::new());
        for b in doc.descendants().filter(|n| crate::docx::xml::is_w(*n, "pgBorders")) {
            let raw = &src[b.range()];
            let typed = page_borders::parse(b);
            let xml = page_borders::serialize(&typed, colours, &cx);
            let again = cx.parse(&xml, |_, el| page_borders::parse(el)).unwrap_or_else(|| panic!("{}: written as {xml}, parses", what(raw)));
            assert_eq!(again, typed, "{}: typed, written as {xml}", what(raw));
            let lost = cx.parse(&xml, |_, el| char_props::tests::lost(b, el)).unwrap_or_default();
            assert!(lost.is_empty(), "{}: written as {xml}, loses {lost:?}", what(raw));
            let drawn = cx.parse(&xml, |_, el| page_borders::effective(el, colours, true, true));
            assert_eq!(drawn, Some(page_borders::effective(b, colours, true, true)), "{}: drawn, written as {xml}", what(raw));
            let tracked = b.ancestors().any(|a| crate::docx::xml::is_w(a, "sectPrChange"));
            if tracked { &mut earlier } else { &mut body }.push(raw);
            n += 1;
        }
        let held = |p: &crate::docx::SectionPage| p.page_borders_direct.xml(colours, &cx).map(|x| x.into_owned());
        let sections: Vec<String> = d.sections.iter().filter_map(|s| held(&s.page())).collect();
        assert_eq!(sections, body, "{}: each section's as read", path.display());
        let changes: Vec<String> = d.sections.iter().filter_map(|s| s.change.as_ref().and_then(|c| held(&c.previous))).collect();
        assert_eq!(changes, earlier, "{}: each tracked change's earlier one as read", path.display());
    }
    assert!(n >= 4, "only {n} page border elements checked");
}

/// Every paragraph property element in every fixture (the main part's, its tracked changes' earlier ones, a style's,
/// a table style region's, a list level's and the document defaults') round trips through the typed parse and
/// serializer.
#[test]
fn paragraph_property_xml_round_trips_through_the_typed_writer() {
    let mut n = 0;
    for (path, d, dx) in fixtures() {
        let cx = cx(&dx);
        let colours = &colours(&d);
        let what = |raw: &str| format!("{}: {raw}", path.display());
        let src = &dx.source.as_ref().expect("a source").xml;
        let doc = roxmltree::Document::parse(src).expect("the main part parses");
        for p in doc.descendants().filter(|n| crate::docx::xml::is_w(*n, "pPr")) {
            typed_ppr_round_trip(p, &cx, colours, &what(&src[p.range()]));
            n += 1;
        }
        let (scx, styles) = style_elements(&d);
        let styles: Vec<&str> = styles.iter().map(String::as_str).collect();
        for raw in styles {
            let k = scx.parse(raw, |_, el| {
                let pprs = el.descendants().filter(|n| crate::docx::xml::is_w(*n, "pPr"));
                pprs.map(|p| typed_ppr_round_trip(p, &scx, colours, &what(raw))).count()
            });
            n += k.unwrap_or_else(|| panic!("{}: parses", what(raw)));
        }
    }
    assert!(n > 7_000, "only {n} paragraph property elements checked");
}

/// What the table property round trip checked: elements of each kind, and cells whose text flow the XML path keeps as
/// written where the typed path takes Word's value for it.
#[derive(Default)]
struct TableCounts {
    tables: usize,
    exceptions: usize,
    rows: usize,
    cells: usize,
    strict_flows: usize,
}

/// `el`, a table's, a row's exceptions', a row's or a cell's property element: its holder writes it as read; its typed
/// properties, written again by the typed serializer with the children other nodes own, parse to the same typed
/// properties and to the same properties on the XML path, and the writing holds every element, text and attribute
/// value of `el`; written over itself with nothing set it is as read; and the XML path's properties built from the
/// typed ones are the XML path's parse of `el`, and survive a conversion to typed properties and back.
fn typed_table_round_trip(el: roxmltree::Node, cx: &Cx, colours: &ThemeColours, what: &str, counts: &mut TableCounts) {
    use crate::docx::props::{TblProps, TcProps, TrProps};
    use crate::docx::table_props::{self as tp, CellDirect, ExceptionsDirect, RowDirect, TableDirect};
    let text = &el.document().input_text()[el.range()];
    let owned = |names: &[&'static str]| -> Vec<(&'static str, &str)> {
        names.iter().filter_map(|n| crate::docx::xml::child(el, n).map(|c| (*n, &el.document().input_text()[c.range()]))).collect()
    };
    macro_rules! round_trip {
        ($holder:ty, $owned:expr, $frozen:expr) => {{
            let typed = <$holder>::parse(el);
            let held = <$holder>::read(typed.clone(), text.into());
            assert_eq!(held.xml(colours, cx).as_deref(), Some(text), "{what}: as read");
            let xml = <$holder>::serialize(&typed, &owned($owned), colours, cx);
            let again = cx.parse(&xml, |_, e| <$holder>::parse(e)).unwrap_or_else(|| panic!("{what}: written as {xml}, parses"));
            assert_eq!(again, typed, "{what}: typed, written as {xml}");
            let lost = cx.parse(&xml, |_, e| char_props::tests::lost(el, e)).unwrap_or_default();
            assert!(lost.is_empty(), "{what}: written as {xml}, loses {lost:?}");
            let frozen = $frozen(el);
            assert_eq!(cx.parse(&xml, |_, e| $frozen(e)).as_ref(), Some(&frozen), "{what}: on the XML path, written as {xml}");
            assert_eq!(<$holder>::written_over(&typed, colours, cx, Some((&typed, text)), &[]).as_deref(), Some(text), "{what}: written over itself");
            (typed, frozen)
        }};
    }
    match el.tag_name().name() {
        "tblPr" | "tblPrEx" => {
            let (typed, frozen) = if el.tag_name().name() == "tblPr" {
                counts.tables += 1;
                round_trip!(TableDirect, &["tblPrChange"], |e| TblProps::parse(Some(e), colours))
            } else {
                counts.exceptions += 1;
                round_trip!(ExceptionsDirect, &["tblPrExChange"], |e| TblProps::parse(Some(e), colours))
            };
            assert_eq!(tp::tbl_props(&typed, colours), frozen, "{what}: as the XML path holds it");
            assert_eq!(tp::tbl_props(&tp::from_tbl_props(&frozen), colours), frozen, "{what}: converted from the XML path and back");
            let first = |name| crate::docx::xml::child(el, name).and_then(crate::docx::xml::val);
            assert_eq!(typed.caption.as_deref(), first("tblCaption"), "{what}: caption");
            assert_eq!(typed.description.as_deref(), first("tblDescription"), "{what}: description");
        }
        "trPr" => {
            counts.rows += 1;
            let (typed, frozen) = round_trip!(RowDirect, &["ins", "del", "trPrChange"], |e| TrProps::parse(Some(e)));
            assert_eq!(tp::tr_props(&typed), frozen, "{what}: as the XML path holds it");
            assert_eq!(tp::tr_props(&tp::from_tr_props(&frozen)), frozen, "{what}: converted from the XML path and back");
            let first = |name| crate::docx::xml::child(el, name);
            assert_eq!(typed.division, first("divId").and_then(|n| crate::docx::xml::int(crate::docx::xml::val(n))), "{what}: division");
            assert_eq!(typed.hidden.unwrap_or(false), first("hidden").is_some_and(crate::docx::xml::on_off), "{what}: hidden");
        }
        "tcPr" => {
            counts.cells += 1;
            let (typed, mut frozen) =
                round_trip!(CellDirect, &["cellIns", "cellDel", "cellMerge", "tcPrChange"], |e| TcProps::parse(Some(e), colours));
            let first = crate::docx::xml::child(el, "hideMark");
            assert_eq!(typed.hide_mark.unwrap_or(false), first.is_some_and(crate::docx::xml::on_off), "{what}: hidden mark");
            // A strict or unknown text direction as Word writes its flow
            let flow = frozen.text_direction.as_deref().map(|v| tp::flow_literal(crate::docx::model::text_flow(v)));
            if flow != frozen.text_direction.as_deref() {
                counts.strict_flows += 1;
                frozen.text_direction = flow.map(str::to_string);
            }
            assert_eq!(tp::tc_props(&typed, colours), frozen, "{what}: as the XML path holds it");
            assert_eq!(tp::tc_props(&tp::from_tc_props(&frozen), colours), frozen, "{what}: converted from the XML path and back");
        }
        _ => {}
    }
}

/// Every table, row exceptions, row and cell property element in every fixture (the main part's, its tracked changes'
/// earlier ones, a table style's and its regions') round trips through the typed parse and serializer, and its typed
/// properties are what the XML path reads.
#[test]
fn table_property_xml_round_trips_through_the_typed_writer() {
    let mut counts = TableCounts::default();
    let table = |n: &roxmltree::Node| ["tblPr", "tblPrEx", "trPr", "tcPr"].iter().any(|name| crate::docx::xml::is_w(*n, name));
    for (path, d, dx) in fixtures() {
        let cx = cx(&dx);
        let colours = &colours(&d);
        let what = |raw: &str| format!("{}: {raw}", path.display());
        let src = &dx.source.as_ref().expect("a source").xml;
        let doc = roxmltree::Document::parse(src).expect("the main part parses");
        for p in doc.descendants().filter(table) {
            typed_table_round_trip(p, &cx, colours, &what(&src[p.range()]), &mut counts);
        }
        let (scx, styles) = style_elements(&d);
        let styles: Vec<&str> = styles.iter().map(String::as_str).collect();
        for raw in styles {
            let parsed = scx.parse(raw, |_, el| {
                for p in el.descendants().filter(table) {
                    typed_table_round_trip(p, &scx, colours, &what(raw), &mut counts);
                }
            });
            assert!(parsed.is_some(), "{}: parses", what(raw));
        }
    }
    let TableCounts { tables, exceptions, rows, cells, strict_flows } = counts;
    eprintln!("checked {tables} tables, {exceptions} row exceptions, {rows} rows, {cells} cells; {strict_flows} strict text flows");
    assert!(
        tables > 0 && exceptions > 0 && rows > 0 && cells > 0,
        "only {tables} tables, {exceptions} exceptions, {rows} rows and {cells} cells checked"
    );
}

/// Every paragraph's property XML in every fixture, written again by the property writer, parses to the same
/// properties, whatever prefix (or default namespace) the element names its namespace with; every run property
/// element (a run's, a mark's and a formatting change's earlier one, as held and as written in the main part, with
/// its revisions, and a style's, a table style region's and the document defaults') round trips through the typed
/// parse and serializer.
#[test]
fn property_xml_round_trips_through_the_writer() {
    let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
    let (had, has) = (format!(r#"<w:rPr {w}><w:b w:val="1"/></w:rPr>"#), format!(r#"<w:rPr {w}><w:b/></w:rPr>"#));
    let (had, has) = (roxmltree::Document::parse(&had).expect("parses"), roxmltree::Document::parse(&has).expect("parses"));
    assert_eq!(char_props::tests::lost(had.root_element(), has.root_element()).len(), 1, "a value left out is lost");
    let (mut ppr, mut rpr) = (0, 0);
    for (path, d, dx) in fixtures() {
        let cx = cx(&dx);
        let colours = &colours(&d);
        let what = |raw: &str| format!("{}: {raw}", path.display());
        for p in authored(&d, &dx) {
            if let Some(raw) = p.1.as_deref() {
                let again = Props::parse(Some(raw), "pPr", &cx).xml();
                let parse =
                    |x: &str| cx.parse(x, |_, el| ParaProps::parse(Some(el), colours)).unwrap_or_else(|| panic!("{}: parses: {x}", what(raw)));
                // No XML written back: the writer left out an element with nothing in it.
                let written = again.as_deref().map_or_else(ParaProps::default, parse);
                assert_eq!(parse(raw), written, "{}", what(raw));
                ppr += 1;
            }
        }
        each_rpr(&d, &mut |raw| {
            cx.parse(raw, |_, el| typed_round_trip(el, &cx, colours, &what(raw))).unwrap_or_else(|| panic!("{}: parses", what(raw)));
            rpr += 1;
        });
        let src = &dx.source.as_ref().expect("a source").xml;
        let doc = roxmltree::Document::parse(src).expect("the main part parses");
        for n in doc.descendants().filter(|n| crate::docx::xml::is_w(*n, "rPr") && !in_change(*n)) {
            typed_round_trip(n, &cx, colours, &what(&src[n.range()]));
            rpr += 1;
        }
        let (scx, styles) = style_elements(&d);
        let styles: Vec<&str> = styles.iter().map(String::as_str).collect();
        for raw in styles {
            let n = scx.parse(raw, |_, el| {
                let rprs = el.descendants().filter(|n| crate::docx::xml::is_w(*n, "rPr") && !in_change(*n));
                rprs.map(|n| typed_round_trip(n, &scx, colours, &what(raw))).count()
            });
            rpr += n.unwrap_or_else(|| panic!("{}: parses", what(raw)));
        }
    }
    assert!(ppr > 7_000, "only {ppr} paragraph property elements checked");
    assert!(rpr > 4_500, "only {rpr} run property elements checked");
}

/// Whether a property element is a formatting change's earlier one.
fn in_change(n: roxmltree::Node) -> bool {
    n.parent_element().is_some_and(|p| p.tag_name().name().ends_with("PrChange"))
}

/// Every run property element a body paragraph's mark and text runs hold as written: their own and their formatting
/// changes' earlier ones.
fn each_rpr(d: &Document, f: &mut dyn FnMut(&str)) {
    fn walk(blocks: &[Block], f: &mut dyn FnMut(&str)) {
        for b in blocks {
            match b {
                Block::Para(p) => {
                    let runs = p.inlines.iter().filter_map(|i| if let Inline::Text(_, r) = i { Some(r) } else { None });
                    for r in std::iter::once(&p.mark).chain(runs) {
                        let previous = r.rev.fmt.as_ref().and_then(|c| c.previous.direct.as_read().map(|x| &**x));
                        r.direct.as_read().map(|x| &**x).into_iter().chain(previous).for_each(&mut *f);
                    }
                }
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, f)),
            }
        }
    }
    d.sections.iter().for_each(|s| walk(&s.blocks, f));
}

// Style definitions

/// A relationship target of `from` of the kind its type ends with.
fn related(pkg: &[u8], from: &str, kind: &str) -> Option<String> {
    let rels = crate::docx::package::read(pkg, &[], &crate::docx::package::rels_name(from)).ok()??;
    let dom = roxmltree::Document::parse(&rels).ok()?;
    let target = dom
        .root_element()
        .children()
        .filter(|r| r.attribute("Type").is_some_and(|t| t.ends_with(&format!("/{kind}"))) && r.attribute("TargetMode") != Some("External"))
        .find_map(|r| r.attribute("Target"))?;
    Some(crate::docx::package::resolve(from, target))
}

/// Every styles part of every fixture (the document's and the glossary's), with its document's theme colours.
fn styles_parts() -> Vec<(String, String, ThemeColours)> {
    let mut paths = Vec::new();
    crate::layout::tests::output::fixtures(&crate::layout::tests::output::root().join("fixtures"), &mut paths);
    let mut out = Vec::new();
    for path in paths {
        let Ok(pkg) = std::fs::read(&path) else { continue };
        let Some(main) = related(&pkg, "", "officeDocument") else { continue };
        let read = |name: Option<String>| name.and_then(|n| crate::docx::package::read(&pkg, &[], &n).ok().flatten());
        let theme = crate::docx::drawing::theme::theme(read(related(&pkg, &main, "theme")).as_deref());
        let settings = read(related(&pkg, &main, "settings"));
        let tree = settings.as_deref().and_then(|x| roxmltree::Document::parse(x).ok());
        let colours = ThemeColours::new(&theme, &crate::docx::drawing::theme::colour_map(tree.as_ref().map(|d| d.root_element())));
        let mut sources = vec![main.clone()];
        sources.extend(related(&pkg, &main, "glossaryDocument"));
        for from in sources {
            if let Some(xml) = read(related(&pkg, &from, "styles")) {
                out.push((format!("{}: {from}", path.display()), xml, colours));
            }
        }
    }
    out
}

/// Every `w:style` (with an id), `w:docDefaults` and `w:latentStyles` of every fixture's styles parts round trips
/// through the typed parse, serializer and holders.
#[test]
fn style_definitions_round_trip_through_the_typed_writer() {
    let mut n = style_xml_tests::Counts::default();
    for (what, xml, colours) in styles_parts() {
        let doc = roxmltree::Document::parse(&xml).unwrap_or_else(|e| panic!("{what}: {e}"));
        let cx = StyleHolders::parse(Some(&xml)).cx();
        for el in doc.root_element().children().filter(|c| c.is_element()) {
            let style = is_w(el, "style") && attr(el, "styleId").is_some();
            if style || is_w(el, "docDefaults") || is_w(el, "latentStyles") {
                style_xml_tests::round_trip(el, &cx, &colours, &format!("{what}: {}", &xml[el.range()]), &mut n);
            }
        }
    }
    eprintln!("round tripped {n:?}");
    assert!(n.styles > 2000 && n.regions > 700 && n.defaults > 200 && n.latent > 0, "only {n:?}");
}

#[test]
fn bold_on_a_run_under_a_locally_bound_prefix_keeps_its_underline() {
    let label = "Main namespace bound to w on this paragraph";
    let mut e = Editor::open(&model("namespace-dependencies.docx"), fonts()).expect("opens");
    select(&mut e, At::Text(label));
    assert!(matches!(e.execute(C::SetBold(true), fonts()), Outcome::Changed(_)));
    let holds = |d: &Document, dx: &Session| {
        let ids: Vec<ParaId> = authored(d, dx).iter().map(|p| ParaId(p.0)).collect();
        let (_, p) = para_by_label(d, &ids, label);
        let run = p.inlines.iter().find_map(Inline::run).expect("a run");
        assert!(run.bold && run.underline.is_some(), "the run is bold and keeps its underline: {:?}", run.direct.as_read());
    };
    holds(e.document(), e.docx());
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let (again, again_docx) = crate::docx::read_editable(&saved).expect("the saved package reads");
    holds(&again, &again_docx);
}

// Numbering definitions

/// Every numbering part of every fixture, with the theme colours of its document.
fn numbering_parts() -> Vec<(String, String, ThemeColours)> {
    let mut paths = Vec::new();
    crate::layout::tests::output::fixtures(&crate::layout::tests::output::root().join("fixtures"), &mut paths);
    let mut out = Vec::new();
    for path in paths {
        let bytes = std::fs::read(&path).expect("reads");
        let Ok(mut zip) = zip::ZipArchive::new(std::io::Cursor::new(&bytes[..])) else { continue };
        let names: Vec<String> = (0..zip.len())
            .filter_map(|i| zip.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
            .filter(|n| n.ends_with("numbering.xml"))
            .collect();
        if names.is_empty() {
            continue;
        }
        let colours = crate::docx::read_editable(&bytes).ok().map(|(d, _)| colours(&d)).unwrap_or_default();
        for name in names {
            let Some(xml) = zip.by_name(&name).ok().and_then(|f| crate::docx::package::text(f, &name).ok()) else { continue };
            out.push((format!("{}: {name}", path.display()), xml, colours));
        }
    }
    out
}

/// `el`'s holder writes it as read, and written over itself with nothing set it is as read; written again by the typed
/// serializer it reads the same and loses nothing. Its typed value; `None` when it isn't one.
fn list_round_trip<T: Element>(
    el: roxmltree::Node,
    cx: &Cx,
    colours: &ThemeColours,
    what: &str,
    serialize: fn(&T, &ThemeColours, &Cx) -> String,
) -> Option<T> {
    let raw = &el.document().input_text()[el.range()];
    let typed = T::parse(el)?;
    let held = <crate::docx::list_xml::Direct<T> as ListXml>::read(typed.clone(), raw.into());
    assert_eq!(ListXml::xml(&held, colours, cx), raw, "{what}: as read");
    assert_eq!(typed.written_over(colours, cx, (&typed, raw), &[]), raw, "{what}: written over itself");
    let again = serialize(&typed, colours, cx);
    assert_eq!(cx.parse(&again, |_, e| T::parse(e)).flatten().as_ref(), Some(&typed), "{what}: typed, written as {again}");
    let lost = cx.parse(&again, |_, e| char_props::tests::lost(el, e)).unwrap_or_default();
    assert!(lost.is_empty(), "{what}: written as {again}, loses {lost:?}");
    Some(typed)
}

/// What the list round trip checked.
#[derive(Debug, Default)]
struct ListCounts {
    parts: usize,
    defs: usize,
    levels: usize,
    lists: usize,
    overrides: usize,
    pictures: usize,
}

/// Every list definition, list and picture bullet in every fixture's numbering parts round trips through the typed
/// parse, serializer and holders.
#[test]
fn every_list_element_round_trips_through_the_typed_writer() {
    use crate::docx::list_xml;
    let mut n = ListCounts::default();
    for (what, xml, colours) in numbering_parts() {
        let Ok(doc) = roxmltree::Document::parse(&xml) else { continue };
        n.parts += 1;
        let cx = ListHolders::parse(Some(&xml)).cx();
        let root = doc.root_element();
        let what = |el: roxmltree::Node| format!("{what}: {}", &xml[el.range()]);
        for a in children(root, "abstractNum") {
            if let Some(d) = list_round_trip(a, &cx, &colours, &what(a), list_xml::serialize_def) {
                n.levels += d.levels.iter().flatten().count();
                n.defs += 1;
            }
        }
        for m in children(root, "num") {
            if let Some(l) = list_round_trip(m, &cx, &colours, &what(m), list_xml::serialize_list) {
                n.overrides += l.overrides.len();
                n.lists += 1;
            }
        }
        for p in children(root, "numPicBullet") {
            n.pictures += usize::from(list_round_trip(p, &cx, &colours, &what(p), list_xml::serialize_picture).is_some());
        }
    }
    assert!(n.parts >= 17 && n.defs >= 173 && n.levels >= 1_500 && n.lists >= 182 && n.overrides >= 20 && n.pictures >= 1, "only {n:?} checked");
}
