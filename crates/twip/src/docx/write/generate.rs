//! A package from the model alone: the writer against a new document's package, every node unanchored

use crate::docx::char_props::RunXml;
use crate::docx::definitions::Definitions;
use crate::docx::definitions::DefinitionsXml;
use crate::docx::list_xml::NumberingXml;
use crate::docx::origin::SectionOrigin;
use crate::docx::style_xml::StylesPart;
use crate::docx::table_props::TableXml;
use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::rc::Rc;

use super::super::Session;
use super::super::model::{
    Block, Cell, Control, ControlId, ControlKind, ControlProps, ControlRun, DataPart, Document, Float, HeaderFooterId, Inline, KeptKind, NoteKind,
    Origin, Paragraph, Picture, ResourceId, Row, Run, RunStyle, Section, Table,
};
use super::super::para_props::ParaDirect;
use super::super::review::{Comment, Comments, Permission, RangeKind, RangeMark};
use super::super::run_xml;
use super::super::table_props::{CellDirect, ExceptionsDirect, RowDirect, TableDirect};
use super::props::Cx;
use crate::drawing::Shape;
use crate::format::cascade::TableRegion;

/// What [`generate`] cannot write.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GenerateError {
    /// Content, formatting or a part of the document that generating does not cover, named.
    Unsupported(&'static str),
    /// The writer failed.
    Write(String),
}

impl fmt::Display for GenerateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            GenerateError::Unsupported(what) => write!(f, "cannot generate {what}"),
            GenerateError::Write(e) => write!(f, "cannot write the package: {e}"),
        }
    }
}

impl std::error::Error for GenerateError {}

/// `doc` as a new package, written from the model alone, whatever it was read from: body paragraphs of text, tabs and
/// breaks, their character and paragraph formatting and paragraph style, in the lists the document defines, tables of
/// them (their table style, table, row and cell properties), in sections of their page setup (each written as an edit of
/// the new document's section's page) with the headers and footers they show, of the same content, each written as a
/// new part; footnotes and endnotes of the same content (their references, numbers, note properties and separator
/// stories); comments (their ranges and references, authors, dates, threads, done state and bodies); pictures, inline
/// and floating, with their images; bookmarks, editable ranges and the document's protection; content controls; the
/// styles, document defaults, latent styles, list definitions and lists, each written from its definition; the settings
/// (compatibility mode and options among them), the theme and its colour map, the page background and the custom XML
/// parts. Anything else is an error that names it; nothing is left out.
pub fn generate(doc: &Document) -> Result<Vec<u8>, GenerateError> {
    let (blank, blank_session) = super::super::read_editable(&super::super::blank::blank_docx()).map_err(GenerateError::Write)?;
    let (Some(src), Some(new_res)) = (blank_session.source, blank.definitions.as_deref()) else {
        return Err(GenerateError::Write("the blank package reads without its source".into()));
    };
    let res = doc.definitions.as_deref().ok_or(GenerateError::Unsupported("a document without styles"))?;
    covered(doc, res)?;
    let cx = Cx::of(&src);
    let controls = controls(doc, &cx)?;
    for s in every_story(doc) {
        picture_boxes(s, &controls)?;
    }
    let sections = doc.sections.iter().map(|s| page(s, &blank.sections[0], blocks(&s.blocks, res, &cx, None)?)).collect::<Result<Vec<_>, _>>()?;
    let (footnotes, endnotes, separators) =
        (stories(&doc.footnotes, res, &cx)?, stories(&doc.endnotes, res, &cx)?, stories(&doc.separators, res, &cx)?);
    let story_cx = Cx::of_xml(&format!("<w:hdr {}/>", super::STORY_NS));
    let headers_footers = doc.stories.iter().map(|(id, b)| Ok((*id, blocks(b, res, &story_cx, None)?))).collect::<Result<_, GenerateError>>()?;
    let comments = comments(doc, res, &cx)?;
    let mut res = res.clone();
    // Application defaults: empty written ones.
    if res.typed().styles.defaults.is_none() {
        let empty = super::super::style_xml::DefaultsDef::typed(Rc::default());
        res.set_defaults(empty).map_err(|_| GenerateError::Write("the defaults don't read".into()))?;
    }
    let new = new_res.typed();
    let res = res.unanchored(new.styles.root().into(), new.numbering.root().to_string());
    let edited = |s: &Section| {
        s.read_page().is_some_and(|was| !super::super::page_borders::same_page(was, &s.page()))
            || (s.line_grid, s.rtl_gutter) != (blank.sections[0].line_grid, blank.sections[0].rtl_gutter)
    };
    let edited_sections = sections.iter().enumerate().filter(|(_, s)| edited(s)).map(|(k, _)| k).collect();
    // Every section but the last made before the new document's one
    let mut section_sources = vec![0; sections.len()];
    section_sources[sections.len() - 1] = 1;
    // The separator stories are listed as the writer lists those it writes.
    let mut settings = doc.settings.clone();
    settings.listed_notes = Vec::new();
    let data_parts = doc.data_parts.iter().map(|p| DataPart { src: None, changed: true, ..p.clone() }).collect();
    let out = Document {
        sections,
        stories: headers_footers,
        footnotes,
        endnotes,
        separators,
        comments,
        people: doc.people.clone(),
        properties: doc.properties.clone(),
        settings,
        definitions: Some(Rc::new(res)),
        images: doc.images.clone(),
        controls,
        theme: doc.theme.clone(),
        colour_map: doc.colour_map,
        page_colour: doc.page_colour,
        page_fill: doc.page_fill.clone(),
        page_colour_theme: doc.page_colour_theme,
        data_parts,
        ..Default::default()
    };
    let session = Session { source: Some(src), edited_sections, section_sources, ..Default::default() };
    let bytes = super::save(&out, &session).map_err(GenerateError::Write)?;
    let (back, _) = super::super::read_editable(&bytes).map_err(GenerateError::Write)?;
    reads_back(&out, &back)?;
    stories_read_back(&out, &back)?;
    definitions_read_back(out.definitions.as_deref(), back.definitions.as_deref())?;
    notes_read_back(&out, &back)?;
    comments_read_back(&out, &back)?;
    objects_read_back(&out, &back)?;
    controls_read_back(&out, &back)?;
    settings_read_back(&out, &back)?;
    theme_read_back(&out, &back)?;
    background_read_back(&out, &back)?;
    data_read_back(&out, &back)?;
    Ok(bytes)
}

/// Body or header and footer content unanchored: paragraphs (in `region` when they are in a cell) and tables.
fn blocks(blocks: &[Block], res: &Definitions, cx: &Cx, region: Option<&TableRegion>) -> Result<Vec<Block>, GenerateError> {
    blocks
        .iter()
        .map(|b| match b {
            Block::Para(p) => paragraph(p, res, cx, region).map(Block::Para),
            Block::Table(t) => table(t, res, cx).map(Block::Table),
        })
        .collect()
}

/// Each story of `m` (notes, separators) unanchored, as the body's content.
fn stories<K: Clone + Eq + Hash>(m: &HashMap<K, Vec<Block>>, res: &Definitions, cx: &Cx) -> Result<HashMap<K, Vec<Block>>, GenerateError> {
    m.iter().map(|(k, b)| Ok((k.clone(), blocks(b, res, cx, None)?))).collect()
}

/// `doc`'s comments unanchored: each one's body as the body's content, its initials as they are written (its own, else
/// its author's), its extensible data as the writer writes it from its durable id and UTC date.
fn comments(doc: &Document, res: &Definitions, cx: &Cx) -> Result<Comments, GenerateError> {
    let mut out = doc.comments.clone();
    for c in out.by_id.values_mut() {
        if c.extensible.0.as_deref().is_some_and(|x| !bare_extensible(x)) {
            return Err(GenerateError::Unsupported("a comment's extensible data"));
        }
        c.body = blocks(&c.body, res, cx, None)?;
        c.initials = c.initials.clone().or_else(|| doc.people.get(c.author).and_then(|p| p.initials.clone()));
        c.extensible = Default::default();
    }
    Ok(out)
}

/// Whether a `w16cex:commentExtensible` element as read holds only its durable id and UTC date, which the model holds.
fn bare_extensible(raw: &str) -> bool {
    let name = raw.get(1..).unwrap_or("").split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("");
    let prefix = name.rsplit_once(':').map_or("", |(p, _)| p);
    let declared = if prefix.is_empty() { String::new() } else { format!(" xmlns:{prefix}=\"urn:x\"") };
    let wrapped = format!("<r{declared}>{raw}</r>");
    let Ok(dom) = roxmltree::Document::parse(&wrapped) else { return false };
    let mut els = dom.root_element().children().filter(roxmltree::Node::is_element);
    els.next().is_some_and(|e| !e.has_children() && e.attributes().all(|a| matches!(a.name(), "durableId" | "dateUtc"))) && els.next().is_none()
}

/// `t` unanchored: its table style reference among its own properties, which the writer writes, as it does a new
/// table's, from its resolved properties; its rows' properties, exceptions and cells' properties as their typed
/// properties write them; its cells' content in their table style regions.
fn table(t: &Table, res: &Definitions, cx: &Cx) -> Result<Table, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    if t.change.is_some() || t.grid_change.is_some() {
        return fail("a tracked change");
    }
    let mut own = (**t.direct.get()).clone();
    if own.style.is_none() {
        own.style = t.style_id.as_deref().map(Into::into);
    }
    let mut out = Table { origin: Origin::NONE, direct: TableDirect::typed(Rc::new(own)), ..t.clone() };
    for (ri, row) in out.rows.iter_mut().enumerate() {
        if row.rev.ins.is_some() || row.rev.del.is_some() || row.rev.change.is_some() || row.rev.ex_change.is_some() {
            return fail("a tracked change");
        }
        if row.div.is_some() {
            return fail("an HTML division");
        }
        *row = Row {
            origin: Origin::NONE,
            direct: RowDirect::typed(row.direct.get().clone()),
            exceptions: ExceptionsDirect::typed(row.exceptions.get().clone()),
            ..row.clone()
        };
        for (ci, cell) in row.cells.iter_mut().enumerate() {
            if cell.rev.structural.is_some() || cell.rev.change.is_some() {
                return fail("a tracked change");
            }
            let region = res.cascade().region_of(t, ri, ci);
            let content = blocks(&cell.blocks, res, cx, Some(&region))?;
            // Its own properties, an empty element for none: the writer adds its width, span and merge to them.
            let props = cell.direct.get();
            let direct = if **props == crate::format::CellProps::default() {
                CellDirect::from_xml(Some(&format!("<{}tcPr/>", cx.w)), cx)
            } else {
                CellDirect::typed(props.clone())
            };
            *cell = Cell { direct, blocks: content, ..cell.clone() };
        }
    }
    Ok(out)
}

/// `s`'s page setup, headers and footers and `blocks` on the new document's section `blank`: written as an edit of its
/// page.
fn page(s: &Section, blank: &Section, blocks: Vec<Block>) -> Result<Section, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    if s.line_grid.is_some_and(|g| super::line_grid_of(super::line_pitch(g)) != g) {
        return fail("a line grid");
    }
    // Art borders name their pictures by relationship, and the new package has none of them.
    let r = crate::docx::xml::R;
    let names_r = |c: &crate::format::ForeignChild| {
        c.bindings.iter().any(|(_, u)| &**u == r)
            || super::super::prop_xml::reread(c, |x| {
                x.descendants()
                    .filter(|d| d.is_element())
                    .any(|d| d.tag_name().namespace() == Some(r) || d.attributes().any(|a| a.namespace() == Some(r)))
            })
            .unwrap_or(true)
    };
    let by_relationship = s
        .page_borders_direct
        .get()
        .as_deref()
        .and_then(|p| p.foreign.as_deref())
        .is_some_and(|f| f.attributes.iter().any(|a| &*a.name.ns == r) || f.children.iter().chain(&f.kept).any(names_r));
    if by_relationship {
        return fail("page borders drawn with pictures");
    }
    let borders = super::super::page_borders::PageBordersDirect::typed(s.page_borders_direct.get().clone());
    Ok(Section { blocks, page_borders_direct: borders, change: None, origin: Origin::new(blank.page()), ..s.clone() })
}

/// `back`, the package written, reads back with `out`'s sections, each with its page setup and its tables as they are.
fn reads_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    if back.sections.len() != out.sections.len() {
        return Err(GenerateError::Write("the package reads back without its sections".into()));
    }
    // Their headers and footers apart: the parts read back are new stories
    let page = |s: &Section| super::super::SectionPage { headers: Default::default(), footers: Default::default(), ..s.page() };
    for (s, b) in out.sections.iter().zip(&back.sections) {
        // The page borders by their typed value: what is read back holds the element written too
        if !page(b).authored_eq(&page(s)) || (b.line_grid, b.rtl_gutter) != (s.line_grid, s.rtl_gutter) {
            return Err(GenerateError::Unsupported("a page setup that reads back otherwise"));
        }
        if !same_tables(&s.blocks, &b.blocks) {
            return Err(GenerateError::Unsupported("table formatting that is not its own"));
        }
    }
    Ok(())
}

/// `back`, the package written, reads back with `out`'s headers and footers: each section's, by kind, the same story
/// where `out`'s are (shared, or the section before's), each of the same tables.
fn stories_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let ((ours, a), (theirs, b)) = (shown(out), shown(back));
    let same = ours == theirs
        && out.stories.len() == back.stories.len()
        && a.iter().zip(&b).all(|(x, y)| out.stories.get(x).zip(back.stories.get(y)).is_some_and(|(x, y)| same_tables(x, y)));
    if !same {
        return Err(GenerateError::Unsupported("a header or footer that reads back otherwise"));
    }
    Ok(())
}

/// Each section's headers, then footers, by kind, as the story each shows in the order they are first shown, and the
/// stories in that order.
fn shown(doc: &Document) -> (Vec<Option<usize>>, Vec<HeaderFooterId>) {
    let mut order = Vec::new();
    let refs = doc.sections.iter().flat_map(|s| s.headers.iter().chain(&s.footers));
    let shown = refs
        .map(|r| {
            r.map(|id| match order.iter().position(|o| *o == id) {
                Some(k) => k,
                None => {
                    order.push(id);
                    order.len() - 1
                }
            })
        })
        .collect();
    (shown, order)
}

/// The definitions `back` read from the package written are `ours`, those written: every style (whether Word's read
/// order leaves it as it was, and its run defaults), the default styles, the document defaults, the latent styles,
/// the list definitions and lists, and the style links the paragraph styles' order decides, so text resolves as it
/// did. The styles' order in the part is the writer's (new ones after the part's own, by id), which nothing resolves
/// by but those links.
fn definitions_read_back(ours: Option<&Definitions>, back: Option<&Definitions>) -> Result<(), GenerateError> {
    let (Some(ours), Some(back)) = (ours, back) else { return Err(GenerateError::Write("the package reads back without its styles".into())) };
    let (a, b) = (ours.cascade(), back.cascade());
    let (x, y) = (&*a.styles, &*b.styles);
    let entry_same = |e: &crate::format::StyleEntry, f: &crate::format::StyleEntry| {
        *e.style == *f.style && e.origin == f.origin && e.frozen == f.frozen && e.word_run_defaults == f.word_run_defaults
    };
    let styles = x.styles.len() == y.styles.len() && x.styles.iter().all(|(id, e)| y.styles.get(id).is_some_and(|f| entry_same(e, f)));
    let sheet = (&x.default_paragraph, &x.default_table, &x.default_character, &x.default_numbering)
        == (&y.default_paragraph, &y.default_table, &y.default_character, &y.default_numbering)
        && x.defaults == y.defaults
        && x.latent == y.latent;
    if !styles || !sheet {
        return Err(GenerateError::Unsupported("styles that read back otherwise"));
    }
    if *a.lists != *b.lists || a.style_links != b.style_links {
        return Err(GenerateError::Unsupported("lists that read back otherwise"));
    }
    Ok(())
}

/// `back` holds the notes written in `out`: each note by its number, with its content's tables and its references,
/// note marks and separators where they were, in the body too; the separator stories written (those not written read
/// back as the writer's own); where endnotes go.
fn notes_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let same = |a: &[Block], b: &[Block]| same_tables(a, b) && marks(a, true) == marks(b, true);
    let notes = |a: &HashMap<i64, Vec<Block>>, b: &HashMap<i64, Vec<Block>>| {
        a.len() == b.len() && a.iter().all(|(id, x)| b.get(id).is_some_and(|y| same(x, y)))
    };
    let separators = out.separators.iter().all(|(k, x)| back.separators.get(k).is_some_and(|y| same(x, y)));
    let body = |d: &Document| d.sections.iter().map(|s| marks(&s.blocks, true)).collect::<Vec<_>>();
    if body(out) != body(back)
        || !notes(&out.footnotes, &back.footnotes)
        || !notes(&out.endnotes, &back.endnotes)
        || !separators
        || out.settings.endnotes_sect_end != back.settings.endnotes_sect_end
    {
        return Err(GenerateError::Unsupported("a note that reads back otherwise"));
    }
    Ok(())
}

/// `back` holds the comments written in `out`: each by its id, with its author (by name and identity), initials, dates,
/// paragraph and durable ids, thread and done state, and its body's tables; and their ranges and references where
/// they were, in the body and the notes.
fn comments_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let who = |d: &Document, c: &Comment| d.people.get(c.author).map(|p| (p.name.clone(), p.identity.clone()));
    let fields = |c: &Comment| (c.initials.clone(), c.date.clone(), c.date_utc.clone(), c.para_id, c.durable_id, c.parent, c.done);
    let same = |c: &Comment, b: &Comment| who(out, c) == who(back, b) && fields(c) == fields(b) && same_tables(&c.body, &b.body);
    let (a, b) = (&out.comments.by_id, &back.comments.by_id);
    let comments = a.len() == b.len() && a.iter().all(|(id, c)| b.get(id).is_some_and(|d| same(c, d)));
    let notes = |x: &HashMap<i64, Vec<Block>>, y: &HashMap<i64, Vec<Block>>| {
        x.iter().all(|(id, n)| y.get(id).is_some_and(|m| marks(n, false) == marks(m, false)))
    };
    let body = |d: &Document| d.sections.iter().map(|s| marks(&s.blocks, false)).collect::<Vec<_>>();
    if !comments || body(out) != body(back) || !notes(&out.footnotes, &back.footnotes) || !notes(&out.endnotes, &back.endnotes) {
        return Err(GenerateError::Unsupported("a comment that reads back otherwise"));
    }
    Ok(())
}

/// An inline a note or a comment is known by, without its formatting.
#[derive(Debug, PartialEq)]
enum Mark {
    /// A note's reference: its kind, number and whether a custom mark follows.
    Reference(NoteKind, i64, bool),
    /// A note's own number.
    Number(NoteKind, i64),
    /// A separator line: a continuation one, drawn across the column.
    Separator(bool, bool),
    /// A comment's range start or end, by the comment's id.
    Range(RangeKind, i64),
    /// A comment's reference, by its id.
    Comment(i64),
}

/// The marks of notes (`notes`) or of comments in `blocks`, their tables' cells' too, in order.
fn marks(blocks: &[Block], notes: bool) -> Vec<Mark> {
    fn walk(blocks: &[Block], notes: bool, out: &mut Vec<Mark>) {
        for b in blocks {
            match b {
                Block::Para(p) => out.extend(p.inlines.iter().filter_map(|i| match i {
                    Inline::NoteRef { kind, id, custom, .. } if notes => Some(Mark::Reference(*kind, *id, *custom)),
                    Inline::NoteMark(kind, id, _) if notes => Some(Mark::Number(*kind, *id)),
                    Inline::Separator { continuation, full, .. } if notes => Some(Mark::Separator(*continuation, *full)),
                    Inline::Range(r) if !notes && matches!(r.kind, RangeKind::CommentStart | RangeKind::CommentEnd) => {
                        Some(Mark::Range(r.kind, r.id))
                    }
                    Inline::CommentRef { id, .. } if !notes => Some(Mark::Comment(id.0)),
                    _ => None,
                })),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| walk(&c.blocks, notes, out)),
            }
        }
    }
    let mut out = Vec::new();
    walk(blocks, notes, &mut out);
    out
}

/// Whether the tables among `a` and `b` (as many blocks) lay out alike, their cells' tables too: every resolved field
/// but the identity of what they were read from, and of their paragraphs, whose formatting is checked as they are
/// written.
fn same_tables(a: &[Block], b: &[Block]) -> bool {
    let bare = |t: &Table| Table {
        origin: Origin::NONE,
        id: 0,
        rows: t
            .rows
            .iter()
            .map(|r| Row { origin: Origin::NONE, cells: r.cells.iter().map(|c| Cell { blocks: Vec::new(), ..c.clone() }).collect(), ..r.clone() })
            .collect(),
        ..t.clone()
    };
    a.len() == b.len()
        && a.iter().zip(b).all(|pair| match pair {
            (Block::Para(_), Block::Para(_)) => true,
            (Block::Table(x), Block::Table(y)) => {
                bare(x) == bare(y)
                    && x.rows.iter().zip(&y.rows).all(|(r, q)| r.cells.iter().zip(&q.cells).all(|(c, d)| same_tables(&c.blocks, &d.blocks)))
            }
            _ => false,
        })
}

/// The separator stories' keys in [`Document::separators`]: each notes kind's separator, continuation separator and
/// continuation notice.
const SEPARATORS: [&str; 6] = [
    "footnote:separator",
    "footnote:continuationSeparator",
    "footnote:continuationNotice",
    "endnote:separator",
    "endnote:continuationSeparator",
    "endnote:continuationNotice",
];

/// The document-wide state generating writes, or keeps as a new document has it: sections, the headers and footers
/// they show, and nothing else outside the body but its notes and comments, its settings, theme, page background and
/// custom XML parts.
fn covered(doc: &Document, res: &Definitions) -> Result<(), GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    if doc.sections.is_empty() {
        return fail("a document without sections");
    }
    let refs = |footer: bool| doc.sections.iter().flat_map(move |s| if footer { &s.footers } else { &s.headers }).flatten();
    if refs(false).chain(refs(true)).any(|id| !doc.stories.contains_key(id)) {
        return fail("a header or footer without its content");
    }
    if doc.stories.keys().any(|id| !refs(false).chain(refs(true)).any(|r| r == id)) {
        return fail("a header or footer no section shows");
    }
    if refs(false).any(|id| refs(true).any(|r| r == id)) {
        return fail("a header shown as a footer");
    }
    if doc.sections.iter().any(|s| s.change.is_some()) {
        return fail("a tracked change");
    }
    if doc.footnotes.keys().chain(doc.endnotes.keys()).any(|id| *id < 1) {
        return fail("a note numbered as a separator");
    }
    if doc.separators.keys().any(|k| !SEPARATORS.contains(&k.as_str())) {
        return fail("a note separator of another kind");
    }
    if doc.glossary.is_some() {
        return fail("a glossary");
    }
    if !doc.alt_chunks.is_empty() {
        return fail("imported content");
    }
    if !res.cascade().lists.pictures.is_empty() {
        return fail("a picture bullet");
    }
    // Options the reader knows only as being on, by no name
    if doc.settings.policy.other {
        return fail("a compatibility option");
    }
    if doc.settings.revision_view_raw.0.as_deref().is_some_and(|x| !bare_revision_view(x)) {
        return fail("an opening view kept as read");
    }
    if doc.settings.protection.as_ref().is_some_and(|p| p.raw.0.as_deref().is_some_and(|x| x != super::super::review::protection_xml(p, "w:"))) {
        return fail("document protection kept as read");
    }
    Ok(())
}

/// Whether a `w:revisionView` element as read holds only what the model holds: which markup shows, and the markup and
/// ink annotations shown.
fn bare_revision_view(raw: &str) -> bool {
    let name = raw.get(1..).unwrap_or("").split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("");
    let declared = match name.rsplit_once(':') {
        Some((p, _)) => format!(" xmlns:{p}=\"{}\"", crate::docx::xml::W),
        None => format!(" xmlns=\"{}\"", crate::docx::xml::W),
    };
    let wrapped = format!("<r{declared}>{raw}</r>");
    let Ok(dom) = roxmltree::Document::parse(&wrapped) else { return false };
    let mut els = dom.root_element().children().filter(roxmltree::Node::is_element);
    let typed = |a: &roxmltree::Attribute| match a.name() {
        "insDel" | "formatting" | "comments" => true,
        "markup" | "inkAnnotations" => crate::docx::xml::on_off_str(Some(a.value())),
        _ => false,
    };
    els.next().is_some_and(|e| !e.has_children() && e.attributes().all(|a| typed(&a))) && els.next().is_none()
}

/// `back`, the package written, reads back with `out`'s settings, field by field: the notes listed as the writer lists
/// the separator stories it writes, document protection by its settings (checked with the objects), the opening view
/// by the markup it shows; and the styles' rules, which follow from them.
fn settings_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    let super::super::model::Settings {
        policy,
        default_tab,
        compress_punctuation,
        even_and_odd,
        mirror_margins,
        gutter_at_top,
        default_table_style,
        no_form_shading,
        auto_format_override,
        style_lock_theme,
        style_lock_style_set,
        variables,
        decimal_symbol,
        list_separator,
        book_fold,
        strict_kinsoku,
        auto_hyphenation,
        hyphenation_zone,
        consecutive_hyphen_limit,
        do_not_hyphenate_caps,
        borders_do_not_surround_header,
        borders_do_not_surround_footer,
        track_revisions,
        do_not_track_moves,
        do_not_track_formatting,
        endnotes_sect_end,
        listed_notes: _,
        protection: _,
        revision_view_raw: _,
        revision_view,
        hides_page_boundaries,
        display_background_shape,
    } = &out.settings;
    let b = &back.settings;
    if *policy != b.policy {
        return fail("a compatibility mode or option that reads back otherwise");
    }
    let flags = [
        (*compress_punctuation, b.compress_punctuation),
        (*even_and_odd, b.even_and_odd),
        (*mirror_margins, b.mirror_margins),
        (*gutter_at_top, b.gutter_at_top),
        (*no_form_shading, b.no_form_shading),
        (*auto_format_override, b.auto_format_override),
        (*style_lock_theme, b.style_lock_theme),
        (*style_lock_style_set, b.style_lock_style_set),
        (*strict_kinsoku, b.strict_kinsoku),
        (*auto_hyphenation, b.auto_hyphenation),
        (*do_not_hyphenate_caps, b.do_not_hyphenate_caps),
        (*borders_do_not_surround_header, b.borders_do_not_surround_header),
        (*borders_do_not_surround_footer, b.borders_do_not_surround_footer),
        (*track_revisions, b.track_revisions),
        (*do_not_track_moves, b.do_not_track_moves),
        (*do_not_track_formatting, b.do_not_track_formatting),
        (*endnotes_sect_end, b.endnotes_sect_end),
        (*hides_page_boundaries, b.hides_page_boundaries),
        (*display_background_shape, b.display_background_shape),
    ];
    let values =
        (*default_tab, *hyphenation_zone, *consecutive_hyphen_limit, default_table_style, variables, *decimal_symbol, *list_separator, *book_fold)
            == (
                b.default_tab,
                b.hyphenation_zone,
                b.consecutive_hyphen_limit,
                &b.default_table_style,
                &b.variables,
                b.decimal_symbol,
                b.list_separator,
                b.book_fold,
            );
    if flags.iter().any(|(x, y)| x != y) || !values || *revision_view != b.revision_view {
        return fail("document settings that read back otherwise");
    }
    // Each separator story written is listed, by the number its kind is written with.
    let listing = |d: &Document| {
        let mut l: Vec<String> = ["footnote", "endnote"]
            .into_iter()
            .flat_map(|tag| {
                [(-1, "separator"), (0, "continuationSeparator"), (-2, "continuationNotice")]
                    .into_iter()
                    .filter(move |(_, t)| d.separators.contains_key(&format!("{tag}:{t}")))
                    .map(move |(id, _)| format!("{tag}:{id}"))
            })
            .collect();
        l.sort();
        l
    };
    let mut listed = b.listed_notes.clone();
    listed.sort();
    if listed != listing(out) {
        return fail("note separators listed otherwise");
    }
    let rules = |d: &Document| d.definitions.as_deref().map(|r| r.cascade().rules);
    if rules(out) != rules(back) {
        return fail("styles' rules that don't follow from the settings");
    }
    Ok(())
}

/// `back`, the package written, reads back with `out`'s theme: its colours, fills, lines, effects and background
/// fills, the colour map, and the theme fonts and colours the styles resolve with.
fn theme_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let fonts = |d: &Document| d.definitions.as_deref().map(|r| (r.cascade().theme.clone(), r.cascade().colours));
    if *out.theme != *back.theme || out.colour_map != back.colour_map || fonts(out) != fonts(back) {
        return Err(GenerateError::Unsupported("a theme that reads back otherwise"));
    }
    Ok(())
}

/// `back`, the package written, reads back with `out`'s page background: its colour, the theme colour it is, and its
/// fill (a picture's by its image).
fn background_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let fill = |d: &Document| match &d.page_fill {
        Some(crate::drawing::paint::Fill::Blip(b)) => {
            let bytes = b.image.and_then(|k| d.images.get(k)).map(<[u8]>::to_vec);
            (Some(crate::drawing::paint::Fill::Blip(crate::drawing::paint::BlipFill { image: None, ..b.clone() })), bytes)
        }
        f => (f.clone(), None),
    };
    if (out.page_colour, out.page_colour_theme) != (back.page_colour, back.page_colour_theme) || fill(out) != fill(back) {
        return Err(GenerateError::Unsupported("a page background that reads back otherwise"));
    }
    Ok(())
}

/// `back`, the package written, holds `out`'s custom XML parts, in order: each one's namespace, item id and XML.
fn data_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let parts = |d: &Document| d.data_parts.iter().map(|p| (p.namespace.clone(), p.item_id.clone(), p.xml.clone())).collect::<Vec<_>>();
    if parts(out) != parts(back) {
        return Err(GenerateError::Unsupported("a custom XML part that reads back otherwise"));
    }
    Ok(())
}

/// `p` unanchored (in `region` when it is in a cell), its style reference written as direct formatting, once its
/// formatting is known to follow from what is written.
fn paragraph(p: &Paragraph, res: &Definitions, cx: &Cx, region: Option<&TableRegion>) -> Result<Paragraph, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    let c = res.cascade();
    if p.style.num.is_some_and(|n| !c.lists.lists.contains_key(&n.list)) {
        return fail("a list without its definition");
    }
    if p.div.is_some() {
        return fail("an HTML division");
    }
    if p.style.change.is_some() {
        return fail("a tracked change");
    }
    let mut props = (**p.style.direct.get()).clone();
    if let Some(crate::format::ListChoice::In(id)) = props.list
        && !c.lists.lists.contains_key(&id)
    {
        return fail("a list without its definition");
    }
    if props.frame.is_some() || props.frame_locked.is_some() {
        return fail("a frame");
    }
    if props.style.is_none()
        && let Some(id) = p.style.style_id.as_deref().filter(|id| Some(*id) != c.styles.default_paragraph.as_deref())
    {
        props.style = Some(id.into());
    }
    let mark = p.mark.direct.props().and_then(|m| m.size);
    let again = crate::docx::para_xml::with(res, ParaDirect::typed(Rc::new(props)), mark, region);
    let mut style = (*p.style).clone();
    style.direct = again.style.direct.clone();
    if !style.layout_eq(&again.style) {
        return fail("paragraph formatting that is not its own");
    }
    let base = again.base.clone();
    let inlines = p
        .inlines
        .iter()
        .map(|i| match i {
            Inline::Text(t, r) => Ok(Inline::Text(t.clone(), run(r, res, &base, cx)?)),
            Inline::Tab(r) => Ok(Inline::Tab(run(r, res, &base, cx)?)),
            Inline::Break(k, r) => Ok(Inline::Break(*k, run(r, res, &base, cx)?)),
            Inline::NoteRef { kind, id, custom, run: r } => {
                Ok(Inline::NoteRef { kind: *kind, id: *id, custom: *custom, run: run(r, res, &base, cx)? })
            }
            Inline::NoteMark(kind, id, r) => Ok(Inline::NoteMark(*kind, *id, run(r, res, &base, cx)?)),
            Inline::Range(m) if matches!(m.kind, RangeKind::CommentStart | RangeKind::CommentEnd) => Ok(i.clone()),
            Inline::CommentRef { id, run: r } => Ok(Inline::CommentRef { id: *id, run: run(r, res, &base, cx)? }),
            Inline::Separator { continuation, full, run: r } => {
                Ok(Inline::Separator { continuation: *continuation, full: *full, run: run(r, res, &base, cx)? })
            }
            Inline::Picture(pic, r) => Ok(Inline::Picture(picture(pic)?, run(r, res, &base, cx)?)),
            Inline::Float(f, r) => Ok(Inline::Float(Box::new(float(f, res, cx)?), run(r, res, &base, cx)?)),
            Inline::Range(r) if r.bookmark().is_some() || r.permission().is_some() => Ok(Inline::Range(range(r))),
            Inline::ControlStart(_) | Inline::ControlEnd(_) => Ok(i.clone()),
            Inline::Sym { ch, font, run: r, control: Some(c) } => {
                Ok(Inline::Sym { ch: *ch, font: font.clone(), run: run(r, res, &base, cx)?, control: Some(*c) })
            }
            other => Err(GenerateError::Unsupported(unsupported(other))),
        })
        .collect::<Result<_, _>>()?;
    Ok(Paragraph {
        style: Rc::new(again.style),
        mark: run(&p.mark, res, &base, cx)?,
        list: p.list.clone(),
        inlines,
        origin: Origin::NONE,
        id: p.id,
        controls: p.controls.clone(),
        div: None,
    })
}

/// `r` with its authored properties written where `cx` describes, once its formatting is known to follow from them
/// over `base`.
fn run(r: &Run, res: &Definitions, base: &crate::format::CharProps, cx: &Cx) -> Result<Run, GenerateError> {
    if !r.rev.is_empty() {
        return Err(GenerateError::Unsupported("a tracked change"));
    }
    if !run_xml::resolve(res, base, r.direct.clone(), r.toc).layout_eq(r) {
        return Err(GenerateError::Unsupported("character formatting that is not its own"));
    }
    Ok(match r.direct.moved_to(cx) {
        Some(direct) => Rc::new(RunStyle { direct, ..(**r).clone() }),
        None => r.clone(),
    })
}

/// What an inline generating does not cover is.
fn unsupported(i: &Inline) -> &'static str {
    match i {
        Inline::Text(..) | Inline::Tab(_) | Inline::Break(..) => "text",
        Inline::PTab(..) => "an absolute tab",
        Inline::Sym { .. } => "a symbol",
        Inline::Picture(..) => "a picture",
        Inline::Float(..) => "a floating object",
        Inline::NoteRef { .. } | Inline::NoteMark(..) | Inline::Separator { .. } => "a note",
        Inline::FieldBegin { .. } | Inline::FieldSep { .. } | Inline::FieldEnd { .. } => "a field",
        Inline::Range(r) if r.bookmark().is_some() => "a bookmark",
        Inline::Range(r) if r.permission().is_some() => "content kept as read",
        Inline::Range(r) if matches!(r.kind, RangeKind::CommentStart | RangeKind::CommentEnd) => "a comment",
        Inline::Range(_) => "a tracked move",
        Inline::CommentRef { .. } => "a comment",
        Inline::ControlStart(_) | Inline::ControlEnd(_) => "a content control",
        Inline::Ruby(..) => "ruby text",
        Inline::DateBlock(..) => "a date",
        Inline::FieldEdge { .. } | Inline::Foreign(_) => "content kept as read",
    }
}

/// `p` unanchored, a picture: its image, size, alternative text and drawing, written as a new picture's.
fn picture(p: &Picture) -> Result<Picture, GenerateError> {
    if p.text.is_some() {
        return Err(GenerateError::Unsupported("a shape"));
    }
    Ok(Picture { shape: Some(Box::new(drawn(p.shape.as_deref(), p.image, p.w, p.h, &p.alt)?)), origin: Origin::NONE, ..p.clone() })
}

/// `f` unanchored, a floating picture: its image, size, place, wrap and drawing, written as a new float's; or a
/// floating picture control's box, its story unanchored as the body is ([`picture_boxes`] checks it is one).
fn float(f: &Float, res: &Definitions, cx: &Cx) -> Result<Float, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    if !f.parts.is_empty() || super::super::watermark::of(f).is_some() {
        return fail("a floating object");
    }
    if f.vml {
        return fail("a VML picture");
    }
    // Its drawing's frame is its box as written: a quarter-turned one's turned back.
    let (w, h) = if f.rot_swap { (f.h, f.w) } else { (f.w, f.h) };
    if let Some(tb) = &f.text_box {
        let shape = match f.shape.as_deref() {
            Some(s) if s.sp().is_none() => return fail("a floating object"),
            Some(s) => {
                let mut s = Shape { spans: Origin::NONE, ..s.clone() };
                s.xfrm.ext = [w, h].map(crate::drawing::units::Emu::from_pt);
                Some(Box::new(s))
            }
            None => return fail("a floating picture control without its drawing"),
        };
        let text_box = Some(super::super::model::TextBox { blocks: blocks(&tb.blocks, res, cx, None)?, ..tb.clone() });
        return Ok(Float { text_box, shape, origin: Origin::NONE, ..f.clone() });
    }
    if f.image.is_none() {
        return fail("a floating object");
    }
    Ok(Float { shape: Some(Box::new(drawn(f.shape.as_deref(), f.image, w, h, &f.alt)?)), origin: Origin::NONE, ..f.clone() })
}

/// Whether every float with a story among `blocks` is a picture control's box, as [`float`] covers them.
fn picture_boxes(blocks: &[Block], controls: &HashMap<ControlId, Control>) -> Result<(), GenerateError> {
    let mut paras = Vec::new();
    super::all_paras(blocks, &mut paras);
    let boxed = paras
        .iter()
        .flat_map(|p| &p.inlines)
        .any(|i| matches!(i, Inline::Float(f, _) if f.text_box.is_some() && f.picture_control(controls).is_none()));
    if boxed { Err(GenerateError::Unsupported("a floating object")) } else { Ok(()) }
}

/// The paragraphs of `blocks`, those in tables too, each followed by those of its floats' stories.
fn paras_and_boxes<'b>(blocks: &'b [Block], out: &mut Vec<&'b Paragraph>) {
    let mut paras = Vec::new();
    super::all_paras(blocks, &mut paras);
    for p in paras {
        out.push(p);
        for i in &p.inlines {
            if let Inline::Float(f, _) = i
                && let Some(tb) = &f.text_box
            {
                paras_and_boxes(&tb.blocks, out);
            }
        }
    }
}

/// A picture's drawing `s` showing `image` unanchored: its picture shape (crop, adjustments, outline, effects, frame)
/// with nothing kept as read, `w` by `h` points and described by `alt`, as the drawing around it is written.
fn drawn(s: Option<&Shape>, image: Option<ResourceId>, w: f64, h: f64, alt: &Rc<str>) -> Result<Shape, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    let Some(s) = s else { return fail(if image.is_some() { "a VML picture" } else { "a shape" }) };
    let Some(pic) = s.pic().filter(|q| q.blip.image.is_some() && q.blip.image == image) else { return fail("a shape") };
    if pic.kept_3d {
        return fail("a picture's 3-D effects");
    }
    if s.nv.decorative {
        return fail("a decorative picture");
    }
    let mut s = Shape { spans: Origin::NONE, ..s.clone() };
    s.xfrm.ext = [w, h].map(crate::drawing::units::Emu::from_pt);
    s.nv.descr = alt.clone();
    Ok(s)
}

/// `r` unanchored, a bookmark's or an editing permission's marker: a permission's settings written from their typed
/// value.
fn range(r: &RangeMark) -> RangeMark {
    let permission =
        r.permission.as_ref().map(|p| if p.origin.is_some() { Rc::new(Permission { origin: Origin::NONE, ..(**p).clone() }) } else { p.clone() });
    RangeMark { permission, ..r.clone() }
}

/// The objects in `back`, the package written, are `out`'s, paragraph by paragraph in every story: its pictures (their
/// images too), bookmarks and editing permissions; and its document protection.
fn objects_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let (x, y) = (&out.settings.protection, &back.settings.protection);
    if !(x.is_none() && y.is_none() || x.as_ref().zip(y.as_ref()).is_some_and(|(x, y)| x.same(y))) {
        return Err(GenerateError::Unsupported("document protection that reads back otherwise"));
    }
    let fail = Err(GenerateError::Unsupported("objects that read back otherwise"));
    let (mut a, mut b) = (Vec::new(), Vec::new());
    every_story(out).into_iter().for_each(|s| paras_and_boxes(s, &mut a));
    every_story(back).into_iter().for_each(|s| paras_and_boxes(s, &mut b));
    if a.len() != b.len() {
        return fail;
    }
    let ours = |i: &&Inline| match i {
        Inline::Picture(..) | Inline::Float(..) => true,
        Inline::Range(r) => r.bookmark().is_some() || r.permission().is_some(),
        _ => false,
    };
    let objects = |p: &Paragraph| -> Vec<Inline> { p.inlines.iter().filter(ours).cloned().collect() };
    for (p, q) in a.iter().zip(&b) {
        let (x, y) = (objects(p), objects(q));
        let same = x.len() == y.len()
            && x.iter().zip(&y).all(|pair| match pair {
                (Inline::Picture(s, _), Inline::Picture(t, _)) => image(out, s.image) == image(back, t.image) && bare_picture(s) == bare_picture(t),
                // A box reads back with its story's picture as its image.
                (Inline::Float(s, _), Inline::Float(t, _)) => {
                    (s.text_box.is_some() || image(out, s.image) == image(back, t.image)) && bare_float(s) == bare_float(t)
                }
                (Inline::Range(s), Inline::Range(t)) => s == t,
                _ => false,
            });
        if !same {
            return fail;
        }
    }
    Ok(())
}

/// Every story's blocks in `d`: its sections', its headers and footers in the order they are first shown, its notes
/// and comments by id.
fn every_story(d: &Document) -> Vec<&[Block]> {
    let mut out: Vec<&[Block]> = d.sections.iter().map(|s| s.blocks.as_slice()).collect();
    out.extend(shown(d).1.iter().filter_map(|id| d.stories.get(id)).map(Vec::as_slice));
    for notes in [&d.footnotes, &d.endnotes] {
        let mut ids: Vec<_> = notes.keys().collect();
        ids.sort();
        out.extend(ids.into_iter().map(|k| notes[k].as_slice()));
    }
    out.extend(d.comments.by_id.values().map(|c| c.body.as_slice()));
    out
}

/// The image `k` names in `d`.
fn image(d: &Document, k: Option<ResourceId>) -> Option<Option<&[u8]>> {
    k.map(|k| d.images.get(k))
}

/// A picture but its image's id and the drawing id it is given.
fn bare_picture(p: &Picture) -> Picture {
    Picture { image: None, shape: p.shape.as_deref().map(|s| Box::new(bare_shape(s))), ..p.clone() }
}

/// A float but its identity, its image's id and the drawing id it is given, its place in document order (which
/// reading gives it), an offset its alignment places it without, and its story's content (compared as the body's).
fn bare_float(f: &Float) -> Float {
    let off = |align: bool, v: f64| if align { 0.0 } else { v };
    Float {
        id: 0,
        image: None,
        order: 0,
        h_offset: off(f.h_align.is_some(), f.h_offset),
        v_offset: off(f.v_align.is_some(), f.v_offset),
        shape: f.shape.as_deref().map(|s| Box::new(bare_shape(s))),
        text_box: f.text_box.as_ref().map(|tb| super::super::model::TextBox { blocks: Vec::new(), ..tb.clone() }),
        ..f.clone()
    }
}

/// A picture's drawing but its image's id and the drawing id it is given.
fn bare_shape(s: &Shape) -> Shape {
    let mut s = s.clone();
    s.nv.id = 0;
    if let crate::drawing::ShapeKind::Pic(p) = &mut s.kind {
        p.blip.image = None;
    }
    s
}

/// `doc`'s content controls unanchored, each written from its typed properties: its kind and the kind's settings, tag,
/// title, lock, placeholder, data binding, appearance, colour, contents' formatting and number. A picture control
/// whose picture was filled since reading no longer shows its placeholder; a checkbox's states are in its face's font
/// where it names none, and it is checked as its face shows, as it is written.
fn controls(doc: &Document, cx: &Cx) -> Result<HashMap<ControlId, Control>, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    let filled: Vec<ControlId> = doc.picture_controls().into_iter().filter(|(k, _)| doc.filled.contains(k)).map(|(_, c)| c).collect();
    let mut paras = Vec::new();
    every_story(doc).into_iter().for_each(|s| super::all_paras(s, &mut paras));
    let faces: HashMap<ControlId, (char, &str)> = paras
        .iter()
        .flat_map(|p| &p.inlines)
        .filter_map(|i| match i {
            Inline::Sym { ch, font, control: Some(c), .. } => Some((*c, (*ch, font.as_str()))),
            _ => None,
        })
        .collect();
    let colours = super::colours_of(doc);
    let mut out = HashMap::with_capacity(doc.controls.len());
    for (&id, c) in &doc.controls {
        let mut p = c.props.clone();
        match (&p.kind, &p.kept) {
            (ControlKind::Other, None) => return fail("a custom XML element"),
            (ControlKind::Other, Some(KeptKind::Citation | KeptKind::Bibliography | KeptKind::Equation)) => {
                return fail("a content control kept as read");
            }
            _ => {}
        }
        // The settings the writer keeps as read: those it writes from their typed value aside, none.
        const TYPED: [&str; 7] = ["rPr", "id", "placeholder", "temporary", "dataBinding", "appearance", "color"];
        if p.rest.iter().any(|(n, _)| !TYPED.contains(&n.as_str())) {
            return fail("a content control property kept as read");
        }
        p.rest.clear();
        // The kind's element as read, while it is the one its typed settings write.
        if let Some(k) = p.kind_xml.take() {
            let typed = super::control_open(cx, id, &Control::new(ControlProps { kind_xml: None, ..p.clone() }));
            if k.kind != p.kind || !typed.contains(&k.xml) {
                return fail("a content control's kind kept as read");
            }
        }
        if let Some(r) = &p.run {
            if r.props.foreign.is_some() {
                return fail("a content control's formatting kept as read");
            }
            let xml = crate::docx::char_props::serialize(&r.props, &Default::default(), &colours, cx);
            p.run = Some(ControlRun { props: r.props.clone(), xml: xml.into() });
        }
        if filled.contains(&id) {
            p.showing_placeholder = false;
        }
        if let (ControlKind::Checkbox { checked, checked_font, unchecked_font, value, .. }, Some((face, font))) = (&mut p.kind, faces.get(&id)) {
            for f in [checked_font, unchecked_font] {
                f.get_or_insert_with(|| font.to_string());
            }
            value.get_or_insert(face == checked);
        }
        out.insert(id, Control::new(p));
    }
    Ok(out)
}

/// The content controls of `blocks` in document order, at each place one starts, ends or holds: a table's, its rows'
/// and cells', a paragraph's, those its inlines start, end or are the face of, and those in its floats' stories.
fn control_places(blocks: &[Block], out: &mut Vec<ControlId>) {
    for b in blocks {
        match b {
            Block::Para(p) => {
                out.extend(&p.controls);
                for i in &p.inlines {
                    match i {
                        Inline::ControlStart(c) | Inline::ControlEnd(c) | Inline::Sym { control: Some(c), .. } => out.push(*c),
                        Inline::Float(f, _) => f.text_box.iter().for_each(|tb| control_places(&tb.blocks, out)),
                        _ => {}
                    }
                }
            }
            Block::Table(t) => {
                out.extend(&t.controls);
                for r in &t.rows {
                    out.extend(&r.controls);
                    for c in &r.cells {
                        out.extend(&c.controls);
                        control_places(&c.blocks, out);
                    }
                }
            }
        }
    }
}

/// The content controls in `back`, the package written, are `out`'s, at the same places in every story: one for one, with the same
/// typed properties (the number one is given when it had none aside).
fn controls_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    every_story(out).into_iter().for_each(|s| control_places(s, &mut a));
    every_story(back).into_iter().for_each(|s| control_places(s, &mut b));
    let mut to: HashMap<ControlId, ControlId> = HashMap::new();
    let mut from: HashMap<ControlId, ControlId> = HashMap::new();
    let same = a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| *to.entry(*x).or_insert(*y) == *y && *from.entry(*y).or_insert(*x) == *x)
        && to.iter().all(|(x, y)| match (out.controls.get(x), back.controls.get(y)) {
            (Some(c), Some(d)) => bare_control(&c.props, c.props.id.is_none()) == bare_control(&d.props, c.props.id.is_none()),
            _ => false,
        });
    if !same {
        return Err(GenerateError::Unsupported("content controls that read back otherwise"));
    }
    Ok(())
}

/// A control's typed properties: what it keeps as read, and its number when `numbered` (the writer gives one), aside.
fn bare_control(p: &ControlProps, numbered: bool) -> ControlProps {
    ControlProps {
        kind_xml: None,
        rest: Vec::new(),
        id: if numbered { None } else { p.id },
        run: p.run.as_ref().map(|r| ControlRun { props: r.props.clone(), xml: "".into() }),
        ..p.clone()
    }
}
