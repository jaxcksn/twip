//! The glossary document part (`w:glossaryDocument`): building blocks (`w:docPart`) and how the style and numbering
//! ids their bodies use map onto the document's tables. A style whose name the document also defines resolves with
//! the document's definition; a style only the glossary defines joins the document's table, marked as the
//! glossary's, under its own id or, when the document already uses that id for another style, under a new one. The
//! glossary's lists join the document's numbering under ids past the document's.

use std::borrow::Cow;
use std::collections::HashMap;
use std::ops::Range;

use roxmltree::Node;

use super::model::Gallery;
#[cfg(test)]
use super::numbering::Numbering;
#[cfg(test)]
use super::props::{ParaProps, RunProps};
#[cfg(test)]
use super::styles::{StyleKind, StyleOrigin, Styles};
use super::xml::*;
use crate::document::paragraph::ListId;
use crate::format::{DefinedIn, ListChoice, ListDefId, Lists, StyleSheet};
use std::rc::Rc;

pub use crate::document::glossary::*;

/// The glossary part's XML with its body's style and list ids as `map`'s document tables hold them.
pub fn to_view_xml<'a>(map: &GlossaryMap, xml: &'a str) -> Cow<'a, str> {
    remap_xml(xml, |s| map.styles.view(&s.to_string()), |n| map.nums.view(&n))
}

/// Part XML written from the model, with its ids back as `map`'s glossary parts name them.
pub fn to_glossary_xml<'a>(map: &GlossaryMap, xml: &'a str) -> Cow<'a, str> {
    remap_xml(xml, |s| map.styles.glossary(&s.to_string()), |n| map.nums.glossary(&n))
}

#[cfg(test)]
fn map_ppr(map: &GlossaryMap, p: &mut ParaProps) {
    if let Some(s) = &mut p.style {
        *s = map.styles.view(s);
    }
    // numId 0 removes numbering; it names no list.
    if let Some(n) = p.num_id.as_mut().filter(|n| **n != 0) {
        *n = map.nums.view(n);
    }
}

#[cfg(test)]
fn map_rpr(map: &GlossaryMap, p: &mut RunProps) {
    if let Some(s) = &mut p.style {
        *s = map.styles.view(s);
    }
}

/// `xml` with every `w:pStyle`, `w:rStyle` and `w:tblStyle` value through `style` and every `w:numId` (but 0) through
/// `num`; unchanged (borrowed) when nothing maps or it isn't well-formed.
fn remap_xml<'a>(xml: &'a str, style: impl Fn(&str) -> String, num: impl Fn(i64) -> i64) -> Cow<'a, str> {
    let Ok(dom) = roxmltree::Document::parse(xml) else { return Cow::Borrowed(xml) };
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    for n in dom.descendants().filter(|n| n.is_element() && n.tag_name().namespace() == Some(W)) {
        let Some(a) = n.attributes().find(|a| a.name() == "val" && a.namespace() == Some(W)) else { continue };
        let new = match n.tag_name().name() {
            "pStyle" | "rStyle" | "tblStyle" => style(a.value()),
            "numId" => match a.value().trim().parse::<i64>() {
                Ok(v) if v != 0 => num(v).to_string(),
                _ => continue,
            },
            _ => continue,
        };
        if new != a.value() {
            edits.push((a.range_value(), super::write::props::esc(&new)));
        }
    }
    if edits.is_empty() {
        return Cow::Borrowed(xml);
    }
    edits.sort_by_key(|(r, _)| r.start);
    let mut out = String::with_capacity(xml.len() + 16 * edits.len());
    let mut at = 0;
    for (r, text) in edits {
        out.push_str(&xml[at..r.start]);
        out.push_str(&text);
        at = r.end;
    }
    out.push_str(&xml[at..]);
    Cow::Owned(out)
}

#[cfg(test)]
/// Adds the glossary's styles and lists to the document's tables and returns how their ids map.
pub fn merge_tables(styles: &mut Styles, numbering: &mut Numbering, glossary_styles: Styles, glossary_numbering: Numbering) -> GlossaryMap {
    let mut map = GlossaryMap::default();
    let fresh = |ids: Vec<i64>, free: &mut dyn Iterator<Item = i64>, m: &mut IdMap<i64>| {
        for (g, id) in ids.into_iter().zip(free) {
            m.insert(g, id);
        }
    };
    let sorted = |mut v: Vec<i64>| {
        v.sort_unstable();
        v
    };
    let mut free = crate::format::FreeIds::new(numbering.abstracts.keys().max().copied(), 0, |id| numbering.abstracts.contains_key(&id));
    fresh(sorted(glossary_numbering.abstracts.keys().copied().collect()), &mut free, &mut map.abstracts);
    let mut free = crate::format::FreeIds::new(numbering.nums.keys().max().copied(), 1, |id| numbering.nums.contains_key(&id));
    fresh(sorted(glossary_numbering.nums.keys().copied().collect()), &mut free, &mut map.nums);

    // Style names compare as names do in the styles part: without case.
    let name = |id: &str, n: &str| if n.is_empty() { id.to_lowercase() } else { n.to_lowercase() };
    let by_name: HashMap<String, String> = styles.by_id.values().map(|s| (name(&s.id, &s.name), s.id.clone())).collect();
    let mut ids: Vec<&String> = glossary_styles.by_id.keys().collect();
    ids.sort();
    let mut own = Vec::new();
    for id in ids {
        let g = &glossary_styles.by_id[id];
        match by_name.get(&name(&g.id, &g.name)) {
            Some(doc_id) => map.styles.insert(g.id.clone(), doc_id.clone()),
            None => {
                let view = if styles.by_id.contains_key(&g.id) { format!("~g~{}", g.id) } else { g.id.clone() };
                map.styles.insert(g.id.clone(), view);
                own.push(g.id.clone());
            }
        }
    }
    for id in &own {
        let mut s = glossary_styles.by_id[id].clone();
        s.id = map.styles.view(&s.id);
        s.based_on = s.based_on.map(|b| map.styles.view(&b));
        s.next = s.next.map(|n| map.styles.view(&n));
        map_ppr(&map, &mut s.base.ppr);
        map_rpr(&map, &mut s.base.rpr);
        s.origin = StyleOrigin::Glossary;
        if s.kind == StyleKind::Paragraph {
            styles.paragraph_order.push(s.id.clone());
        }
        styles.by_id.insert(s.id.clone(), s);
    }
    for (g, mut a) in glossary_numbering.abstracts {
        for l in a.levels.iter_mut().flatten() {
            l.pstyle = l.pstyle.take().map(|s| map.styles.view(&s));
        }
        a.num_style_link = a.num_style_link.map(|s| map.styles.view(&s));
        a.origin = StyleOrigin::Glossary;
        numbering.abstracts.insert(map.abstracts.view(&g), a);
    }
    for (g, mut n) in glossary_numbering.nums {
        n.abstract_id = map.abstracts.view(&n.abstract_id);
        n.origin = StyleOrigin::Glossary;
        numbering.nums.insert(map.nums.view(&g), n);
    }
    map
}

/// Adds the glossary's typed styles and list definitions to the document's, as [`merge_tables`] adds them to the XML
/// path's tables, and returns how their ids map: a style named as one of the document's maps to it, another joins
/// under its own id (`~g~` before it when the document has that id), its base, next style, link, paragraph style, list
/// and character style mapped; the definitions (their style links mapped) and lists join under ids past the document's.
pub fn merge_definitions(styles: &mut StyleSheet, lists: &mut Lists, glossary_styles: &StyleSheet, glossary_lists: &Lists) -> GlossaryMap {
    let mut map = GlossaryMap::default();
    let fresh = |mut ids: Vec<i64>, free: &mut dyn Iterator<Item = i64>, m: &mut IdMap<i64>| {
        ids.sort_unstable();
        for (g, id) in ids.into_iter().zip(free) {
            m.insert(g, id);
        }
    };
    fresh(glossary_lists.defs.keys().map(|k| k.0).collect(), &mut lists.free_def_ids(std::iter::empty()), &mut map.abstracts);
    fresh(glossary_lists.lists.keys().map(|k| k.0).collect(), &mut lists.free_list_ids(std::iter::empty()), &mut map.nums);

    // Style names compare as names do in the styles part: without case
    let name = |s: &crate::format::Style| match s.name.as_deref().filter(|n| !n.is_empty()) {
        Some(n) => n.to_lowercase(),
        None => s.id.to_lowercase(),
    };
    let by_name: HashMap<String, String> = styles.styles.values().map(|e| (name(&e.style), e.style.id.to_string())).collect();
    let mut ids: Vec<&Rc<str>> = glossary_styles.styles.keys().collect();
    ids.sort();
    let mut own = Vec::new();
    for id in ids {
        let g = &glossary_styles.styles[id].style;
        match by_name.get(&name(g)) {
            Some(doc_id) => map.styles.insert(g.id.to_string(), doc_id.clone()),
            None => {
                let view = if styles.styles.contains_key(&g.id) { format!("~g~{}", g.id) } else { g.id.to_string() };
                map.styles.insert(g.id.to_string(), view);
                own.push(id.clone());
            }
        }
    }
    let style = |v: &Rc<str>| -> Rc<str> { map.styles.view(&v.to_string()).into() };
    for id in &own {
        let mut e = glossary_styles.styles[id].clone();
        let s = Rc::make_mut(&mut e.style);
        s.id = style(&s.id);
        s.based_on = s.based_on.as_ref().map(style);
        s.next = s.next.as_ref().map(style);
        s.link = s.link.as_ref().map(style);
        s.format.para.style = s.format.para.style.as_ref().map(style);
        if let Some(ListChoice::In(n)) = &mut s.format.para.list {
            n.0 = map.nums.view(&n.0);
        }
        s.format.char.style = s.format.char.style.as_ref().map(style);
        e.origin = DefinedIn::Glossary;
        if s.kind == crate::format::StyleKind::Paragraph {
            styles.paragraph_order.push(s.id.clone());
        }
        styles.styles.insert(s.id.clone(), e);
    }
    for (g, d) in &glossary_lists.defs {
        let mut d = (**d).clone();
        for l in d.levels.iter_mut().flatten() {
            if l.style.is_some() {
                let l = Rc::make_mut(l);
                l.style = l.style.as_ref().map(style);
            }
        }
        d.num_style_link = d.num_style_link.as_ref().map(style);
        d.style_link = d.style_link.as_ref().map(style);
        d.origin = DefinedIn::Glossary;
        d.id = ListDefId(map.abstracts.view(&g.0));
        lists.defs.insert(d.id, Rc::new(d));
    }
    for (g, n) in &glossary_lists.lists {
        let mut n = (**n).clone();
        n.def = n.def.map(|d| ListDefId(map.abstracts.view(&d.0)));
        n.origin = DefinedIn::Glossary;
        n.id = ListId(map.nums.view(&g.0));
        lists.lists.insert(n.id, Rc::new(n));
    }
    map
}

/// The gallery a `w:gallery` value names.
pub fn gallery(v: &str) -> Gallery {
    match v {
        "placeholder" => Gallery::Placeholder,
        "autoTxt" => Gallery::AutoText,
        _ => match v.strip_prefix("custom").and_then(|n| n.parse::<u8>().ok()) {
            Some(n @ 1..=5) => Gallery::Custom(n),
            _ => Gallery::Other(v.to_string()),
        },
    }
}

/// The `w:gallery` value of `g`.
pub fn gallery_xml(g: &Gallery) -> String {
    match g {
        Gallery::Placeholder => "placeholder".into(),
        Gallery::AutoText => "autoTxt".into(),
        Gallery::Custom(n) => format!("custom{n}"),
        Gallery::Other(v) => v.clone(),
    }
}

/// Whether a gallery control naming gallery `name` (as Word's Content Control Properties name it: `Quick
/// Parts`, `AutoText`, `Cover Pages`, ..., `Custom 1`) offers building blocks of gallery `g`: its built-in and
/// custom ones, `Custom 1` to `Custom 5` their own.
pub fn gallery_named(g: &Gallery, name: &str) -> bool {
    let v = gallery_xml(g);
    let base = v.strip_prefix("cust").filter(|_| !matches!(g, Gallery::Custom(_))).map_or(v.as_str(), |b| b);
    let want: &[&str] = match name.trim() {
        "Quick Parts" => &["docParts", "QuickParts"],
        "AutoText" => &["autoTxt", "AutoTxt"],
        "Cover Pages" => &["coverPg", "CoverPg"],
        "Equations" => &["eq", "Eq"],
        "Footers" => &["ftrs", "Ftrs"],
        "Headers" => &["hdrs", "Hdrs"],
        "Page Numbers" => &["pgNum", "PgNum"],
        "Page Numbers (Top of Page)" => &["pgNumT", "PgNumT"],
        "Page Numbers (Bottom of Page)" => &["pgNumB", "PgNumB"],
        "Page Numbers (Margins)" => &["pgNumMargins", "PgNumMargins"],
        "Tables" => &["tbls", "Tbls"],
        "Table of Contents" => &["tblOfContents", "TblOfContents"],
        "Text Boxes" => &["txtBox", "TxtBox"],
        "Watermarks" => &["watermarks", "Watermarks"],
        "Bibliographies" => &["bib", "Bib"],
        "" => return true,
        other => return other.strip_prefix("Custom ").and_then(|n| n.parse::<u8>().ok()).is_some_and(|n| *g == Gallery::Custom(n)),
    };
    want.contains(&base)
}

/// A `w:docPart`'s properties: name, category, gallery and guid. `None` when it has no name.
pub(super) fn part_props(part: Node) -> Option<(String, String, Gallery, Option<String>)> {
    let pr = child(part, "docPartPr")?;
    let name = child(pr, "name").and_then(val)?.to_string();
    let category = child(pr, "category");
    let category_name = category.and_then(|c| child(c, "name")).and_then(val).unwrap_or("").to_string();
    let gallery = self::gallery(category.and_then(|c| child(c, "gallery")).and_then(val).unwrap_or(""));
    let guid = child(pr, "guid").and_then(val).map(str::to_string);
    Some((name, category_name, gallery, guid))
}

#[cfg(test)]
mod tests {
    use super::super::model::*;
    use crate::docx::origin::ParagraphOrigin;

    fn fixture() -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/editor/FX-SUBTEMPLATES.docx");
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn paras(blocks: &[Block]) -> Vec<&Paragraph> {
        let mut out = Vec::new();
        for b in blocks {
            match b {
                Block::Para(p) => out.push(p),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).for_each(|c| out.extend(paras(&c.blocks))),
            }
        }
        out
    }

    fn text(p: &Paragraph) -> String {
        p.inlines.iter().filter_map(|i| if let Inline::Text(s, _) = i { Some(s.as_str()) } else { None }).collect()
    }

    fn first_run(p: &Paragraph) -> &Run {
        p.inlines.iter().find_map(|i| if let Inline::Text(_, r) = i { Some(r) } else { None }).expect("a text run")
    }

    #[test]
    fn reads_building_blocks_with_their_properties() {
        let (doc, docx) = super::super::read_editable(&fixture()).unwrap();
        let g = doc.glossary.as_ref().expect("a glossary");
        let names: Vec<(&str, &str)> = g.parts.iter().map(|b| (b.name.as_str(), b.category.as_str())).collect();
        assert_eq!(
            names,
            [
                ("Violation", "Sub-templates"),
                ("FeeRow", "Sub-templates"),
                ("Appeals notice", "Sub-templates"),
                ("Cycle-A", "Sub-templates"),
                ("Cycle-B", "Sub-templates"),
                ("Greeting", "General")
            ]
        );
        assert_eq!(g.parts[0].gallery, Gallery::Custom(1));
        assert_eq!(g.parts[5].gallery, Gallery::AutoText);
        assert!(g.parts.iter().all(|b| b.editable && b.state == PartState::AsRead));
        assert_eq!(g.find("Violation", "Sub-templates", None), Some(0));
        assert_eq!(g.find("violation", "Sub-templates", None), None);
        let src = docx.source.as_ref().and_then(|s| s.glossary.as_ref()).expect("the glossary as read");
        assert_eq!(src.parts.len(), 6);
        assert!(src.xml[src.parts[1].0.clone()].contains("FeeRow"));
    }

    #[test]
    fn body_styles_resolve_by_name_with_the_document_first() {
        let (doc, _) = super::super::read_editable(&fixture()).unwrap();
        let g = doc.glossary.as_ref().unwrap();
        let res = doc.definitions.as_ref().unwrap();
        let body = paras(&g.parts[0].body);
        // Heading 1 is in both parts: the document's (16pt), not the glossary's (24pt).
        assert_eq!(body[0].style.style_id.as_deref(), Some("Heading1"));
        assert_eq!(first_run(body[0]).size, 16.0);
        // Notice is only the glossary's: its own definition, kept under its id.
        assert_eq!(body[1].style.style_id.as_deref(), Some("Notice"));
        assert!(first_run(body[1]).italic);
        let sheet = &res.cascade().styles;
        assert_eq!(sheet.styles["Notice"].origin, crate::format::DefinedIn::Glossary);
        assert_eq!(sheet.styles["Heading1"].origin, crate::format::DefinedIn::Document);
        // The glossary's Header is another style than the document's Header: it moves to a free id.
        assert_eq!(g.map.styles.view(&"Header".to_string()), "~g~Header");
        assert_eq!(g.map.styles.glossary(&"~g~Header".to_string()), "Header");
        let fee = paras(&g.parts[1].body);
        assert_eq!(fee[1].style.style_id.as_deref(), Some("~g~Header"));
        assert_eq!(sheet.get("Header").and_then(|s| s.name.as_deref()), Some("header"));
    }

    #[test]
    fn body_lists_pictures_revisions_and_comments_are_read() {
        let (doc, docx) = super::super::read_editable(&fixture()).unwrap();
        let g = doc.glossary.as_ref().unwrap();
        let body = paras(&g.parts[0].body);
        let labels: Vec<&str> = body[2..4].iter().map(|p| p.list.as_ref().map_or("", |l| l.text.as_str())).collect();
        assert_eq!(labels, ["1.", "2."]);
        // The glossary's list 1 is held past the document's lists.
        assert_ne!(g.map.nums.view(&1), 1);
        let picture = body[5].inlines.iter().find_map(|i| if let Inline::Picture(p, _) = i { p.image } else { None }).expect("a picture");
        assert!(doc.images.get(picture).unwrap().starts_with(b"\x89PNG"));
        assert!(text(body[1]).contains("again"));
        let inserted = body[1].inlines.iter().any(|i| matches!(i, Inline::Text(s, r) if s.contains("again") && r.rev.ins.is_some()));
        assert!(inserted, "the tracked insertion is a revision");
        // The comment is the glossary's own: its markers aren't orphans, and they stay in the paragraph's source.
        assert_eq!(docx.diagnostics.count(super::super::diagnostics::WarningCode::CommentReferenceOrphan), 0);
        let src = body[1].src().expect("a source");
        let xml = &docx.source.as_ref().unwrap().glossary.as_ref().unwrap().xml;
        assert!(src.ranges.iter().any(|r| xml[r.clone()].contains("commentReference")));
    }

    #[test]
    fn a_part_without_a_name_is_skipped_with_a_warning() {
        let bytes = fixture();
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
        let mut out = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        for i in 0..zip.len() {
            let mut f = zip.by_index(i).unwrap();
            let name = f.name().unwrap().to_string();
            let mut data = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut data).unwrap();
            if name == "word/glossary/document.xml" {
                data = String::from_utf8(data).unwrap().replacen(r#"<w:name w:val="FeeRow"/>"#, "", 1).into_bytes();
            }
            out.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
            std::io::Write::write_all(&mut out, &data).unwrap();
        }
        let (doc, docx) = super::super::read_editable(&out.finish().unwrap().into_inner()).unwrap();
        let g = doc.glossary.as_ref().unwrap();
        assert_eq!(g.parts.len(), 5);
        assert!(g.parts.iter().all(|b| b.name != "FeeRow"));
        assert_eq!(docx.diagnostics.count(super::super::diagnostics::WarningCode::GlossaryUnreadable), 1);
    }

    #[test]
    fn a_glossary_styles_link_and_list_style_link_follow_its_moved_ids() {
        use crate::docx::definitions::{ListHolders, StyleHolders};
        use crate::docx::list_xml::NumberingXml;
        use crate::docx::style_xml::StylesPart;
        let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
        let doc = format!(
            r#"<w:styles {w}><w:style w:type="character" w:styleId="NoteChar"><w:name w:val="Doc Char"/></w:style><w:style w:type="numbering" w:styleId="Steps"><w:name w:val="Doc Steps"/></w:style></w:styles>"#
        );
        let glossary = format!(
            r#"<w:styles {w}><w:style w:type="paragraph" w:styleId="Note"><w:name w:val="Note"/><w:link w:val="NoteChar"/></w:style><w:style w:type="character" w:styleId="NoteChar"><w:name w:val="Note Char"/><w:link w:val="Note"/></w:style><w:style w:type="numbering" w:styleId="Steps"><w:name w:val="Glossary Steps"/></w:style></w:styles>"#
        );
        let numbering = format!(r#"<w:numbering {w}><w:abstractNum w:abstractNumId="0"><w:styleLink w:val="Steps"/></w:abstractNum></w:numbering>"#);
        let mut sheet = StyleHolders::parse(Some(&doc)).sheet;
        let mut lists = ListHolders::parse(None).lists();
        let g = StyleHolders::parse(Some(&glossary)).sheet;
        super::merge_definitions(&mut sheet, &mut lists, &g, &ListHolders::parse(Some(&numbering)).lists());
        assert_eq!(sheet.get("Note").and_then(|s| s.link.as_deref()), Some("~g~NoteChar"));
        assert_eq!(sheet.get("~g~NoteChar").and_then(|s| s.link.as_deref()), Some("Note"));
        let def = lists.defs.values().next().expect("the glossary's definition");
        assert_eq!(def.style_link.as_deref(), Some("~g~Steps"));
    }

    #[test]
    fn a_glossary_past_the_highest_list_ids_takes_the_lowest_free() {
        use crate::document::paragraph::ListId;
        use crate::docx::definitions::{ListHolders, StyleHolders};
        use crate::docx::list_xml::NumberingXml;
        use crate::docx::style_xml::StylesPart;
        use crate::docx::styles::Styles;
        use crate::format::ListDefId;
        let w = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;
        let max = i64::MAX;
        let doc = format!(
            r#"<w:numbering {w}><w:abstractNum w:abstractNumId="0"/><w:abstractNum w:abstractNumId="{max}"/><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="{max}"><w:abstractNumId w:val="{max}"/></w:num></w:numbering>"#
        );
        let glossary = format!(
            r#"<w:numbering {w}><w:abstractNum w:abstractNumId="0"/><w:abstractNum w:abstractNumId="1"/><w:num w:numId="1"><w:abstractNumId w:val="0"/></w:num><w:num w:numId="2"><w:abstractNumId w:val="1"/></w:num></w:numbering>"#
        );
        let mut sheet = StyleHolders::parse(None).sheet;
        let mut lists = ListHolders::parse(Some(&doc)).lists();
        let map = super::merge_definitions(&mut sheet, &mut lists, &StyleHolders::parse(None).sheet, &ListHolders::parse(Some(&glossary)).lists());
        assert_eq!([0, 1].map(|g| map.abstracts.view(&g)), [1, 2]);
        assert_eq!([1, 2].map(|g| map.nums.view(&g)), [2, 3]);
        assert_eq!(lists.defs.len(), 4);
        assert_eq!(lists.lists.get(&ListId(max)).and_then(|l| l.def), Some(ListDefId(max)), "the document's own list stays");
        assert_eq!(lists.lists.get(&ListId(3)).and_then(|l| l.def), Some(ListDefId(2)));

        let colours = crate::docx::props::ThemeColours::default();
        let mut numbering = super::Numbering::parse(Some(&doc), &colours);
        let map = super::merge_tables(&mut Styles::default(), &mut numbering, Styles::default(), super::Numbering::parse(Some(&glossary), &colours));
        assert_eq!(([0, 1].map(|g| map.abstracts.view(&g)), [1, 2].map(|g| map.nums.view(&g))), ([1, 2], [2, 3]), "the XML path's alike");
    }
}
