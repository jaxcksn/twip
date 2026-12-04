//! A package from the model alone: the writer against a new document's package, every node unanchored

use crate::docx::char_props::RunXml;
use crate::docx::definitions::Definitions;
use crate::docx::definitions::DefinitionsXml;
use crate::docx::diagnostics::WarningCode;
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
    Block, BuildingBlock, Cell, Columns, Control, ControlId, ControlKind, ControlProps, ControlRun, DataPart, Document, Float, Foreign, FormField,
    Glossary, HeaderFooterId, Inline, JoinedPart, NoteKind, Origin, ParaStyle, Paragraph, PartState, Picture, ResourceId, Row, Ruby, Run, RunStyle,
    Section, SectionPage, Table, VMerge,
};
use super::super::para_props::ParaDirect;
use super::super::review::run_in;
use super::super::review::{
    CellMarkKind, Comment, Comments, FormatChange, MarkKind, MarkupView, ParaChange, Permission, PreviousDirect, PreviousProps, RangeKind, RangeMark,
    RevisionMark, RowRevisions, RunRevisions, SectionChange, TableChange,
};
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
/// breaks (those hidden marks joined as the paragraphs they were read as), their character and paragraph formatting
/// and paragraph style, in the lists the document defines, tables of
/// them (their table style, table, row and cell properties), in sections of their page setup (each written as an edit of
/// the new document's section's page) and the settings the model keeps for them (a paper tray, right-to-left order)
/// with the headers and footers they show, of the same content, each written as a
/// new part (one shown as a header and a footer as two); footnotes and endnotes of the same content (their references,
/// numbers, those numbered as separators after the others, note properties and separator stories, those reading made
/// as Word's built-in ones left for reading to make again); comments (their ranges and references, authors, dates,
/// threads, done state, bodies and extensible data); pictures, inline and floating, with their images, and shapes,
/// with what their drawings keep as read (a text warp, effects and 3-D not drawn, a graphic's data); bookmarks,
/// editable ranges and the document's protection (its element as read while it holds its settings); content controls
/// (custom XML elements among them, with the markup they keep); tracked
/// changes (insertions, deletions and moves of text, paragraph marks, rows and cells, merges, and changes of
/// character, paragraph, list numbering, section, table, grid, row and cell properties, with their authors, dates and
/// earlier properties); HTML divisions (those paragraphs and rows are in, and the divisions themselves) and frames (in
/// the flow, and those reading makes floats, as their paragraphs); fields (simple and complex: their codes, results, lock, dirty state, form field data and
/// formatting, those across paragraphs by their edges), symbols, absolute tabs, date blocks, rubies and foreign
/// content (an equation, with the namespaces it uses); the styles, document defaults, latent styles, list definitions
/// and lists, each written from its definition; the settings (compatibility mode and options among them, those no
/// field names as read, and the opening view), the theme and its colour map, the font table, the page background, the
/// custom XML parts, the glossary (its building blocks, with styles and lists of its own and the section settings they
/// hold) and imported content (`w:altChunk`, as parts of its own). Anything else is an error that names it; nothing is
/// left out but foreign content, section settings and what drawings keep (a chart's or a diagram's data) that name
/// something in the package they were read from, and the building blocks reading left out; a header or footer whose
/// part didn't load is written empty ([`generate_reporting`] reports them).
pub fn generate(doc: &Document) -> Result<Vec<u8>, GenerateError> {
    generate_reporting(doc).map(|(bytes, _)| bytes)
}

/// [`generate`], with what it leaves out reported: foreign content, section settings and what drawings keep that name
/// something in the package they were read from (a relationship, a package-scoped id), which means nothing in the new one, each as an
/// [`WarningCode::UnsupportedElement`] warning naming its element, as pasting it into another document leaves it out;
/// the building blocks reading left out, and each header or footer whose part didn't load, written empty, so too.
pub fn generate_reporting(doc: &Document) -> Result<(Vec<u8>, Vec<(WarningCode, String)>), GenerateError> {
    generate_at(doc, 0)
}

/// [`generate_reporting`] of `doc`, imported `depth` documents down.
fn generate_at(doc: &Document, depth: usize) -> Result<(Vec<u8>, Vec<(WarningCode, String)>), GenerateError> {
    let (blank, blank_session) = super::super::read_editable(&super::super::blank::blank_docx()).map_err(GenerateError::Write)?;
    let (Some(src), Some(new_res)) = (blank_session.source, blank.definitions.as_deref()) else {
        return Err(GenerateError::Write("the blank package reads without its source".into()));
    };
    let res = doc.definitions.as_deref().ok_or(GenerateError::Unsupported("a document without styles"))?;
    covered(doc, res)?;
    let cx = Cx::of(&src);
    let controls = controls(doc, &cx)?;
    let sections = doc.sections.iter().map(|s| page(s, &blank.sections[0], blocks(&s.blocks, res, &cx, None)?)).collect::<Result<Vec<_>, _>>()?;
    let (footnotes, endnotes, separators) =
        (stories(&doc.footnotes, res, &cx)?, stories(&doc.endnotes, res, &cx)?, stories(&own_separators(doc, res), res, &cx)?);
    let story_cx = Cx::of_xml(&format!("<w:hdr {}/>", super::STORY_NS));
    let mut headers_footers: std::collections::BTreeMap<_, _> =
        doc.stories.iter().map(|(id, b)| Ok((*id, blocks(b, res, &story_cx, None)?))).collect::<Result<_, GenerateError>>()?;
    // A header or footer part that didn't load: an empty story, which takes its place as it did ([`dropped`] reports it)
    for (_, _, id) in unloaded(doc) {
        headers_footers.insert(id, blocks(&[Block::Para(empty_paragraph(res))], res, &story_cx, None)?);
    }
    let comments = comments(doc, res, &cx)?;
    let glossary = glossary(doc, res, &cx)?;
    let mut res = res.clone();
    picture_bullets(&mut res)?;
    // Application defaults: empty written ones.
    if res.typed().styles.defaults.is_none() {
        let empty = super::super::style_xml::DefaultsDef::typed(Rc::default());
        res.set_defaults(empty).map_err(|_| GenerateError::Write("the defaults don't read".into()))?;
    }
    let new = new_res.typed();
    let res = res.unanchored(new.styles.root().into(), new.numbering.root().to_string());
    let edited = |s: &Section| {
        s.read_page().is_some_and(|was| !super::super::page_borders::same_page(was, &s.page()))
            || (s.line_grid, s.char_grid, s.rtl_gutter) != (blank.sections[0].line_grid, blank.sections[0].char_grid, blank.sections[0].rtl_gutter)
            || s.change.is_some()
            || !s.kept.is_empty()
    };
    let edited_sections = sections.iter().enumerate().filter(|(_, s)| edited(s)).map(|(k, _)| k).collect();
    // Every section but the last made before the new document's one
    let mut section_sources = vec![0; sections.len()];
    section_sources[sections.len() - 1] = 1;
    // The separator stories are listed as the writer lists those it writes.
    let mut settings = doc.settings.clone();
    settings.listed_notes = Vec::new();
    // The compatibility options no field names, declaring the namespaces they use, but those naming something in the
    // package it was read from ([`dropped`] reports them)
    settings.policy.other = settings.policy.other.iter().filter(|f| !f.package_bound).map(foreign).collect();
    let data_parts = doc.data_parts.iter().map(|p| DataPart { src: None, changed: true, ..p.clone() }).collect();
    let mut out = Document {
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
        glossary,
        font_descriptions: doc.font_descriptions.clone(),
        review_ids: doc.review_ids.clone(),
        ..Default::default()
    };
    let copied = apart(&mut out);
    renumbered(&mut out);
    let session = Session { source: Some(src), edited_sections, section_sources, ..Default::default() };
    // Imported content in its placeholders' places, as parts of its own, a copied story's placeholders too
    let (mut chunks, mut warnings) = imported(doc, depth)?;
    let twins: Vec<Chunk> =
        copied.iter().filter_map(|(was, now)| chunks.iter().find(|c| c.para == *was).map(|c| Chunk { para: *now, ..c.clone() })).collect();
    chunks.extend(twins);
    // Joined paragraphs as the paragraphs they were read as
    let apart = written_apart(&out);
    let written = apart.as_ref().unwrap_or(&out);
    let bytes = if chunks.is_empty() {
        super::save(written, &session).map_err(GenerateError::Write)?
    } else {
        let mut marked = written.clone();
        mark_chunks(&mut marked, &chunks)?;
        chunked(&super::save(&marked, &session).map_err(GenerateError::Write)?, &chunks)?
    };
    let (back, _) = super::super::read_editable(&bytes).map_err(GenerateError::Write)?;
    reads_back(&out, &back)?;
    stories_read_back(&out, &back)?;
    definitions_read_back(out.definitions.as_deref(), back.definitions.as_deref())?;
    bullets_read_back(&out, &back)?;
    notes_read_back(&out, &back)?;
    comments_read_back(&out, &back)?;
    objects_read_back(&out, &back)?;
    controls_read_back(&out, &back)?;
    settings_read_back(&out, &back)?;
    theme_read_back(&out, &back)?;
    if out.font_descriptions != back.font_descriptions {
        return Err(GenerateError::Unsupported("a font table that reads back otherwise"));
    }
    background_read_back(&out, &back)?;
    data_read_back(&out, &back)?;
    revisions_read_back(&out, &back)?;
    fields_read_back(&out, &back)?;
    paragraphs_read_back(&out, &back)?;
    joins_read_back(&out, &back)?;
    sections_read_back(&out, &back)?;
    glossary_read_back(&out, &back)?;
    chunks_read_back(&out, &chunks, &back)?;
    warnings.extend(dropped(doc)?);
    Ok((bytes, warnings))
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

/// `doc`'s separator stories but those reading made as Word's built-in ones (the package listed none of their type),
/// which reading the package written makes again: each one Word's line, its formatting not its own.
fn own_separators(doc: &Document, res: &Definitions) -> HashMap<String, Vec<Block>> {
    use super::super::model::NoteSeparator;
    let made = |key: &str, blocks: &[Block]| {
        let built = [NoteKind::Foot, NoteKind::End]
            .into_iter()
            .flat_map(|k| [NoteSeparator::Separator, NoteSeparator::Continuation].map(|s| (k, s)))
            .find(|(k, s)| s.key(*k) == key)
            .and_then(|(k, s)| doc.built_in_separator(k, s));
        let (Some([Block::Para(b)]), [Block::Para(p)]) = (built.as_deref(), blocks) else { return false };
        let line = |p: &Paragraph| match p.inlines.as_slice() {
            [Inline::Separator { continuation, full, run }] => Some((*continuation, *full, run.clone())),
            _ => None,
        };
        let own = crate::docx::para_xml::with(res, p.style.direct.clone(), None, None).style.layout_eq(&p.style);
        let same_line = line(p).zip(line(b)).is_some_and(|(x, y)| (x.0, x.1) == (y.0, y.1) && x.2.layout_eq(&y.2));
        !own && same_line && p.style.layout_eq(&b.style) && p.mark.layout_eq(&b.mark)
    };
    doc.separators.iter().filter(|(k, b)| !made(k, b)).map(|(k, b)| (k.clone(), b.clone())).collect()
}

/// `doc`'s comments unanchored: each one's body as the body's content, its initials as they are written (its own, else
/// its author's), its extensible data as read (which the writer writes with its durable id and UTC date) declaring
/// the namespaces it uses.
fn comments(doc: &Document, res: &Definitions, cx: &Cx) -> Result<Comments, GenerateError> {
    let mut out = doc.comments.clone();
    for c in out.by_id.values_mut() {
        c.body = blocks(&c.body, res, cx, None)?;
        c.initials = c.initials.clone().or_else(|| doc.people.get(c.author).and_then(|p| p.initials.clone()));
        c.extensible = c.extensible.as_ref().map(foreign);
    }
    Ok(out)
}

/// `t` unanchored: its table style reference among its own properties, which the writer writes, as it does a new
/// table's, from its resolved properties; its rows' properties, exceptions and cells' properties as their typed
/// properties write them; its cells' content in their table style regions.
fn table(t: &Table, res: &Definitions, cx: &Cx) -> Result<Table, GenerateError> {
    let mut own = (**t.direct.get()).clone();
    if own.style.is_none() {
        own.style = t.style_id.as_deref().map(Into::into);
    }
    let change = t.change.as_deref().map(earlier_table);
    let mut out = Table { origin: Origin::NONE, direct: TableDirect::typed(Rc::new(own)), change, ..t.clone() };
    for (ri, row) in out.rows.iter_mut().enumerate() {
        let rev = RowRevisions {
            change: row.rev.change.as_deref().map(earlier_table),
            ex_change: row.rev.ex_change.as_deref().map(earlier_table),
            ..row.rev.clone()
        };
        *row = Row {
            origin: Origin::NONE,
            direct: RowDirect::typed(row.direct.get().clone()),
            exceptions: ExceptionsDirect::typed(row.exceptions.get().clone()),
            rev,
            ..row.clone()
        };
        for (ci, cell) in row.cells.iter_mut().enumerate() {
            cell.rev.change = cell.rev.change.as_deref().map(earlier_table);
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

/// A tracked change of a table's, a row's exceptions', a row's or a cell's properties, its earlier properties typed: a
/// table's with its table style reference among them, a cell's with its width, as the table's and cell's own are
/// written.
fn earlier_table(c: &TableChange) -> Rc<TableChange> {
    let previous_direct = match &c.previous_direct {
        PreviousDirect::Table(d) => {
            let mut own = (**d.get()).clone();
            if let (None, Some(PreviousProps::Table { style_id: Some(id), .. })) = (&own.style, &c.previous) {
                own.style = Some(id.as_str().into());
            }
            PreviousDirect::Table(TableDirect::typed(Rc::new(own)))
        }
        PreviousDirect::Exceptions(d) => PreviousDirect::Exceptions(ExceptionsDirect::typed(d.get().clone())),
        PreviousDirect::Row(d) => PreviousDirect::Row(RowDirect::typed(d.get().clone())),
        PreviousDirect::Cell(d) => {
            let mut own = (**d.get()).clone();
            if let (None, Some(PreviousProps::Cell { width: Some(w), .. })) = (&own.width, &c.previous) {
                own.width = Some(*w);
            }
            PreviousDirect::Cell(CellDirect::typed(Rc::new(own)))
        }
    };
    Rc::new(TableChange { previous_direct, ..c.clone() })
}

/// `s`'s page setup, headers and footers, the settings it keeps (but those naming something in the package it was read
/// from, which [`dropped`] reports) and `blocks` on the new document's section `blank`: written as an edit of its page;
/// its tracked change with its earlier page, line grid, gutter and settings kept, written from them as its own are.
fn page(s: &Section, blank: &Section, blocks: Vec<Block>) -> Result<Section, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    // A `w:docGrid` holds its pitch in whole twentieths of a point.
    let off_grid = |g: Option<i32>| g.is_some_and(|g| super::line_grid_of(super::line_pitch(g)) != g);
    if off_grid(s.line_grid) || s.change.as_deref().is_some_and(|c| off_grid(c.previous_grid.0)) {
        return fail("a line grid");
    }
    // Art borders name their pictures by relationship: the model holds no image for them, so they are left out.
    let typed = |d: &super::super::page_borders::PageBordersDirect| {
        let b = d.get().clone().map(|b| match b.foreign.as_deref() {
            Some(f) if drawn_borders(f) => Rc::new(crate::format::PageBorderProps { foreign: unpictured(f).map(Rc::new), ..(*b).clone() }),
            _ => b,
        });
        super::super::page_borders::PageBordersDirect::typed(b)
    };
    let borders = typed(&s.page_borders_direct);
    let kept = |k: &[Foreign]| -> Rc<[Foreign]> { k.iter().filter(|f| !f.package_bound).map(foreign).collect() };
    let change = s.change.as_deref().map(|c| {
        let page = typed(&c.previous.page_borders_direct);
        let previous = super::super::SectionPage { page_borders_direct: page, ..c.previous.clone() };
        Rc::new(SectionChange { previous, previous_kept: kept(&c.previous_kept), ..c.clone() })
    });
    Ok(Section {
        blocks,
        page_borders_direct: borders,
        kept: kept(&s.kept),
        change,
        origin: Origin::new(crate::docx::origin::SectionSrc { page: blank.page(), change: None }),
        ..s.clone()
    })
}

/// Whether foreign content `c` names something in its package by relationship.
fn names_relationship(c: &crate::format::ForeignChild) -> bool {
    let r = crate::docx::xml::R;
    c.bindings.iter().any(|(_, u)| &**u == r)
        || super::super::prop_xml::reread(c, |x| {
            x.descendants()
                .filter(|d| d.is_element())
                .any(|d| d.tag_name().namespace() == Some(r) || d.attributes().any(|a| a.namespace() == Some(r)))
        })
        .unwrap_or(true)
}

/// Whether page borders' foreign content `f` draws them with pictures, named by relationship.
fn drawn_borders(f: &crate::format::ForeignProps) -> bool {
    f.attributes.iter().any(|a| &*a.name.ns == crate::docx::xml::R) || f.children.iter().chain(&f.kept).any(names_relationship)
}

/// Page borders' foreign content `f` without the pictures it names by relationship: their attributes and the elements
/// naming them; `None` when nothing else is left.
fn unpictured(f: &crate::format::ForeignProps) -> Option<crate::format::ForeignProps> {
    let mut f = f.clone();
    f.attributes.retain(|a| &*a.name.ns != crate::docx::xml::R);
    f.children.retain(|c| !names_relationship(c));
    f.kept.retain(|c| !names_relationship(c));
    (!f.attributes.is_empty() || !f.children.is_empty() || !f.kept.is_empty()).then_some(f)
}

/// The page borders' pictures generating `doc` leaves out, each as a warning: they name pictures in the package it was
/// read from that the model holds nothing for.
fn dropped_borders(doc: &Document) -> Vec<(crate::docx::diagnostics::WarningCode, String)> {
    let drawn = |d: &super::super::page_borders::PageBordersDirect| d.get().as_deref().and_then(|b| b.foreign.as_deref()).is_some_and(drawn_borders);
    let mut out = Vec::new();
    for (k, s) in doc.sections.iter().enumerate() {
        if drawn(&s.page_borders_direct) {
            out.push((crate::docx::diagnostics::WarningCode::UnsupportedElement, format!("section {}: page borders' pictures left out", k + 1)));
        }
        if s.change.as_deref().is_some_and(|c| drawn(&c.previous.page_borders_direct)) {
            out.push((
                crate::docx::diagnostics::WarningCode::UnsupportedElement,
                format!("section {}: its earlier settings' page borders' pictures left out", k + 1),
            ));
        }
    }
    out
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
        if !page(b).authored_eq(&page(s)) || (b.line_grid, b.char_grid, b.rtl_gutter) != (s.line_grid, s.char_grid, s.rtl_gutter) {
            return Err(GenerateError::Unsupported("a page setup that reads back otherwise"));
        }
        if !same_tables(&s.blocks, &b.blocks) {
            return Err(GenerateError::Unsupported("table formatting that is not its own"));
        }
    }
    Ok(())
}

/// Each story `d`'s sections show both as a header and as a footer shown as a footer by a copy of its own, which a part
/// of its own holds: each paragraph of the stories copied with its copy's ([`Paragraph::id`]), in every text box.
fn apart(d: &mut Document) -> Vec<(u64, u64)> {
    let headers: Vec<HeaderFooterId> = d.sections.iter().flat_map(|s| s.headers).flatten().collect();
    let mut twins: HashMap<HeaderFooterId, HeaderFooterId> = HashMap::new();
    let mut copied = Vec::new();
    for s in &mut d.sections {
        for id in s.footers.iter_mut().flatten().filter(|id| headers.contains(id)) {
            let twin = *twins.entry(*id).or_insert_with(HeaderFooterId::next);
            if !d.stories.contains_key(&twin)
                && let Some(b) = d.stories.get(id)
            {
                let copy: Vec<Block> = b.iter().map(Block::fresh_identity).collect();
                let (mut was, mut now) = (Vec::new(), Vec::new());
                paras_and_boxes(b, &mut was);
                paras_and_boxes(&copy, &mut now);
                copied.extend(was.iter().zip(&now).map(|(a, b)| (a.id, b.id)));
                d.stories.insert(twin, copy);
            }
            *id = twin;
        }
    }
    copied
}

/// `d` with its footnotes and endnotes numbered as separators (below 1) numbered after the others of their kind, their
/// references and note marks in every story with them.
fn renumbered(d: &mut Document) {
    let mut to: HashMap<(NoteKind, i64), i64> = HashMap::new();
    for (kind, notes) in [(NoteKind::Foot, &mut d.footnotes), (NoteKind::End, &mut d.endnotes)] {
        let mut low: Vec<i64> = notes.keys().copied().filter(|id| *id < 1).collect();
        low.sort_unstable();
        let mut next = notes.keys().copied().max().unwrap_or(0).max(0);
        // Past the largest id there may be no room (reading takes any): then the smallest ones free, from 1. Each
        // note holds one, so there are always some.
        let mut gap: Option<i64> = None;
        for id in low {
            let n = match next.checked_add(1) {
                Some(n) => {
                    next = n;
                    n
                }
                None => {
                    let mut g = gap.unwrap_or(1);
                    while notes.contains_key(&g) {
                        g += 1;
                    }
                    gap = Some(g + 1);
                    g
                }
            };
            if let Some(b) = notes.remove(&id) {
                notes.insert(n, b);
            }
            to.insert((kind, id), n);
        }
    }
    if to.is_empty() {
        return;
    }
    let mut renumber = |p: &mut Paragraph| {
        for i in &mut p.inlines {
            match i {
                Inline::NoteRef { kind, id, .. } | Inline::NoteMark(kind, id, _) => {
                    if let Some(n) = to.get(&(*kind, *id)) {
                        *id = *n;
                    }
                }
                _ => {}
            }
        }
    };
    let comments = d.comments.by_id.values_mut().map(|c| &mut c.body);
    let stories = d.sections.iter_mut().map(|s| &mut s.blocks).chain(d.stories.values_mut()).chain(d.footnotes.values_mut());
    for b in stories.chain(d.endnotes.values_mut()).chain(comments) {
        super::super::fields::paras(b, &mut renumber);
    }
}

/// `back`, the package written, reads back with `out`'s headers and footers: each section's, by kind, the same story
/// where `out`'s are (shared, or the section before's), each of the same tables. A story no section shows is written
/// as the writer writes one, and isn't read.
fn stories_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let ((ours, a), (theirs, b)) = (shown(out), shown(back));
    let same = ours == theirs && a.iter().zip(&b).all(|(x, y)| out.stories.get(x).zip(back.stories.get(y)).is_some_and(|(x, y)| same_tables(x, y)));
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
/// did. The styles' order in the part is the writer's (new ones after the part's own, those read in the order they were
/// read, then by id), which nothing resolves by but those links and the table styles' read-order facts.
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
    // Picture bullets apart: their pictures name their images by relationships of their own
    let lists = |l: &crate::format::Lists| crate::format::Lists { pictures: Default::default(), ..l.clone() };
    if lists(&a.lists) != lists(&b.lists) || a.style_links != b.style_links {
        return Err(GenerateError::Unsupported("lists that read back otherwise"));
    }
    Ok(())
}

/// `back`, the package written, reads back with `out`'s picture bullets: each by its id, with its image and its
/// picture as written but the relationship it names it by.
fn bullets_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let bullets = |d: &Document| d.definitions.as_deref().map(|r| r.cascade().lists.pictures.clone()).unwrap_or_default();
    let (a, b) = (bullets(out), bullets(back));
    fn bare<'d>(d: &'d Document, p: &crate::format::PictureBullet) -> impl PartialEq + use<'d> {
        let rel = p.rel.as_deref().unwrap_or("");
        let foreign = p.foreign.as_deref().map(|f| {
            let kids = |v: &[crate::format::ForeignChild]| v.iter().map(|c| rebound(c, rel, "").map(|c| c.payload)).collect::<Vec<_>>();
            (kids(&f.children), kids(&f.kept), f.attributes.clone())
        });
        (p.id, image(d, p.image), foreign)
    }
    if a.len() != b.len() || !a.iter().zip(&b).all(|((_, x), (_, y))| bare(out, x) == bare(back, y)) {
        return Err(GenerateError::Unsupported("a picture bullet that reads back otherwise"));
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
/// paragraph and durable ids, thread and done state, extensible data as read (but the durable id and date it is
/// written with), and its body's tables; and their ranges and references where they were, in the body and the notes.
fn comments_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let who = |d: &Document, c: &Comment| d.people.get(c.author).map(|p| (p.name.clone(), p.identity.clone()));
    let fields = |c: &Comment| (c.initials.clone(), c.date.clone(), c.date_utc.clone(), c.para_id, c.durable_id, c.parent, c.done);
    // Extensible data as read, where there is some (the writer writes its own where there is none)
    let ids = ["durableId", "dateUtc"];
    let extensible = |c: &Comment, b: &Comment| {
        c.extensible.is_none() || kept_canonical(c.extensible.as_ref(), &ids) == kept_canonical(b.extensible.as_ref(), &ids)
    };
    let same = |c: &Comment, b: &Comment| who(out, c) == who(back, b) && fields(c) == fields(b) && extensible(c, b) && same_tables(&c.body, &b.body);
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

/// How deep imported documents nest in what generating writes, as deep as reading nests them: a document this deep
/// imports HTML and text alone.
const MAX_IMPORT_DEPTH: usize = 8;

/// The relationship a placeholder for imported content names its part by until it is written.
const NEW_CHUNK: &str = "twip:chunk:";

/// What a `w:altChunk` imports, as the part generating writes for it.
#[derive(Clone)]
struct Chunk {
    /// The placeholder paragraph ([`crate::docx::AltChunk::para`]).
    para: u64,
    /// The part's bytes.
    bytes: Vec<u8>,
    /// Its extension, by which reading knows its format.
    ext: &'static str,
    /// Its content type.
    content_type: &'static str,
    /// An imported document keeps its own formatting (`w:matchSrc`).
    match_src: bool,
    /// What it reads back as: the HTML or text, or a document's own formatting kept.
    held: Result<Rc<str>, bool>,
}

/// The imported content of `doc` (`depth` documents down), each as the part it is written as: HTML and text as read,
/// in bytes reading decodes as them within what it reads of one ([`crate::docx::alt_chunk_bytes`]); a document
/// generated, with what generating it left out, each named by the document it is in.
fn imported(doc: &Document, depth: usize) -> Result<(Vec<Chunk>, Vec<(WarningCode, String)>), GenerateError> {
    use crate::docx::AltContent;
    // Reading imports no document deeper: a guard against input nothing makes
    if depth >= MAX_IMPORT_DEPTH && doc.alt_chunks.iter().any(|c| matches!(c.content, AltContent::Document { .. })) {
        return Err(GenerateError::Unsupported("imported documents nested too deep"));
    }
    let bytes = |t: &str, html| crate::docx::alt_chunk_bytes(t, html).ok_or(GenerateError::Unsupported("imported content too large to write"));
    let mut warnings = Vec::new();
    let chunks = doc
        .alt_chunks
        .iter()
        .enumerate()
        .map(|(k, c)| {
            Ok(match &c.content {
                AltContent::Html(h) => {
                    Chunk { para: c.para, bytes: bytes(h, true)?, ext: "htm", content_type: "text/html", match_src: false, held: Ok(h.clone()) }
                }
                AltContent::Text(t) => {
                    Chunk { para: c.para, bytes: bytes(t, false)?, ext: "txt", content_type: "text/plain", match_src: false, held: Ok(t.clone()) }
                }
                AltContent::Document { doc, match_src } => {
                    let (bytes, left) = generate_at(doc, depth + 1)?;
                    warnings.extend(left.into_iter().map(|(code, what)| (code, format!("imported document {}: {what}", k + 1))));
                    Chunk {
                        para: c.para,
                        bytes,
                        ext: "docx",
                        content_type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml",
                        match_src: *match_src,
                        held: Err(*match_src),
                    }
                }
            })
        })
        .collect::<Result<Vec<_>, GenerateError>>()?;
    Ok((chunks, warnings))
}

/// `d` with each placeholder of `chunks` holding a `w:altChunk` naming its part by [`NEW_CHUNK`], which [`chunked`]
/// writes in the placeholder's place, ending a story where it does as read: none may end a section another follows,
/// whose last paragraph holds its settings (as one does read before a hidden section mark).
fn mark_chunks(d: &mut Document, chunks: &[Chunk]) -> Result<(), GenerateError> {
    fn walk(blocks: &mut [Block], chunks: &[Chunk], broken: bool, depth: usize) -> Result<(), GenerateError> {
        // Reading nests stories no deeper: a guard against input nothing makes
        if depth > MAX_STORY_DEPTH {
            return Err(GenerateError::Unsupported("stories nested too deep"));
        }
        let n = blocks.len();
        for (k, b) in blocks.iter_mut().enumerate() {
            match b {
                Block::Para(p) => {
                    if let Some(j) = chunks.iter().position(|c| c.para == p.id) {
                        if k + 1 == n && broken {
                            return Err(GenerateError::Unsupported("imported content ending a section another follows"));
                        }
                        let pr = if chunks[j].match_src { "<w:altChunkPr><w:matchSrc/></w:altChunkPr>" } else { "" };
                        let payload = format!(r#"<w:altChunk xmlns:r="{}" r:id="{NEW_CHUNK}{j}">{pr}</w:altChunk>"#, crate::docx::xml::R);
                        let bindings: Rc<[(Rc<str>, Rc<str>)]> = Rc::from([(Rc::from("w"), Rc::from(crate::docx::xml::W))]);
                        let marker =
                            Foreign { format: crate::docx::foreign::DOCX, payload: payload.into(), bindings, package_bound: false, equation: false };
                        p.inlines = vec![Inline::Foreign(Rc::new(marker))];
                    }
                    for i in &mut p.inlines {
                        if let Some(tb) = i.story_mut() {
                            walk(&mut tb.blocks, chunks, false, depth + 1)?;
                        }
                    }
                }
                Block::Table(t) => {
                    for c in t.rows.iter_mut().flat_map(|r| &mut r.cells) {
                        walk(&mut c.blocks, chunks, false, depth + 1)?;
                    }
                }
            }
        }
        Ok(())
    }
    let last = d.sections.len().saturating_sub(1);
    for (k, s) in d.sections.iter_mut().enumerate() {
        walk(&mut s.blocks, chunks, k != last, 0)?;
    }
    let notes = d.footnotes.values_mut().chain(d.endnotes.values_mut());
    for b in d.stories.values_mut().chain(notes).chain(d.comments.by_id.values_mut().map(|c| &mut c.body)) {
        walk(b, chunks, false, 0)?;
    }
    Ok(())
}

/// `bytes`, a package [`mark_chunks`] marked, with each `w:altChunk` it marks in its paragraph's place, naming a new
/// part of its content by a new relationship.
fn chunked(bytes: &[u8], chunks: &[Chunk]) -> Result<Vec<u8>, GenerateError> {
    let fail = |e: String| GenerateError::Write(e);
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes)).map_err(|e| fail(e.to_string()))?;
    let names: Vec<String> = (0..z.len())
        .filter_map(|i| z.by_index(i).ok().and_then(|f| f.name().ok().map(|n| n.to_string())))
        .filter(|n| n.ends_with(".xml") && !n.contains("_rels"))
        .collect();
    let mut parts: Vec<(String, Vec<u8>)> = Vec::new();
    let marker = NEW_CHUNK.as_bytes();
    for name in names {
        let mut xml = String::new();
        std::io::Read::read_to_string(&mut z.by_name(&name).map_err(|e| fail(e.to_string()))?, &mut xml).map_err(|e| fail(e.to_string()))?;
        if !xml.as_bytes().windows(marker.len()).any(|w| w == marker) {
            continue;
        }
        let mut edits: Vec<(std::ops::Range<usize>, String)> = Vec::new();
        {
            let dom = roxmltree::Document::parse(&xml).map_err(|e| fail(e.to_string()))?;
            for el in dom.descendants().filter(|n| n.is_element() && n.tag_name().name() == "altChunk") {
                let Some(j) = el.attribute((crate::docx::xml::R, "id")).and_then(|v| v.strip_prefix(NEW_CHUNK)).and_then(|v| v.parse::<usize>().ok())
                else {
                    continue;
                };
                let (Some(c), Some(p)) = (chunks.get(j), el.parent_element()) else { continue };
                let target = format!("word/afchunk{}.{}", j + 1, c.ext);
                let target = crate::docx::package::free_name(bytes, &parts, &target).map_err(fail)?;
                crate::docx::package::set(&mut parts, &target, c.bytes.clone());
                let rel = crate::docx::package::add_part(bytes, &mut parts, &name, &target, c.content_type, AFCHUNK_REL).map_err(fail)?;
                let w = el
                    .tag_name()
                    .namespace()
                    .and_then(|ns| el.lookup_prefix(ns))
                    .filter(|p| !p.is_empty())
                    .map_or(String::new(), |p| format!("{p}:"));
                let pr = if c.match_src { format!("<{w}altChunkPr><{w}matchSrc/></{w}altChunkPr>") } else { String::new() };
                edits.push((p.range(), format!(r#"<{w}altChunk xmlns:r="{}" r:id="{rel}">{pr}</{w}altChunk>"#, crate::docx::xml::R)));
            }
        }
        edits.sort_by_key(|(r, _)| std::cmp::Reverse(r.start));
        for (r, with) in edits {
            xml.replace_range(r, &with);
        }
        crate::docx::package::set(&mut parts, &name, xml.into_bytes());
    }
    super::repackage(bytes, &parts, zip::CompressionMethod::Deflated).map_err(GenerateError::Write)
}

/// The relationship of a part `w:altChunk` imports.
const AFCHUNK_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/aFChunk";

/// `back`, the package written, imports what `out`'s placeholders `chunks` import: in document order, each HTML or
/// text as it was, each document (generated, its own checks passed) keeping its own formatting as it did.
fn chunks_read_back(out: &Document, chunks: &[Chunk], back: &Document) -> Result<(), GenerateError> {
    use crate::docx::AltContent;
    let order = |d: &Document| {
        let mut paras = Vec::new();
        every_story(d).into_iter().for_each(|s| paras_and_boxes(s, &mut paras));
        paras.into_iter().map(|p| p.id).collect::<Vec<u64>>()
    };
    let placed = |d: &Document, by: &dyn Fn(u64) -> Option<Result<Rc<str>, bool>>| order(d).into_iter().filter_map(by).collect::<Vec<_>>();
    let ours = placed(out, &|id| chunks.iter().find(|c| c.para == id).map(|c| c.held.clone()));
    let theirs = placed(back, &|id| {
        back.alt_chunks.iter().find(|c| c.para == id).map(|c| match &c.content {
            AltContent::Html(t) | AltContent::Text(t) => Ok(t.clone()),
            AltContent::Document { match_src, .. } => Err(*match_src),
        })
    });
    if ours.len() != chunks.len() || ours != theirs {
        return Err(GenerateError::Unsupported("imported content that reads back otherwise"));
    }
    Ok(())
}

/// `doc`'s glossary unanchored: each building block but those removed since reading, as a new one, its body as the
/// body's content, ending with the section settings it holds (but those naming something in the package it was read
/// from, which [`dropped`] reports), declaring the namespaces they use; editable when it holds none. Those reading
/// left out aren't written ([`dropped`] reports them); none left, no glossary.
fn glossary(doc: &Document, res: &Definitions, cx: &Cx) -> Result<Option<Glossary>, GenerateError> {
    let Some(g) = &doc.glossary else { return Ok(None) };
    let parts = g
        .parts
        .iter()
        .filter(|b| b.state != PartState::Removed)
        .map(|b| {
            let section = b.section.as_deref().filter(|s| !s.package_bound).map(|s| Rc::new(foreign(s)));
            Ok(BuildingBlock { body: blocks(&b.body, res, cx, None)?, state: PartState::Added, editable: section.is_none(), section, ..b.clone() })
        })
        .collect::<Result<Vec<_>, _>>()?;
    // A glossary of no building blocks is no part: writing makes one for a building block alone, with its definitions
    if parts.is_empty() {
        return Ok(None);
    }
    Ok(Some(Glossary { parts, map: g.map.clone(), unread: 0 }))
}

/// The building blocks of `d`'s glossary but those removed.
fn building_blocks(d: &Document) -> impl Iterator<Item = &BuildingBlock> {
    d.glossary.iter().flat_map(|g| &g.parts).filter(|b| b.state != PartState::Removed)
}

/// `back`, the package written, reads back with `out`'s glossary: its building blocks in order, each with its name,
/// category, gallery and guid (where it has one: the writer gives one), its section settings and its body's tables,
/// and how the glossary's style and list ids map onto the document's.
fn glossary_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let held = |b: &BuildingBlock, guid: bool| {
        (b.name.clone(), b.category.clone(), b.gallery.clone(), b.guid.clone().filter(|_| guid), b.editable, b.section.clone())
    };
    let (a, b): (Vec<_>, Vec<_>) = (building_blocks(out).collect(), building_blocks(back).collect());
    let same = a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| held(x, x.guid.is_some()) == held(y, x.guid.is_some()) && same_tables(&x.body, &y.body))
        && out.glossary.as_ref().map(|g| &g.map) == back.glossary.as_ref().map(|g| &g.map);
    if !same {
        return Err(GenerateError::Unsupported("a glossary that reads back otherwise"));
    }
    Ok(())
}

/// Whether the tables among `a` and `b` (as many blocks) lay out alike, their cells' tables too: every resolved field
/// but the identity of what they were read from, and of their paragraphs, whose formatting is checked as they are
/// written.
fn same_tables(a: &[Block], b: &[Block]) -> bool {
    // Their tracked changes by their authors' names, as [`revisions_read_back`] compares them; the controls around
    // them by their places, as [`controls_read_back`] does
    let bare = |t: &Table| Table {
        origin: Origin::NONE,
        id: 0,
        change: None,
        grid_change: None,
        controls: Vec::new(),
        rows: t
            .rows
            .iter()
            .map(|r| Row {
                origin: Origin::NONE,
                rev: RowRevisions::default(),
                controls: Vec::new(),
                cells: r.cells.iter().map(|c| Cell { blocks: Vec::new(), rev: Default::default(), controls: Vec::new(), ..c.clone() }).collect(),
                ..r.clone()
            })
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

/// The headers and footers `doc`'s sections show whose part didn't load (missing, or not XML), which take their place
/// and draw nothing: each with the first section showing it and whether it shows as a footer.
fn unloaded(doc: &Document) -> Vec<(usize, bool, HeaderFooterId)> {
    let mut out: Vec<(usize, bool, HeaderFooterId)> = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for (k, s) in doc.sections.iter().enumerate() {
        let refs = s.headers.iter().map(|r| (false, r)).chain(s.footers.iter().map(|r| (true, r)));
        for (footer, id) in refs.filter_map(|(f, r)| Some((f, (*r)?))) {
            if !doc.stories.contains_key(&id) && seen.insert(id) {
                out.push((k, footer, id));
            }
        }
    }
    out
}

/// An empty paragraph of `res`'s default paragraph style, as a new story's.
fn empty_paragraph(res: &Definitions) -> Paragraph {
    let r = crate::docx::para_xml::with(res, Default::default(), None, None);
    Paragraph {
        style: Rc::new(r.style),
        mark: run_xml::plain(res, &r.base),
        list: None,
        inlines: Vec::new(),
        origin: Origin::NONE,
        id: crate::docx::next_para_id(),
        div: None,
        controls: Vec::new(),
        joined: crate::docx::no_joins(),
    }
}

/// The document-wide state generating writes, or keeps as a new document has it: sections, the headers and footers
/// they show, and nothing else outside the body but its notes and comments, its settings, theme, page background and
/// custom XML parts.
fn covered(doc: &Document, _: &Definitions) -> Result<(), GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    // Reading makes a section of a body that ends none, and no edit removes the last: a guard against input nothing
    // makes
    if doc.sections.is_empty() {
        return fail("a document without sections");
    }
    // Reading keys only these: a guard against input nothing makes
    if doc.separators.keys().any(|k| !SEPARATORS.contains(&k.as_str())) {
        return fail("a note separator of another kind");
    }
    Ok(())
}

/// Each of `res`'s picture bullets written from its typed value, its picture naming its image by a new relationship.
fn picture_bullets(res: &mut Definitions) -> Result<(), GenerateError> {
    let pictures = res.cascade().lists.pictures.clone();
    for (id, b) in pictures {
        let (Some(image), Some(rel)) = (b.image, b.rel.as_deref()) else {
            return Err(GenerateError::Unsupported("a picture bullet without its image"));
        };
        let to = format!("{}{}", super::NEW_IMAGE, image.0);
        let mut foreign = b.foreign.as_deref().cloned().unwrap_or_default();
        for c in foreign.children.iter_mut().chain(&mut foreign.kept) {
            *c = rebound(c, rel, &to).ok_or(GenerateError::Unsupported("a picture bullet naming more of its package"))?;
        }
        let bullet = crate::format::PictureBullet { rel: Some(to.as_str().into()), foreign: Some(Rc::new(foreign)), ..(*b).clone() };
        let cx = res.typed().numbering.cx();
        let xml = crate::docx::list_xml::serialize_picture(&bullet, &Default::default(), &cx);
        res.add_picture(id, xml, to, image);
    }
    Ok(())
}

/// `c` with each attribute of the relationships namespace naming `rel` naming `to`; `None` when it names something else
/// in its package (another relationship, a VML `o:relid`).
fn rebound(c: &crate::format::ForeignChild, rel: &str, to: &str) -> Option<crate::format::ForeignChild> {
    const O: &str = "urn:schemas-microsoft-com:office:office";
    let ranges = super::super::prop_xml::reread(c, |x| {
        let text = x.document().input_text();
        let at = text.len() - "</x>".len() - c.payload.len();
        let mut out = Vec::new();
        for d in x.descendants().filter(roxmltree::Node::is_element) {
            for a in d.attributes() {
                match a.namespace() {
                    Some(crate::docx::xml::R) if a.value() == rel => out.push(a.range_value().start - at..a.range_value().end - at),
                    Some(crate::docx::xml::R) => return None,
                    Some(O) if a.name() == "relid" => return None,
                    _ => {}
                }
            }
        }
        Some(out)
    })??;
    let mut payload = c.payload.to_string();
    for r in ranges.into_iter().rev() {
        payload.replace_range(r, &super::props::esc(to));
    }
    Some(crate::format::ForeignChild { payload: payload.into(), ..c.clone() })
}

/// `back`, the package written, reads back with `out`'s settings, field by field: the compatibility options no field
/// names by their elements, the notes listed as the writer lists the separator stories it writes, document protection
/// by its settings (checked with the objects), the opening view by the markup it shows and hides; and the styles'
/// rules, which follow from them.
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
        revision_view,
        hides_markup_area,
        hides_ink,
        hides_page_boundaries,
        display_background_shape,
    } = &out.settings;
    let b = &back.settings;
    // The options no field names, in any order: the writer writes them in schema order
    let options = |p: &crate::docx::model::LayoutPolicy| {
        let mut v = p.other.iter().map(|f| kept_canonical(Some(f), &[])).collect::<Vec<_>>();
        v.sort();
        v
    };
    let known = |p: &crate::docx::model::LayoutPolicy| crate::docx::model::LayoutPolicy { other: Rc::default(), ..p.clone() };
    if known(policy) != known(&b.policy) || options(policy) != options(&b.policy) {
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
        (*hides_markup_area, b.hides_markup_area),
        (*hides_ink, b.hides_ink),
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
    let mut props = (**p.style.direct.get()).clone();
    if let Some(crate::format::ListChoice::In(id)) = props.list
        && !c.lists.lists.contains_key(&id)
    {
        return fail("a list without its definition");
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
    style.change = p.style.change.as_deref().map(|ch| earlier_para(ch, c.styles.default_paragraph.as_deref()));
    // The paragraphs hidden marks joined onto it, joined again from their typed properties as reading joins them
    let joined = joined_parts(p, res, &style.direct)?;
    let before = joined.split_last().map_or(&joined[..], |(last, before)| if last.own { before } else { &joined[..] });
    let len = p.inlines.iter().map(Inline::units).sum::<usize>() as u32;
    let typed_part = |j: &JoinedPart| crate::docx::para_xml::with(res, j.ppr.clone(), None, region);
    let (again, bases) = crate::docx::para_xml::joined(before, again, len, c.rules.compat, typed_part);
    // Its tracked change's earlier formatting resolved again from its typed properties
    let mut again = crate::docx::para_xml::again(res, &style, again, region, cx);
    // A frame after a page break breaks the page before the paragraph it is anchored at, as reading makes it again
    let broken = p.inlines.iter().any(|i| match i {
        Inline::Float(f, _) if crate::docx::origin::FloatOrigin::is_frame(&**f) => {
            f.text_box.as_ref().and_then(|tb| tb.blocks.first()).is_some_and(|b| matches!(b, Block::Para(q) if q.style.page_break_before))
        }
        _ => false,
    });
    again.page_break_before |= broken && p.style.page_break_before;
    if !style.layout_eq(&again) {
        return fail("paragraph formatting that is not its own");
    }
    let mut at = 0;
    // Foreign content naming its package goes (counted by [`dropped`]).
    let inlines = apart_at(&p.inlines, before)
        .iter()
        .filter(|i| !matches!(i, Inline::Foreign(f) if f.package_bound))
        .map(|i| {
            // The runs of each paragraph joined onto it over its own base
            let base = &bases[bases.iter().rposition(|(s, _)| *s <= at).unwrap_or(0)].1;
            at += i.units() as u32;
            (i, base)
        })
        .map(|(i, base)| match i {
            Inline::Text(t, r) => Ok(Inline::Text(t.clone(), run(r, res, base, cx)?)),
            Inline::Tab(r) => Ok(Inline::Tab(run(r, res, base, cx)?)),
            Inline::Break(k, r) => Ok(Inline::Break(*k, run(r, res, base, cx)?)),
            Inline::NoteRef { kind, id, custom, run: r } => {
                Ok(Inline::NoteRef { kind: *kind, id: *id, custom: *custom, run: run(r, res, base, cx)? })
            }
            Inline::NoteMark(kind, id, r) => Ok(Inline::NoteMark(*kind, *id, run(r, res, base, cx)?)),
            Inline::Range(m) if matches!(m.kind, RangeKind::CommentStart | RangeKind::CommentEnd) => Ok(i.clone()),
            Inline::CommentRef { id, run: r } => Ok(Inline::CommentRef { id: *id, run: run(r, res, base, cx)? }),
            Inline::Separator { continuation, full, run: r } => {
                Ok(Inline::Separator { continuation: *continuation, full: *full, run: run(r, res, base, cx)? })
            }
            Inline::Picture(pic, r) => Ok(Inline::Picture(picture(pic, res, cx)?, run(r, res, base, cx)?)),
            Inline::Float(f, r) => Ok(Inline::Float(Box::new(float(f, res, cx)?), run(r, res, base, cx)?)),
            Inline::Range(r) if r.bookmark().is_some() || r.permission().is_some() => Ok(Inline::Range(range(r))),
            Inline::Range(m) if is_move(m.kind) => Ok(i.clone()),
            Inline::ControlStart(_) | Inline::ControlEnd(_) => Ok(i.clone()),
            Inline::Sym { ch, font, run: r, control } => {
                Ok(Inline::Sym { ch: *ch, font: font.clone(), run: run(r, res, base, cx)?, control: *control })
            }
            Inline::PTab(t, r) => Ok(Inline::PTab(*t, run(r, res, base, cx)?)),
            Inline::DateBlock(name, shown, r) => Ok(Inline::DateBlock(name, shown.clone(), run(r, res, base, cx)?)),
            Inline::FieldBegin { id, kind, lock, dirty, view, label, value, form, run: r } => Ok(Inline::FieldBegin {
                id: *id,
                kind: kind.clone(),
                lock: *lock,
                dirty: *dirty,
                view: *view,
                label: label.clone(),
                value: value.clone(),
                form: form.as_ref().map(|f| Rc::new(FormField { data: f.data.clone(), origin: Origin::NONE })),
                // A field of a kind reads its start's run from its code's first run (else its end's), which evaluating
                // it replaces with the run its value shows in (an error's bold toggled): its own isn't read, and what
                // reading gives is compared ([`fields_read_back`])
                run: if kind.is_some() { written(r, cx) } else { run(r, res, base, cx)? },
            }),
            Inline::FieldSep { id, run: r } => Ok(Inline::FieldSep { id: *id, run: run(r, res, base, cx)? }),
            Inline::FieldEnd { id, run: r } => Ok(Inline::FieldEnd { id: *id, run: run(r, res, base, cx)? }),
            Inline::FieldEdge { edge, run: r } => Ok(edge.kind.clone().inline(run(r, res, base, cx)?)),
            Inline::Ruby(r, rr) => Ok(Inline::Ruby(Rc::new(ruby(r, res, base, cx)?), run(rr, res, base, cx)?)),
            Inline::Foreign(f) => Ok(Inline::Foreign(Rc::new(foreign(f)))),
            other => Err(GenerateError::Unsupported(unsupported(other))),
        })
        .collect::<Result<_, _>>()?;
    let mut out = Paragraph {
        style: Rc::new(again),
        mark: run(&p.mark, res, &bases[bases.len() - 1].1, cx)?,
        list: p.list.clone(),
        inlines,
        origin: Origin::NONE,
        id: p.id,
        controls: p.controls.clone(),
        div: p.div.clone(),
        joined: joined.into(),
    };
    // The divisions around it over its formatting as written
    out.refresh_div();
    Ok(out)
}

/// The paragraphs hidden marks joined onto `p` as read ([`Paragraph::joined`]), each one's authored properties typed
/// with its paragraph style named, as `p`'s own (`own`) are written; its own mark among them as reading the paragraph
/// written gives it, when that is vanished: at its end, of its own properties and its mark's style separator (nothing
/// reads those of the one read). A chain longer than [`crate::format::resolve::MAX_PARTS`] is written whole: reading it
/// keeps as many parts as before. The ends must not go back or past its end.
fn joined_parts(p: &Paragraph, res: &Definitions, own: &ParaDirect) -> Result<Vec<JoinedPart>, GenerateError> {
    let c = res.cascade();
    let len = p.inlines.iter().map(Inline::units).sum::<usize>() as u32;
    let mut prev = 0;
    let mut out = Vec::with_capacity(p.joined.len());
    for (k, j) in p.joined.iter().enumerate().filter(|(_, j)| !j.own) {
        // Reading and editing keep each part's end in its text, in order: a guard against a paragraph nothing makes
        if j.end < prev || j.end > len {
            return Err(GenerateError::Unsupported("a joined paragraph's part ending past its text"));
        }
        prev = j.end;
        let mut props = (**j.ppr.get()).clone();
        if let Some(crate::format::ListChoice::In(id)) = props.list
            && !c.lists.lists.contains_key(&id)
        {
            return Err(GenerateError::Unsupported("a list without its definition"));
        }
        if props.style.is_none()
            && let Some(id) = p.style.parts.get(k).and_then(|s| s.style_id.as_deref()).filter(|id| Some(*id) != c.styles.default_paragraph.as_deref())
        {
            props.style = Some(id.into());
        }
        out.push(JoinedPart { ppr: ParaDirect::typed(Rc::new(props)), ..j.clone() });
    }
    if p.joined.last().is_some_and(|j| j.own) && p.mark.hidden {
        out.push(JoinedPart { end: len, ppr: own.clone(), spec_vanish: p.mark.direct.spec_vanish(), own: true });
    }
    Ok(out)
}

/// `inlines` with their text apart where each of `parts` ends.
fn apart_at<'i>(inlines: &'i [Inline], parts: &[JoinedPart]) -> std::borrow::Cow<'i, [Inline]> {
    if parts.is_empty() {
        return std::borrow::Cow::Borrowed(inlines);
    }
    let mut out = Vec::with_capacity(inlines.len() + parts.len());
    let mut at = 0u32;
    for i in inlines {
        let n = i.units() as u32;
        match i {
            Inline::Text(t, r) if parts.iter().any(|j| at < j.end && j.end < at + n) => {
                // The ends inside it, in order (they don't go back)
                let mut from = 0;
                for cut in parts.iter().map(|j| j.end).filter(|&e| at < e && e < at + n).map(|e| e - at) {
                    if cut > from {
                        out.push(Inline::Text(t[char_at(t, from)..char_at(t, cut)].to_string(), r.clone()));
                        from = cut;
                    }
                }
                out.push(Inline::Text(t[char_at(t, from)..].to_string(), r.clone()));
            }
            _ => out.push(i.clone()),
        }
        at += n;
    }
    std::borrow::Cow::Owned(out)
}

/// The byte offset of character `k` of `t`.
fn char_at(t: &str, k: u32) -> usize {
    t.char_indices().nth(k as usize).map_or(t.len(), |(b, _)| b)
}

/// `d` with each paragraph hidden marks joined as the paragraphs it was read as, in every story; `None` when it has
/// none.
fn written_apart(d: &Document) -> Option<Document> {
    let mut paras = Vec::new();
    every_story(d).into_iter().for_each(|s| paras_and_boxes(s, &mut paras));
    if paras.iter().all(|p| p.joined.is_empty()) {
        return None;
    }
    let mut d = d.clone();
    let comments = d.comments.by_id.values_mut().map(|c| &mut c.body);
    let glossary = d.glossary.iter_mut().flat_map(|g| g.parts.iter_mut()).map(|b| &mut b.body);
    let notes = d.footnotes.values_mut().chain(d.endnotes.values_mut()).chain(d.separators.values_mut());
    let stories = d.sections.iter_mut().map(|s| &mut s.blocks).chain(d.stories.values_mut()).chain(notes);
    stories.chain(comments).chain(glossary).for_each(blocks_apart);
    Some(d)
}

/// `blocks` with each paragraph hidden marks joined as the paragraphs it was read as ([`paragraph_apart`]), in cells
/// and text boxes too. Nested no deeper than reading nests the stories it reads.
fn blocks_apart(blocks: &mut Vec<Block>) {
    let joined = blocks.iter().any(|b| matches!(b, Block::Para(p) if !p.joined.is_empty()));
    for b in blocks.iter_mut() {
        match b {
            Block::Para(p) => {
                for i in &mut p.inlines {
                    if let Inline::Float(f, _) = i {
                        f.parts.iter_mut().filter_map(|g| g.text_box.as_mut()).for_each(|tb| blocks_apart(&mut tb.blocks));
                    }
                    if let Some(tb) = i.story_mut() {
                        blocks_apart(&mut tb.blocks);
                    }
                }
            }
            Block::Table(t) => t.rows.iter_mut().flat_map(|r| r.cells.iter_mut()).for_each(|c| blocks_apart(&mut c.blocks)),
        }
    }
    if joined {
        *blocks = std::mem::take(blocks)
            .into_iter()
            .flat_map(|b| match b {
                Block::Para(p) if !p.joined.is_empty() => paragraph_apart(p).into_iter().map(Block::Para).collect(),
                b => vec![b],
            })
            .collect();
    }
}

/// `p`, a paragraph hidden marks joined, as the paragraphs it was read as: its inlines apart where each part ends (those
/// of no units at a part's end the next one's, as they resolve over its base), each part a paragraph of its own
/// properties and a mark written vanished alone (a style separator where it was one), in `p`'s content controls; the
/// last `p` itself. Of each part only what the writer writes is its own: its authored properties and its mark's. What
/// the earlier marks' other formatting was the model doesn't hold: reading keeps the last mark alone, and nothing
/// reads theirs.
pub(super) fn paragraph_apart(mut p: Paragraph) -> Vec<Paragraph> {
    let joined = std::mem::take(&mut p.joined);
    let parts = joined.split_last().map_or(&joined[..], |(last, before)| if last.own { before } else { &joined[..] });
    let mut out = Vec::with_capacity(parts.len() + 1);
    let mut inlines = std::mem::take(&mut p.inlines).into_iter().peekable();
    let mut at = 0u32;
    for j in parts {
        let mut own = Vec::new();
        while let Some(i) = inlines.next_if(|_| at < j.end) {
            at += i.units() as u32;
            own.push(i);
        }
        let mut mark = crate::format::CharProps { spec_vanish: j.spec_vanish.then_some(true), ..Default::default() };
        mark.toggles.put(crate::format::Toggle::HIDDEN, true);
        let direct = crate::format::RunDirect::typed(Some(Rc::new(mark)));
        let mark = RunStyle { direct, hidden: true, rev: Default::default(), ..(*p.mark).clone() };
        let style = ParaStyle { direct: j.ppr.clone(), change: None, joined: Rc::from([]), parts: Rc::from([]), ..(*p.style).clone() };
        out.push(Paragraph {
            style: Rc::new(style),
            mark: Rc::new(mark),
            list: None,
            inlines: own,
            origin: Origin::NONE,
            id: super::super::model::next_para_id(),
            controls: p.controls.clone(),
            div: None,
            joined: Rc::from([]),
        });
    }
    p.inlines = inlines.collect();
    out.push(p);
    out
}

/// A paragraph's tracked property change, its earlier properties typed, their paragraph style among them as a
/// paragraph's own are written (`default`, the default paragraph style, which none names).
fn earlier_para(c: &ParaChange, default: Option<&str>) -> Rc<ParaChange> {
    let mut own = (**c.previous.direct.get()).clone();
    if c.properties
        && own.style.is_none()
        && let Some(id) = c.previous.style_id.as_deref().filter(|id| Some(*id) != default)
    {
        own.style = Some(id.into());
    }
    let previous = Rc::new(ParaStyle { direct: ParaDirect::typed(Rc::new(own)), ..(*c.previous).clone() });
    Rc::new(ParaChange { previous, ..c.clone() })
}

/// `r` with its authored properties written where `cx` describes, once its formatting is known to follow from them
/// over `base`; its tracked changes kept, a formatting change's earlier formatting written from its typed properties
/// once it is known to follow from them too.
fn run(r: &Run, res: &Definitions, base: &crate::format::CharProps, cx: &Cx) -> Result<Run, GenerateError> {
    let own = |r: &RunStyle| {
        let mut again = run_xml::resolve(res, base, r.direct.clone(), r.toc);
        again.rev = r.rev.clone();
        again.layout_eq(r)
    };
    if !own(r) || r.rev.fmt.as_ref().is_some_and(|f| !own(&f.previous)) {
        return Err(GenerateError::Unsupported("character formatting that is not its own"));
    }
    Ok(written(r, cx))
}

/// `r` with its authored properties written where `cx` describes; its tracked changes kept, a formatting change's
/// earlier formatting written from its typed properties.
fn written(r: &Run, cx: &Cx) -> Run {
    let fmt = r.rev.fmt.as_ref().map(|f| {
        let previous = RunStyle { direct: crate::format::RunDirect::typed(f.previous.direct.get().clone()), ..(*f.previous).clone() };
        Rc::new(FormatChange { previous: Rc::new(previous), ..(**f).clone() })
    });
    let rev = RunRevisions { fmt, ..r.rev.clone() };
    match r.direct.moved_to(cx) {
        Some(direct) => Rc::new(RunStyle { direct, rev, ..(**r).clone() }),
        None if r.rev.fmt.is_none() => r.clone(),
        None => Rc::new(RunStyle { rev, ..(**r).clone() }),
    }
}

/// Whether a range marker is a move's.
fn is_move(k: RangeKind) -> bool {
    matches!(k, RangeKind::MoveFromStart | RangeKind::MoveFromEnd | RangeKind::MoveToStart | RangeKind::MoveToEnd)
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

/// `p` unanchored, a picture or a shape in line with text: its image, size, alternative text and drawing, written as a
/// new one's, its story unanchored as the body is; a picture without a drawing (VML's) as the picture it draws.
fn picture(p: &Picture, res: &Definitions, cx: &Cx) -> Result<Picture, GenerateError> {
    let text = match &p.text {
        Some(t) => {
            let text_box = super::super::model::TextBox { blocks: blocks(&t.text_box.blocks, res, cx, None)?, ..t.text_box.clone() };
            Some(Box::new(super::super::model::InlineText { id: t.id, text_box }))
        }
        None => None,
    };
    let shape = match (p.shape.as_deref(), p.image) {
        (Some(s), _) => drawn(s, p.image, p.w, p.h, &p.alt, p.markup.is_some())?,
        (None, Some(image)) => pictured(image, p.w, p.h, &p.alt, p.lock_aspect),
        // Reading gives every picture its drawing, the commands a drawing or an image: a guard against a picture
        // nothing makes
        (None, None) => return Err(GenerateError::Unsupported("a shape")),
    };
    Ok(Picture { shape: Some(Box::new(shape)), text, origin: Origin::NONE, ..p.clone() })
}

/// `f` unanchored, a floating picture or shape: its image, size, place, wrap and drawing, written as a new float's;
/// its story and its group's text boxes' unanchored as the body is; a picture without a drawing as the picture it
/// draws; a frame as its paragraphs, each with its `w:framePr`, which the writer writes before its anchor.
fn float(f: &Float, res: &Definitions, cx: &Cx) -> Result<Float, GenerateError> {
    let fail = |what| Err(GenerateError::Unsupported(what));
    // A watermark is written as Word writes one; another VML float from its markup, with its story's content.
    if super::super::watermark::of(f).is_some() {
        let shape = f.shape.as_deref().map(|s| Box::new(Shape { spans: Origin::NONE, ..s.clone() }));
        return Ok(Float { shape, origin: Origin::NONE, ..f.clone() });
    }
    if f.vml {
        // Reading keeps every VML float's markup, and a watermark is written as Word writes one: a guard against a
        // float nothing makes
        if f.markup.is_none() {
            return fail("a VML picture");
        }
        let text_box = f
            .text_box
            .as_ref()
            .map(|tb| Ok::<_, GenerateError>(super::super::model::TextBox { blocks: blocks(&tb.blocks, res, cx, None)?, ..tb.clone() }));
        return Ok(Float { text_box: text_box.transpose()?, origin: Origin::NONE, ..f.clone() });
    }
    // Its drawing's frame is its box as written: a quarter-turned one's turned back.
    let (w, h) = if f.rot_swap { (f.h, f.w) } else { (f.w, f.h) };
    let story = |tb: &super::super::model::TextBox| -> Result<_, GenerateError> {
        Ok(super::super::model::TextBox { blocks: blocks(&tb.blocks, res, cx, None)?, ..tb.clone() })
    };
    let text_box = f.text_box.as_ref().map(story).transpose()?;
    let parts = f
        .parts
        .iter()
        .map(|p| Ok(super::super::model::GroupPart { text_box: p.text_box.as_ref().map(story).transpose()?, ..p.clone() }))
        .collect::<Result<Vec<_>, GenerateError>>()?;
    let shape = match (f.shape.as_deref(), f.image) {
        (Some(s), _) => {
            if f.text_box.is_some() && s.sp().is_none() {
                return fail("a text box without its shape");
            }
            Some(Box::new(drawn(s, f.image, w, h, &f.alt, false)?))
        }
        // A text box with none is written as the writer makes one.
        (None, _) if f.text_box.is_some() => None,
        (None, Some(image)) => Some(Box::new(pictured(image, w, h, &f.alt, f.lock_aspect))),
        (None, None) => return fail("a floating object"),
    };
    Ok(Float { text_box, parts, shape, origin: Origin::NONE, ..f.clone() })
}

/// A picture of `image` with no drawing of its own, `w` by `h` points and described by `alt`, as the drawing written
/// for it reads back.
fn pictured(image: ResourceId, w: f64, h: f64, alt: &Rc<str>, lock_aspect: bool) -> Shape {
    let [w, h] = [w, h].map(crate::drawing::units::Emu::from_pt);
    let mut s = Shape::picture(image, w, h);
    s.nv = crate::drawing::NonVisual { descr: alt.clone(), lock_aspect, ..Default::default() };
    s
}

/// The paragraphs of `blocks`, those in tables too, each followed by those of its objects' stories and its floats'
/// group's text boxes.
fn paras_and_boxes<'b>(blocks: &'b [Block], out: &mut Vec<&'b Paragraph>) {
    let mut paras = Vec::new();
    super::all_paras(blocks, &mut paras);
    for p in paras {
        out.push(p);
        for i in &p.inlines {
            if let Some((_, tb)) = i.story() {
                paras_and_boxes(&tb.blocks, out);
            }
            if let Inline::Float(f, _) = i {
                f.parts.iter().filter_map(|g| g.text_box.as_ref()).for_each(|tb| paras_and_boxes(&tb.blocks, out));
            }
        }
    }
}

/// A drawing `s` showing `image` unanchored: every shape in its tree with nothing kept as read but what the model holds
/// as DOCX remainders (but those naming something in the package it was read from, which [`dropped`] reports), `w` by
/// `h` points and, a picture, described by `alt`, as the drawing around it is written; `vml`, its markup kept, which is
/// written where it says what DrawingML can't.
fn drawn(s: &Shape, image: Option<ResourceId>, w: f64, h: f64, alt: &Rc<str>, vml: bool) -> Result<Shape, GenerateError> {
    if s.pic().is_some_and(|q| q.blip.image != image) {
        return Err(GenerateError::Unsupported("a picture showing another image"));
    }
    let mut s = s.clone();
    unanchored_shape(&mut s, 0, vml)?;
    crate::docx::drawing::unbound(&mut s);
    s.xfrm.ext = [w, h].map(crate::drawing::units::Emu::from_pt);
    if s.pic().is_some() {
        s.nv.descr = alt.clone();
    }
    Ok(s)
}

/// `s` and every shape in its tree with nothing kept as read (`depth` groups down), once the writer writes all each
/// holds (`vml`, a picture's markup too).
fn unanchored_shape(s: &mut Shape, depth: usize, vml: bool) -> Result<(), GenerateError> {
    use crate::drawing::ShapeKind;
    let fail = |what| Err(GenerateError::Unsupported(what));
    // Reading nests groups no deeper: a guard against input nothing makes
    if depth > MAX_SHAPE_DEPTH {
        return fail("shapes nested too deep");
    }
    s.spans = Origin::NONE;
    match &mut s.kind {
        ShapeKind::Raw(_) => Ok(()),
        ShapeKind::Sp(sp) => {
            // A text path only VML says: one without the markup reading keeps (WordArt in line with text floated, which
            // the editor makes a DrawingML float) can't be written
            if sp.text_path.is_some() && !vml {
                return fail("WordArt");
            }
            // Reading names each value as it reads back (an adjust value a formula names by one word, a built-in one
            // no adjust value is named): a guard against input nothing makes
            if let crate::drawing::geom::Geometry::Custom(g) = &sp.geom
                && super::drawing::custom_xml(g).is_none()
            {
                return fail("a custom geometry");
            }
            Ok(())
        }
        ShapeKind::Pic(p) => {
            // As a shape's
            if let crate::drawing::geom::Geometry::Custom(g) = &p.geom
                && super::drawing::custom_xml(g).is_none()
            {
                return fail("a custom geometry");
            }
            Ok(())
        }
        ShapeKind::Group(g) => {
            // A canvas is a drawing's own, which reading and grouping put in no group: a guard against a tree nothing
            // makes
            if g.canvas && depth > 0 {
                return fail("a drawing canvas in a group");
            }
            g.children.iter_mut().try_for_each(|c| unanchored_shape(c, depth + 1, vml))
        }
    }
}
/// `r` unanchored, a bookmark's or an editing permission's marker: a permission's settings written from their typed
/// value.
fn range(r: &RangeMark) -> RangeMark {
    let permission =
        r.permission.as_ref().map(|p| if p.origin.is_some() { Rc::new(Permission { origin: Origin::NONE, ..(**p).clone() }) } else { p.clone() });
    RangeMark { permission, ..r.clone() }
}

/// `r` unanchored, a ruby: its base text and annotation, each run written as the paragraph's runs are over `base`, with
/// its alignment, raise and annotation size, written from them.
fn ruby(r: &Ruby, res: &Definitions, base: &crate::format::CharProps, cx: &Cx) -> Result<Ruby, GenerateError> {
    let runs = |v: &[(String, Run)]| v.iter().map(|(t, x)| Ok((t.clone(), run(x, res, base, cx)?))).collect::<Result<Vec<_>, GenerateError>>();
    Ok(Ruby { base: runs(&r.base)?, text: runs(&r.text)?, origin: Origin::NONE, ..r.clone() })
}

/// `f`, foreign content, declaring on itself each binding it uses but the main namespace's in `w:`, which every part's
/// root binds: the only binding it then needs.
fn foreign(f: &Foreign) -> Foreign {
    let main = |(p, u): &(Rc<str>, Rc<str>)| &**p == "w" && &**u == crate::docx::xml::W;
    let decls: Vec<(String, String)> = f
        .bindings
        .iter()
        .filter(|b| !main(b) && !crate::docx::binding::declares(&f.payload, &b.0))
        .map(|(p, u)| (p.to_string(), u.to_string()))
        .collect();
    let declared = crate::docx::foreign::declaring(f, &decls).unwrap_or_else(|| f.clone());
    Foreign { bindings: f.bindings.iter().filter(|b| main(b)).cloned().collect(), ..declared }
}

/// What generating `d` leaves out, each as a warning: its page borders' pictures ([`dropped_borders`]), the foreign
/// content in its sections' settings (and theirs before a tracked change), in its compatibility options, in its
/// building blocks' section settings and in its stories, and what its drawings keep as read (a chart's or a diagram's
/// data, effects and 3-D), that names something in the package it was read from (a relationship, a package-scoped
/// id), by its element's name; the headers and footers whose part didn't load, written empty; the building blocks
/// reading left out.
fn dropped(d: &Document) -> Result<Vec<(WarningCode, String)>, GenerateError> {
    let mut out = dropped_borders(d);
    for b in building_blocks(d).filter(|b| b.section.as_deref().is_some_and(|s| s.package_bound)) {
        out.push((
            WarningCode::UnsupportedElement,
            format!("building block {}: its section settings refer to the package it was read from: left out", b.name),
        ));
    }
    for (k, footer, _) in unloaded(d) {
        let what = if footer { "footer" } else { "header" };
        out.push((WarningCode::UnsupportedElement, format!("section {}: a {what} part that didn't load, written empty", k + 1)));
    }
    let unread = d.glossary.as_ref().map_or(0, |g| g.unread);
    out.extend((0..unread).map(|_| (WarningCode::UnsupportedElement, "a building block without a name or a body: left out".to_string())));
    let mut add = |f: &Foreign| {
        if f.package_bound {
            let name = f.payload.get(1..).unwrap_or("").split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("");
            out.push((WarningCode::UnsupportedElement, format!("{name} refers to the package it was read from: left out")));
        }
    };
    for s in &d.sections {
        s.kept.iter().chain(s.change.iter().flat_map(|c| c.previous_kept.iter())).for_each(&mut add);
    }
    d.settings.policy.other.iter().for_each(&mut add);
    let mut drawn = Vec::new();
    each_block(d, &mut |b| {
        if let Block::Para(p) = b {
            p.inlines.iter().filter_map(|i| if let Inline::Foreign(f) = i { Some(&**f) } else { None }).for_each(&mut add);
            // What drawings keep as read naming the package: a VML float's markup aside, which names only its images
            let shapes = p.inlines.iter().filter_map(|i| match i {
                Inline::Picture(pic, _) => pic.shape.as_deref(),
                Inline::Float(f, _) if !f.vml => f.shape.as_deref(),
                _ => None,
            });
            for s in shapes {
                drawn.extend(crate::docx::drawing::unbound(&mut s.clone()));
            }
        }
    })?;
    out.extend(
        drawn
            .into_iter()
            .map(|name| (WarningCode::UnsupportedElement, format!("{name} in a drawing refers to the package it was read from: left out"))),
    );
    Ok(out)
}

/// Document protection's element as read, while it holds the protection's settings.
fn protection_held(p: &super::super::review::Protection) -> Option<&Foreign> {
    p.kept.as_ref().filter(|k| crate::docx::foreign::reread(k, crate::docx::reader::protection).is_some_and(|q| q.same(p)))
}

/// The objects in `back`, the package written, are `out`'s, paragraph by paragraph in every story: its pictures (their
/// images too), bookmarks and editing permissions; and its document protection (its element as read too, while that
/// holds its settings).
fn objects_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let (x, y) = (&out.settings.protection, &back.settings.protection);
    // Its element as read, while it holds its settings, as it is written
    let kept = |x, y: &super::super::review::Protection| {
        protection_held(x).is_none_or(|k| kept_canonical(Some(k), &[]) == kept_canonical(y.kept.as_ref(), &[]))
    };
    if !(x.is_none() && y.is_none() || x.as_ref().zip(y.as_ref()).is_some_and(|(x, y)| x.same(y) && kept(x, y))) {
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
                (Inline::Picture(s, _), Inline::Picture(t, _)) => {
                    image(out, s.image) == image(back, t.image)
                        && drawn_images(out, s.shape.as_deref()) == drawn_images(back, t.shape.as_deref())
                        && bare_picture(s) == bare_picture(t)
                }
                // A box reads back with its story's picture as its image, one without a drawing with the writer's, a
                // shape without an image with its first picture fill.
                (Inline::Float(s, _), Inline::Float(t, _)) => {
                    let t = if s.shape.is_none() && s.text_box.is_some() { &Float { shape: None, ..(**t).clone() } } else { &**t };
                    let drawn = drawn_images(out, s.shape.as_deref());
                    let filled =
                        s.image.is_none() && s.markup.is_none() && s.shape.as_deref().is_some_and(|d| d.group().is_none() && d.pic().is_none());
                    let made = if filled { drawn.first().copied().flatten() } else { image(out, s.image) };
                    (s.text_box.is_some() || made == image(back, t.image))
                        && drawn == drawn_images(back, t.shape.as_deref())
                        && s.parts.iter().map(|p| image(out, p.image)).eq(t.parts.iter().map(|p| image(back, p.image)))
                        && bare_float(s) == bare_float(t)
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
/// and comments by id, and its building blocks' bodies.
fn every_story(d: &Document) -> Vec<&[Block]> {
    let mut out: Vec<&[Block]> = d.sections.iter().map(|s| s.blocks.as_slice()).collect();
    out.extend(shown(d).1.iter().filter_map(|id| d.stories.get(id)).map(Vec::as_slice));
    for notes in [&d.footnotes, &d.endnotes] {
        let mut ids: Vec<_> = notes.keys().collect();
        ids.sort();
        out.extend(ids.into_iter().map(|k| notes[k].as_slice()));
    }
    out.extend(d.comments.by_id.values().map(|c| c.body.as_slice()));
    out.extend(building_blocks(d).map(|b| b.body.as_slice()));
    out
}

/// The image `k` names in `d`.
fn image(d: &Document, k: Option<ResourceId>) -> Option<Option<&[u8]>> {
    k.map(|k| d.images.get(k))
}

/// The images drawing `s` shows, in its tree's order: its pictures' and its picture fills'.
fn drawn_images<'d>(d: &'d Document, s: Option<&Shape>) -> Vec<Option<Option<&'d [u8]>>> {
    use crate::drawing::ShapeKind;
    use crate::drawing::paint::Fill;
    let fill = |f: &Option<Fill>| if let Some(Fill::Blip(b)) = f { Some(b.image) } else { None };
    let mut out = Vec::new();
    for (_, s) in s.map(Shape::walk).unwrap_or_default() {
        match &s.kind {
            ShapeKind::Pic(p) => out.push(image(d, p.blip.image)),
            ShapeKind::Sp(sp) => {
                out.extend([fill(&sp.fill), sp.line.as_ref().and_then(|l| fill(&l.fill))].into_iter().flatten().map(|k| image(d, k)))
            }
            ShapeKind::Group(g) => out.extend(fill(&g.fill).map(|k| image(d, k))),
            ShapeKind::Raw(_) => {}
        }
    }
    out
}

/// A picture but its image's id, its drawing's ids, its story's id (an identity reading gives afresh) and content
/// (compared as the body's) and a VML picture's markup as written.
fn bare_picture(p: &Picture) -> Picture {
    let text = p.text.as_ref().map(|t| {
        Box::new(super::super::model::InlineText { id: 0, text_box: super::super::model::TextBox { blocks: Vec::new(), ..t.text_box.clone() } })
    });
    Picture { image: None, shape: p.shape.as_deref().map(|s| Box::new(bare_shape(s))), text, markup: None, ..p.clone() }
}

/// A float but its identity, its image's id and its drawing's ids, its place in document order (which reading gives
/// it), an offset its alignment places it without, its story's and its group's text boxes' content (compared as the
/// body's) and images, and a VML float's markup as written and effect extents (which reading derives from where its
/// pixels fall); its wrap points as the package holds them.
fn bare_float(f: &Float) -> Float {
    let off = |align: bool, v: f64| if align { 0.0 } else { v };
    let story = |tb: &super::super::model::TextBox| super::super::model::TextBox { blocks: Vec::new(), ..tb.clone() };
    let grid = |v: f64| (v * 21600.0).round() / 21600.0;
    Float {
        id: 0,
        image: None,
        order: 0,
        poly: f.poly.as_ref().map(|q| q.iter().map(|&(x, y)| (grid(x), grid(y))).collect()),
        h_offset: off(f.h_align.is_some(), f.h_offset),
        v_offset: off(f.v_align.is_some(), f.v_offset),
        shape: f.shape.as_deref().map(|s| Box::new(bare_shape(s))),
        text_box: f.text_box.as_ref().map(story),
        parts: f
            .parts
            .iter()
            .map(|p| super::super::model::GroupPart { image: None, text_box: p.text_box.as_ref().map(story), ..p.clone() })
            .collect(),
        markup: None,
        effect: if f.vml { [0.0; 4] } else { f.effect },
        ..f.clone()
    }
}

/// A drawing but its images' ids and the drawing id it is given.
fn bare_shape(s: &Shape) -> Shape {
    fn unimaged(s: &mut Shape) {
        use crate::drawing::ShapeKind;
        use crate::drawing::paint::Fill;
        let fill = |f: &mut Option<Fill>| {
            if let Some(Fill::Blip(b)) = f {
                b.image = None;
            }
        };
        match &mut s.kind {
            ShapeKind::Pic(p) => p.blip.image = None,
            ShapeKind::Sp(sp) => {
                fill(&mut sp.fill);
                if let Some(l) = &mut sp.line {
                    fill(&mut l.fill);
                }
            }
            ShapeKind::Group(g) => {
                fill(&mut g.fill);
                g.children.iter_mut().for_each(unimaged);
            }
            ShapeKind::Raw(_) => {}
        }
    }
    let mut s = s.clone();
    s.nv.id = 0;
    unimaged(&mut s);
    s
}

/// `doc`'s content controls unanchored, each written from its typed properties: its kind and the kind's settings, tag,
/// title, lock, placeholder, data binding, appearance, colour, contents' formatting, number and custom XML element;
/// the markup it keeps as read (its kind element, the settings the typed ones don't hold) declaring the namespaces it
/// uses. A picture control whose picture was filled since reading no longer shows its placeholder; a checkbox's states
/// are in its face's font where it names none, and it is checked as its face shows, as it is written.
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
        if let (ControlKind::Other, None, None) = (&p.kind, &p.kept, &p.custom_xml) {
            return fail("a content control of no kind");
        }
        // The settings it keeps as read but those the writer writes from their typed value, and its kind's element,
        // each declaring the bindings it uses
        p.rest.retain(|(n, _)| !TYPED_SETTINGS.contains(&n.as_str()));
        let bindings = p.kept_bindings.clone();
        p.kept_xml_mut().for_each(|x| *x = declaring(x, &bindings));
        if let Some(r) = &p.run {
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

/// The content control settings the writer writes from their typed value (`w:rPr`, `w:id`, `w:placeholder`,
/// `w:temporary`, `w:dataBinding`, `w15:appearance`, `w15:color`), by local name.
const TYPED_SETTINGS: [&str; 7] = ["rPr", "id", "placeholder", "temporary", "dataBinding", "appearance", "color"];

/// Element `x`, markup kept as read, declaring on its start tag each of `bindings` (prefix, empty for the default
/// namespace, and URI) but the main namespace's in `w:`, which every part's root binds.
fn declaring(x: &str, bindings: &[(Rc<str>, Rc<str>)]) -> String {
    let main = |(p, u): &(Rc<str>, Rc<str>)| &**p == "w" && &**u == crate::docx::xml::W;
    let decls: Vec<(String, String)> =
        bindings.iter().filter(|b| !main(b) && !crate::docx::binding::declares(x, &b.0)).map(|(p, u)| (p.to_string(), u.to_string())).collect();
    let f = Foreign { format: crate::docx::foreign::DOCX, payload: x.into(), bindings: bindings.into(), package_bound: false, equation: false };
    crate::docx::foreign::declaring(&f, &decls).map_or_else(|| x.to_string(), |f| f.payload.to_string())
}

/// Markup kept as read in its canonical form, `bindings` binding what it uses undeclared: each element and attribute
/// by its expanded name, attributes in name order, and text; `None` when it doesn't parse.
pub(crate) fn canonical(x: &str, bindings: &[(Rc<str>, Rc<str>)]) -> Option<String> {
    canonical_but(x, bindings, &[])
}

/// Foreign content `f` in canonical form, as [`canonical`], but attributes of the local names `skip` (which the model
/// holds typed); `None` for none.
fn kept_canonical(f: Option<&Foreign>, skip: &[&str]) -> Option<Option<String>> {
    f.map(|f| canonical_but(&f.payload, &f.bindings, skip))
}

/// [`canonical`], attributes of the local names `skip` aside.
fn canonical_but(x: &str, bindings: &[(Rc<str>, Rc<str>)], skip: &[&str]) -> Option<String> {
    use std::fmt::Write;
    let mut root = String::from("<r");
    for (p, u) in bindings {
        let decl = if p.is_empty() { "xmlns".to_string() } else { format!("xmlns:{p}") };
        let _ = write!(root, " {decl}=\"{}\"", super::props::esc(u));
    }
    let wrapped = format!("{root}>{x}</r>");
    let dom = roxmltree::Document::parse(&wrapped).ok()?;
    let mut out = String::new();
    // In document order, each node by its depth
    for n in dom.root_element().descendants().skip(1) {
        let depth = n.ancestors().count();
        let name = |ns: Option<&str>, l: &str| format!("{{{}}}{l}", ns.unwrap_or(""));
        if n.is_element() {
            let mut attrs: Vec<String> =
                n.attributes().filter(|a| !skip.contains(&a.name())).map(|a| format!("{}={:?}", name(a.namespace(), a.name()), a.value())).collect();
            attrs.sort();
            let _ = write!(out, "{depth}<{} {}>", name(n.tag_name().namespace(), n.tag_name().name()), attrs.join(" "));
        } else if n.is_text() {
            let _ = write!(out, "{depth}{:?}", n.text().unwrap_or(""));
        }
    }
    Some(out)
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
/// typed properties (the number one is given when it had none aside) and the same markup kept as read.
fn controls_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    every_story(out).into_iter().for_each(|s| control_places(s, &mut a));
    every_story(back).into_iter().for_each(|s| control_places(s, &mut b));
    let mut to: HashMap<ControlId, ControlId> = HashMap::new();
    let mut from: HashMap<ControlId, ControlId> = HashMap::new();
    let same = a.len() == b.len()
        && a.iter().zip(&b).all(|(x, y)| *to.entry(*x).or_insert(*y) == *y && *from.entry(*y).or_insert(*x) == *x)
        && to.iter().all(|(x, y)| match (out.controls.get(x), back.controls.get(y)) {
            (Some(c), Some(d)) => {
                let kind = c.props.kind_xml.is_some();
                bare_control(&c.props, c.props.id.is_none()) == bare_control(&d.props, c.props.id.is_none())
                    && kept_xml(&c.props, kind) == kept_xml(&d.props, kind)
            }
            _ => false,
        });
    if !same {
        return Err(GenerateError::Unsupported("content controls that read back otherwise"));
    }
    Ok(())
}

/// What a control keeps as read in canonical form: its kind element with the kind it was read as (when `kind`: one
/// the writer writes from its typed settings aside), and its other settings but those the writer writes from their
/// typed value, by name.
fn kept_xml(p: &ControlProps, kind: bool) -> (Option<(ControlKind, Option<String>)>, Vec<(&str, Option<String>)>) {
    let b = &p.kept_bindings;
    let kind = p.kind_xml.as_ref().filter(|_| kind).map(|k| (k.kind.clone(), canonical(&k.xml, b)));
    let rest = p.rest.iter().filter(|(n, _)| !TYPED_SETTINGS.contains(&n.as_str())).map(|(n, x)| (n.as_str(), canonical(x, b))).collect();
    (kind, rest)
}

/// A control's typed properties: what it keeps as read, and its number when `numbered` (the writer gives one), aside.
fn bare_control(p: &ControlProps, numbered: bool) -> ControlProps {
    ControlProps {
        kind_xml: None,
        rest: Vec::new(),
        kept_bindings: Rc::default(),
        id: if numbered { None } else { p.id },
        run: p.run.as_ref().map(|r| ControlRun { props: r.props.clone(), xml: "".into() }),
        ..p.clone()
    }
}

/// A tracked change's mark as it reads back in another package: its author by name, its date as written, what it does
/// and the move it is part of. Its id aside: each element a revision writes has an id of its own (as every revision
/// element's is unique in a package), so its elements read back as revisions of their own.
#[derive(Debug, PartialEq)]
struct Tracked(Option<Rc<str>>, Option<Rc<str>>, MarkKind, Option<Rc<str>>);

/// A tracked change of properties' earlier ones as written, compared by their typed value (but what reading keeps of
/// their written form).
#[derive(Debug)]
struct Earlier(PreviousDirect);

impl PartialEq for Earlier {
    fn eq(&self, o: &Earlier) -> bool {
        use crate::format::{CellProps, RowProps, TableProps};
        let own = |p: &TableProps| TableProps { foreign: None, ..p.clone() };
        match (&self.0, &o.0) {
            (PreviousDirect::Table(a), PreviousDirect::Table(b)) => own(a.get()) == own(b.get()),
            (PreviousDirect::Exceptions(a), PreviousDirect::Exceptions(b)) => own(a.get()) == own(b.get()),
            (PreviousDirect::Row(a), PreviousDirect::Row(b)) => {
                RowProps { foreign: None, ..(**a.get()).clone() } == RowProps { foreign: None, ..(**b.get()).clone() }
            }
            (PreviousDirect::Cell(a), PreviousDirect::Cell(b)) => {
                CellProps { foreign: None, ..(**a.get()).clone() } == CellProps { foreign: None, ..(**b.get()).clone() }
            }
            _ => false,
        }
    }
}

/// A section's page, compared by its typed value, its headers and footers aside (their parts read back as new stories).
#[derive(Debug)]
struct Page(SectionPage);

impl PartialEq for Page {
    fn eq(&self, o: &Page) -> bool {
        let page = |p: &SectionPage| SectionPage { headers: Default::default(), footers: Default::default(), ..p.clone() };
        page(&self.0).authored_eq(&page(&o.0))
    }
}

/// Formatting, compared as layout draws it.
#[derive(Debug)]
struct Look<T>(T);

impl PartialEq for Look<Run> {
    fn eq(&self, o: &Look<Run>) -> bool {
        self.0.layout_eq(&o.0)
    }
}

impl PartialEq for Look<Rc<ParaStyle>> {
    fn eq(&self, o: &Look<Rc<ParaStyle>>) -> bool {
        self.0.layout_eq(&o.0)
    }
}

/// A DOCX remainder as read: its payload and the bindings it uses undeclared.
type Kept = (Rc<str>, Rc<[(Rc<str>, Rc<str>)]>);

/// A tracked change in a story, in document order, by what it marks.
#[derive(Debug, PartialEq)]
enum Revision {
    /// A run's (or paragraph mark's) insertion, deletion and formatting change, with the earlier formatting resolved
    /// and its authored properties (but what reading keeps of their written form).
    Run(Option<Tracked>, Option<Tracked>, Option<(Tracked, Look<Run>, Option<crate::format::CharProps>)>),
    /// A paragraph's property change: its earlier formatting, whether it records earlier properties, and its list's
    /// numbering change.
    Para(Tracked, Look<Rc<ParaStyle>>, bool, Option<Kept>),
    /// A move range's marker: what it marks, its id and the move's name.
    Move(RangeKind, i64, Option<Rc<str>>),
    /// A table's, a row's exceptions', a row's or a cell's property change: the earlier properties resolved and as
    /// written.
    Props(Tracked, Option<PreviousProps>, Earlier),
    /// A table's column grid change: the earlier widths.
    Grid(Tracked, Vec<f64>),
    /// A row's insertion and deletion.
    Row(Option<Tracked>, Option<Tracked>),
    /// A cell's insertion, deletion or merge.
    Cell(Tracked, CellMarkKind),
    /// A section's page change: the earlier page.
    Section(Tracked, Page),
}

/// How deep [`each_block`] walks stories in stories (a cell's in a text box's in a cell's): deeper than reading nests
/// them, each a cell's at least three elements (a table, a row and a cell) of a part's [`crate::docx::xml::MAX_DEPTH`].
const MAX_STORY_DEPTH: usize = 64;

/// How deep [`unanchored_shape`] walks a drawing's groups: as deep as reading nests a part's elements
/// ([`crate::docx::xml::MAX_DEPTH`]), each group one of them, so no group tree read is deeper.
const MAX_SHAPE_DEPTH: usize = crate::docx::xml::MAX_DEPTH;

/// Each block of `d`'s stories (as [`every_story`] lists them), in document order: those in cells and in floats' and
/// shapes' stories too (a group's shapes' among them), each after the block holding it.
fn each_block(d: &Document, f: &mut dyn FnMut(&Block)) -> Result<(), GenerateError> {
    fn walk(blocks: &[Block], depth: usize, f: &mut dyn FnMut(&Block)) -> Result<(), GenerateError> {
        // Reading nests stories no deeper: a guard against input nothing makes
        if depth > MAX_STORY_DEPTH {
            return Err(GenerateError::Unsupported("stories nested too deep"));
        }
        for b in blocks {
            f(b);
            match b {
                Block::Para(p) => {
                    for i in &p.inlines {
                        // A float's own story, then its group's shapes'
                        let parts = match i {
                            Inline::Float(fl, _) => &fl.parts[..],
                            _ => &[],
                        };
                        for tb in i.story().map(|(_, tb)| tb).into_iter().chain(parts.iter().filter_map(|g| g.text_box.as_ref())) {
                            walk(&tb.blocks, depth + 1, f)?;
                        }
                    }
                }
                Block::Table(t) => {
                    for c in t.rows.iter().flat_map(|r| &r.cells) {
                        walk(&c.blocks, depth + 1, f)?;
                    }
                }
            }
        }
        Ok(())
    }
    every_story(d).into_iter().try_for_each(|s| walk(s, 0, f))
}

/// The tracked changes in `d`: each section's, then every story's, in document order, then the moves' range markers
/// in document order.
fn revisions(d: &Document) -> Result<Vec<Revision>, GenerateError> {
    let who = |m: &RevisionMark| {
        Tracked(d.people.get(m.author).map(|p| p.name.clone()), m.date.as_ref().map(|t| t.raw.clone()), m.kind, m.move_name.clone())
    };
    let run = |r: &RunStyle| {
        let authored = |r: &RunStyle| r.direct.get().as_deref().map(|p| crate::format::CharProps { foreign: None, ..p.clone() });
        let fmt = r.rev.fmt.as_ref().map(|f| (who(&f.mark), Look(f.previous.clone()), authored(&f.previous)));
        (!r.rev.is_empty()).then(|| Revision::Run(r.rev.ins.as_deref().map(who), r.rev.del.as_deref().map(who), fmt))
    };
    let props = |c: &Rc<TableChange>| Revision::Props(who(&c.mark), c.previous.clone(), Earlier(c.previous_direct.clone()));
    let mut out: Vec<Revision> =
        d.sections.iter().filter_map(|s| s.change.as_ref()).map(|c| Revision::Section(who(&c.mark), Page(c.previous.clone()))).collect();
    let mut moves = Vec::new();
    each_block(d, &mut |b| match b {
        Block::Para(p) => {
            let kept = |c: &ParaChange| c.numbering_change.as_ref().map(|f| (f.payload.clone(), f.bindings.clone()));
            out.extend(p.style.change.as_ref().map(|c| Revision::Para(who(&c.mark), Look(c.previous.clone()), c.properties, kept(c))));
            out.extend(run(&p.mark));
            for i in &p.inlines {
                match i {
                    // A move range's end is known by its id alone; a moved paragraph mark's is written after it.
                    Inline::Range(m) if is_move(m.kind) => {
                        let start = matches!(m.kind, RangeKind::MoveFromStart | RangeKind::MoveToStart);
                        moves.push(Revision::Move(m.kind, m.id, m.name.clone().filter(|_| start)));
                    }
                    // Empty text holds no change
                    Inline::Text(t, _) if t.is_empty() => {}
                    _ => out.extend(i.run().and_then(|r| run(r))),
                }
            }
        }
        Block::Table(t) => {
            out.extend(t.change.as_ref().map(props));
            out.extend(t.grid_change.as_ref().map(|g| Revision::Grid(who(&g.mark), g.previous.clone())));
            for r in &t.rows {
                if r.rev.ins.is_some() || r.rev.del.is_some() {
                    out.push(Revision::Row(r.rev.ins.as_deref().map(who), r.rev.del.as_deref().map(who)));
                }
                out.extend([&r.rev.change, &r.rev.ex_change].into_iter().flatten().map(props));
                for c in &r.cells {
                    out.extend(c.rev.structural.as_ref().map(|(m, k)| Revision::Cell(who(m), k.clone())));
                    out.extend(c.rev.change.as_ref().map(props));
                }
            }
        }
    })?;
    out.append(&mut moves);
    Ok(out)
}

/// What a markup view shows of a document, as layout draws it from the model.
#[derive(Debug, PartialEq)]
enum Shown {
    /// A section's page size, margins, columns and different first page.
    Page([f64; 9], Columns, bool),
    /// A table's column grid.
    Grid(Vec<f64>),
    /// A cell's place in a vertical merge.
    Merge(VMerge),
    /// A paragraph's formatting, its tracked change aside.
    Para(Look<Rc<ParaStyle>>),
    /// A run the view shows: its text and formatting, its tracked changes aside.
    Run(Option<String>, Look<Run>),
}

/// What `view` shows of `d` where a tracked change makes the views differ: each changed section's page, then in every
/// story in document order each table's changed grid and its merged cells' places in their merges, and each
/// paragraph's changed formatting, its mark's and its tracked runs' that the view shows, with their text.
fn in_view(d: &Document, view: MarkupView) -> Result<Vec<Shown>, GenerateError> {
    let run = |r: &Run| Look(Rc::new(RunStyle { rev: RunRevisions::default(), ..(**run_in(r, view)).clone() }));
    let mut out: Vec<Shown> = d
        .sections
        .iter()
        .filter(|s| s.change.is_some())
        .map(|s| {
            let p = s.section_in(view);
            Shown::Page([p.page_w, p.page_h, p.top, p.bottom, p.left, p.right, p.header, p.footer, p.gutter], p.columns.clone(), p.title_pg)
        })
        .collect();
    each_block(d, &mut |b| match b {
        Block::Para(p) => {
            if p.style.change.is_some() {
                out.push(Shown::Para(Look(Rc::new(ParaStyle { change: None, ..(**p.para_style_in(view)).clone() }))));
            }
            if !p.mark.rev.is_empty() {
                out.push(Shown::Run(None, run(p.mark_in(view))));
            }
            for i in &p.inlines {
                let Some(r) = i.run().filter(|r| !r.rev.is_empty() && !view.hides(&r.rev)) else { continue };
                let text = match i {
                    Inline::Text(t, _) if t.is_empty() => continue,
                    Inline::Text(t, _) => Some(t.clone()),
                    _ => None,
                };
                out.push(Shown::Run(text, run(r)));
            }
        }
        Block::Table(t) => {
            if t.grid_change.is_some() {
                out.push(Shown::Grid(t.table_grid_in(view).to_vec()));
            }
            let merged = t.rows.iter().flat_map(|r| &r.cells).filter(|c| matches!(c.rev.structural, Some((_, CellMarkKind::Merge { .. }))));
            out.extend(merged.map(|c| Shown::Merge(c.v_merge_in(view))));
        }
    })?;
    Ok(out)
}

/// The tracked changes in `back`, the package written, are `out`'s, in every story and in document order: each mark's
/// kind, author (by name), date and move (its id one of its own, [`Tracked`]), the earlier formatting of each change of
/// properties, and the moves' range markers; and the original and the document with no markup show the same, as the
/// views draw them.
fn revisions_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let fail = Err(GenerateError::Unsupported("a tracked change that reads back otherwise"));
    if revisions(out)? != revisions(back)? {
        return fail;
    }
    for view in [MarkupView::Original, MarkupView::NoMarkup] {
        if in_view(out, view)? != in_view(back, view)? {
            return fail;
        }
    }
    Ok(())
}

/// A field's marker or code, a symbol, an absolute tab, a date block, a ruby or foreign content as it reads back in
/// another package: what it is, and its formatting as layout draws it. Fields are known by their order in the story.
#[derive(Debug, PartialEq)]
enum Held {
    /// A field's start: whether it is locked and dirty, the kind layout evaluates (none when locked) and its form
    /// field's data.
    Begin(usize, bool, bool, Option<crate::docx::model::FieldKind>, Option<Box<crate::docx::forms::FormData>>, Look<Run>),
    /// A field's code, up to its separator or end.
    Code(usize, String),
    /// A field's separator.
    Sep(usize, Look<Run>),
    /// A field's end.
    End(usize, Look<Run>),
    /// A field edge (its view aside, which isn't saved).
    Edge(crate::docx::model::FieldEdge, Look<Run>),
    /// A symbol: its character and font.
    Sym(char, String, Look<Run>),
    /// An absolute tab.
    PTab(crate::docx::model::PTab, Look<Run>),
    /// A date block, by its element's name.
    Date(&'static str, Look<Run>),
    /// A ruby: its base text and annotation in their runs, alignment, raise and annotation size ([`super::ruby_size`]).
    Ruby(Vec<(String, Look<Run>)>, Vec<(String, Look<Run>)>, u8, f64, Option<f64>, Look<Run>),
    /// Foreign content: its payload and the bindings it uses undeclared.
    Foreign(Rc<str>, Vec<(Rc<str>, Rc<str>)>),
}

/// What [`Held`] lists of `p`'s inlines, in order: its fields numbered from `fields`, each by the order it begins in.
fn held(p: &Paragraph, fields: &mut HashMap<crate::docx::model::FieldId, usize>, out: &mut Vec<Held>) {
    use crate::docx::model::{FieldEdge, FieldView};
    // The generic families of its fonts aside, which the font table gives, and whether it is in a table of contents'
    // result, which reading finds: its formatting resolved is compared
    let look = |r: &Run| Look(Rc::new(RunStyle { categories: Default::default(), toc: false, ..(**r).clone() }));
    let number = |id, fields: &mut HashMap<_, usize>| {
        let n = fields.len();
        *fields.entry(id).or_insert(n)
    };
    // The fields whose code is open, innermost last, with their code so far
    let mut open: Vec<(usize, String)> = Vec::new();
    let close = |open: &mut Vec<(usize, String)>, n: usize, out: &mut Vec<Held>| {
        if let Some(k) = open.iter().rposition(|(m, _)| *m == n) {
            let (m, code) = open.remove(k);
            out.push(Held::Code(m, code));
        }
    };
    for i in &p.inlines {
        match i {
            Inline::FieldBegin { id, kind, lock, dirty, form, run, .. } => {
                let n = number(*id, fields);
                // A locked field shows its result, as reading has it (a form field shows its data)
                let kind = kind.clone().filter(|_| !*lock || form.is_some());
                out.push(Held::Begin(n, *lock, *dirty, kind, form.as_ref().map(|f| Box::new(f.data.clone())), look(run)));
                open.push((n, String::new()));
            }
            Inline::Text(t, _) => {
                if let Some((_, code)) = open.last_mut() {
                    code.push_str(t);
                }
            }
            Inline::FieldSep { id, run } => {
                let n = number(*id, fields);
                close(&mut open, n, out);
                out.push(Held::Sep(n, look(run)));
            }
            Inline::FieldEnd { id, run } => {
                let n = number(*id, fields);
                close(&mut open, n, out);
                out.push(Held::End(n, look(run)));
            }
            Inline::FieldEdge { edge, run } => {
                let kind = match &edge.kind {
                    FieldEdge::Start { code, lock, dirty, .. } => {
                        FieldEdge::Start { code: code.clone(), lock: *lock, dirty: *dirty, view: FieldView::Result }
                    }
                    k => k.clone(),
                };
                out.push(Held::Edge(kind, look(run)));
            }
            Inline::Sym { ch, font, run, control: None } => out.push(Held::Sym(*ch, font.clone(), look(run))),
            Inline::PTab(t, run) => out.push(Held::PTab(*t, look(run))),
            Inline::DateBlock(name, _, run) => out.push(Held::Date(name, look(run))),
            Inline::Ruby(r, run) => {
                let runs = |v: &[(String, Run)]| v.iter().map(|(t, x)| (t.clone(), look(x))).collect();
                let size = super::ruby_size(r, super::ruby_base_size(r, run));
                out.push(Held::Ruby(runs(&r.base), runs(&r.text), r.align, r.raise, size, look(run)));
            }
            Inline::Foreign(f) => out.push(Held::Foreign(f.payload.clone(), f.bindings.to_vec())),
            _ => {}
        }
    }
    out.extend(open.into_iter().map(|(n, code)| Held::Code(n, code)));
}

/// The fields in `back`, the package written, are `out`'s, paragraph by paragraph in every story: each marker with its
/// lock, dirty state, kind, form field data and formatting, each code, each edge of a field across paragraphs; and its
/// symbols, absolute tabs, date blocks, rubies and foreign content.
fn fields_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let listed = |d: &Document| {
        let (mut paras, mut fields, mut list) = (Vec::new(), HashMap::new(), Vec::new());
        every_story(d).into_iter().for_each(|s| paras_and_boxes(s, &mut paras));
        for p in paras {
            let mut here = Vec::new();
            held(p, &mut fields, &mut here);
            list.push(here);
        }
        list
    };
    if listed(out) != listed(back) {
        return Err(GenerateError::Unsupported("a field or text object that reads back otherwise"));
    }
    Ok(())
}

/// `back`, the package written, reads back with `out`'s HTML divisions, and each paragraph in every story with its frame
/// and its division as they were: its own frame, its anchor lock and the frame it resolves to, the division it is in,
/// and its formatting with the divisions around it applied, as layout draws it.
fn paragraphs_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let divisions = |d: &Document| d.definitions.as_deref().map(|r| r.cascade().divisions.clone());
    if divisions(out) != divisions(back) {
        return Err(GenerateError::Unsupported("HTML divisions that read back otherwise"));
    }
    let (mut a, mut b) = (Vec::new(), Vec::new());
    every_story(out).into_iter().for_each(|s| paras_and_boxes(s, &mut a));
    every_story(back).into_iter().for_each(|s| paras_and_boxes(s, &mut b));
    let held = |p: &Paragraph| {
        let own = p.style.direct.get();
        let shown = p.div.as_ref().map_or(&p.style, |d| d.over(&p.style));
        (own.frame.clone(), own.frame_locked, p.style.frame.clone(), own.division, p.style.div, Look(shown.clone()))
    };
    if a.len() != b.len() || a.iter().zip(&b).any(|(p, q)| held(p) != held(q)) {
        return Err(GenerateError::Unsupported("a frame or an HTML division that reads back otherwise"));
    }
    Ok(())
}

/// `back`, the package written, reads back with each paragraph in every story joined as it was: where each paragraph a
/// hidden mark joined onto it ends, its authored properties, whether its mark is a style separator, and whether its own
/// mark is among them.
fn joins_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let (mut a, mut b) = (Vec::new(), Vec::new());
    every_story(out).into_iter().for_each(|s| paras_and_boxes(s, &mut a));
    every_story(back).into_iter().for_each(|s| paras_and_boxes(s, &mut b));
    let same = |x: &JoinedPart, y: &JoinedPart| (x.end, x.spec_vanish, x.own) == (y.end, y.spec_vanish, y.own) && x.ppr.authored_eq(&y.ppr);
    let joined = |p: &Paragraph, q: &Paragraph| p.joined.len() == q.joined.len() && p.joined.iter().zip(q.joined.iter()).all(|(x, y)| same(x, y));
    if a.len() != b.len() || a.iter().zip(&b).any(|(p, q)| !joined(p, q)) {
        return Err(GenerateError::Unsupported("paragraphs joined through a hidden paragraph mark that read back otherwise"));
    }
    Ok(())
}

/// `back`, the package written, reads back with `out`'s sections' settings kept, each section's and its tracked
/// change's earlier ones, and the line and character grids and gutter before the change.
fn sections_read_back(out: &Document, back: &Document) -> Result<(), GenerateError> {
    let kept = |k: &[Foreign]| k.iter().map(|f| (f.payload.clone(), f.bindings.clone())).collect::<Vec<_>>();
    let held = |s: &Section| (kept(&s.kept), s.change.as_deref().map(|c| (c.previous_grid, c.previous_chars, kept(&c.previous_kept))));
    if out.sections.iter().map(held).ne(back.sections.iter().map(held)) {
        return Err(GenerateError::Unsupported("a section's settings that read back otherwise"));
    }
    Ok(())
}
