//! The glossary part on save: building blocks edited since reading patched into the part as read, ones made
//! appended, ones removed taken out, renamed ones' names changed. Building blocks no edit touched keep their bytes.
//! A document without a glossary part gets one when its first building block is made.

use super::*;

/// The glossary part's main XML type and relationship.
const GLOSSARY_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document.glossary+xml";
const GLOSSARY_REL: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/glossaryDocument";

/// The glossary part's new XML (with its relationship and content type when the part is new), when a building block
/// changed. Pushes onto `parts`.
pub(super) fn write(doc: &Document, src: &Source, parts: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let Some(g) = &doc.glossary else { return Ok(()) };
    match &src.glossary {
        Some(gs) => {
            if let Some(xml) = patched(doc, src, g, gs)? {
                parts.push((gs.part.clone(), super::super::glossary::to_glossary_xml(&g.map, &xml).into_owned().into_bytes()));
            }
        }
        None => {
            let made: Vec<&BuildingBlock> = g.parts.iter().filter(|b| b.state == PartState::Added).collect();
            if made.is_empty() {
                return Ok(());
            }
            let shell = format!(
                r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:glossaryDocument xmlns:w="{W}" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><w:docParts></w:docParts></w:glossaryDocument>"#
            );
            let mut text = String::new();
            let dom = roxmltree::Document::parse(&shell).map_err(|e| e.to_string())?;
            for (n, b) in made.iter().enumerate() {
                let body = new_blocks_xml(&shell, &b.body, &doc.controls, &doc.people, &super::colours_of(doc))?;
                text.push_str(&part_xml_of("w:", b, n, &with_section(body, b, dom.root_element())));
            }
            let xml = shell.replace("<w:docParts></w:docParts>", &format!("<w:docParts>{text}</w:docParts>"));
            // Beside the main part.
            let name = match src.main.rsplit_once('/') {
                Some((dir, _)) => format!("{dir}/glossary/document.xml"),
                None => "glossary/document.xml".to_string(),
            };
            let name = package::free_name(&src.package, parts, &name)?;
            package::set(parts, &name, super::super::glossary::to_glossary_xml(&g.map, &xml).into_owned().into_bytes());
            package::add_part(&src.package, parts, &src.main, &name, GLOSSARY_TYPE, GLOSSARY_REL)?;
            definitions(doc, &g.map, &src.package, parts, &name)?;
        }
    }
    Ok(())
}

/// The glossary part's main namespaces, as a new part declares them.
const GLOSSARY_NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

/// A new glossary part `glossary`'s styles and numbering parts, when the document's definitions hold the glossary's own
/// (its styles, list definitions and lists, and styles it names as the document's under ids of its own): each style
/// under the id the glossary's parts write it with, the document's own too (those of the glossary's ids aside), so the
/// glossary's bodies resolve with them; the glossary's list definitions and lists, under its ids.
fn definitions(
    doc: &Document,
    map: &super::super::glossary::GlossaryMap,
    package: &[u8],
    parts: &mut Vec<(String, Vec<u8>)>,
    glossary: &str,
) -> Result<(), String> {
    use crate::docx::list_xml::ListXml;
    use crate::docx::style_xml::StyleXml;
    use crate::format::{DefinedIn, ListChoice, ListDefDirect, ListDefId, ListDirect, StyleDef};
    let Some(res) = doc.definitions.as_deref() else { return Ok(()) };
    let c = res.cascade();
    let own = |o: DefinedIn| o == DefinedIn::Glossary;
    let mapped = map.styles.pairs().next().is_some() || map.nums.pairs().next().is_some() || map.abstracts.pairs().next().is_some();
    let held = c.styles.styles.values().any(|e| own(e.origin))
        || c.lists.defs.values().any(|d| own(d.origin))
        || c.lists.lists.values().any(|l| own(l.origin));
    if !held && !mapped {
        return Ok(());
    }
    let style = |v: &Rc<str>| -> Rc<str> { map.styles.glossary(&v.to_string()).into() };
    let num = |v: i64| map.nums.glossary(&v);
    let def = |v: ListDefId| ListDefId(map.abstracts.glossary(&v.0));
    let root = format!("<w:styles {GLOSSARY_NS}>");
    let cx = Cx::of_xml(&root);
    let colours = c.colours;
    // The glossary's own styles first: a document style the glossary writes under the same id gives way
    let mut entries: Vec<&crate::format::StyleEntry> = c.styles.styles.values().collect();
    entries.sort_by(|a, b| (!own(a.origin), &a.style.id).cmp(&(!own(b.origin), &b.style.id)));
    let mut ids: std::collections::HashSet<Rc<str>> = std::collections::HashSet::new();
    let mut styles: Vec<(Rc<str>, String)> = Vec::new();
    for e in entries {
        let mut s = (*e.style).clone();
        s.id = style(&s.id);
        if !ids.insert(s.id.clone()) {
            continue;
        }
        s.based_on = s.based_on.as_ref().map(style);
        s.next = s.next.as_ref().map(style);
        s.link = s.link.as_ref().map(style);
        s.format.para.style = s.format.para.style.as_ref().map(style);
        if let Some(ListChoice::In(n)) = &mut s.format.para.list {
            n.0 = num(n.0);
        }
        s.format.char.style = s.format.char.style.as_ref().map(style);
        styles.push((s.id.clone(), StyleDef::typed(Rc::new(s)).xml(&colours, &cx).into_owned()));
    }
    styles.sort_by(|a, b| a.0.cmp(&b.0));
    let body: String = styles.into_iter().map(|(_, x)| x).collect();
    let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{root}{body}</w:styles>");
    let dir = glossary.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
    let name = package::free_name(package, parts, &format!("{dir}styles.xml"))?;
    package::set(parts, &name, xml.into_bytes());
    package::add_part(package, parts, glossary, &name, super::styles::STYLES_TYPE, super::styles::STYLES_REL)?;
    // The glossary's list definitions, then its lists
    let root = format!("<w:numbering {GLOSSARY_NS}>");
    let cx = Cx::of_xml(&root);
    let mut defs: Vec<_> = c.lists.defs.values().filter(|d| own(d.origin)).collect();
    defs.sort_by_key(|d| def(d.id).0);
    let mut lists: Vec<_> = c.lists.lists.values().filter(|l| own(l.origin)).collect();
    lists.sort_by_key(|l| num(l.id.0));
    if defs.is_empty() && lists.is_empty() {
        return Ok(());
    }
    let mut body = String::new();
    for d in defs {
        let mut d = (**d).clone();
        d.id = def(d.id);
        for l in d.levels.iter_mut().flatten() {
            if l.style.is_some() {
                let l = Rc::make_mut(l);
                l.style = l.style.as_ref().map(style);
            }
        }
        d.num_style_link = d.num_style_link.as_ref().map(style);
        d.style_link = d.style_link.as_ref().map(style);
        body.push_str(&ListDefDirect::typed(Rc::new(d)).xml(&colours, &cx));
    }
    for l in lists {
        let mut l = (**l).clone();
        l.id = crate::document::paragraph::ListId(num(l.id.0));
        l.def = l.def.map(def);
        body.push_str(&ListDirect::typed(Rc::new(l)).xml(&colours, &cx));
    }
    let xml = format!("<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n{root}{body}</w:numbering>");
    let name = package::free_name(package, parts, &format!("{dir}numbering.xml"))?;
    package::set(parts, &name, xml.into_bytes());
    package::add_part(package, parts, glossary, &name, super::numbering::NUMBERING_TYPE, super::numbering::NUMBERING_REL)?;
    Ok(())
}

/// A building block's `w:docPart` with body XML `body`; `n` makes its guid when it has none.
fn part_xml_of(w: &str, b: &BuildingBlock, n: usize, body: &str) -> String {
    let esc = props::esc;
    let guid = b.guid.clone().unwrap_or_else(|| {
        let h = b
            .name
            .bytes()
            .chain(b.category.bytes())
            .fold(0xcbf2_9ce4_8422_2325u64 ^ n as u64, |h, c| (h ^ u64::from(c)).wrapping_mul(0x100_0000_01b3));
        format!(
            "{{{:08X}-{:04X}-4{:03X}-8{:03X}-{:012X}}}",
            h >> 32,
            (h >> 16) & 0xFFFF,
            (h >> 4) & 0xFFF,
            h & 0xFFF,
            h.rotate_left(17) & 0xFFFF_FFFF_FFFF
        )
    });
    format!(
        "<{w}docPart><{w}docPartPr><{w}name {w}val=\"{}\"/><{w}category><{w}name {w}val=\"{}\"/><{w}gallery {w}val=\"{}\"/></{w}category>\
         <{w}behaviors><{w}behavior {w}val=\"content\"/></{w}behaviors><{w}guid {w}val=\"{}\"/></{w}docPartPr><{w}docPartBody>{body}</{w}docPartBody></{w}docPart>",
        esc(&b.name),
        esc(&b.category),
        esc(&crate::docx::glossary::gallery_xml(&b.gallery)),
        esc(&guid)
    )
}

/// `body`, a new building block `b`'s body XML, ending with the section settings it holds, declaring the bindings
/// they use that the part's root `root` doesn't bind alike.
fn with_section(mut body: String, b: &BuildingBlock, root: roxmltree::Node) -> String {
    if let Some(s) = &b.section {
        let decls: Vec<(String, String)> = s
            .bindings
            .iter()
            .filter(|(p, u)| root.lookup_namespace_uri((!p.is_empty()).then_some(&**p)) != Some(&**u))
            .map(|(p, u)| (p.to_string(), u.to_string()))
            .collect();
        body.push_str(&crate::docx::foreign::declaring(s, &decls).map_or_else(|| s.payload.to_string(), |d| d.payload.to_string()));
    }
    body
}

/// The glossary part as read with the edits made since, or `None` when nothing changed.
fn patched(doc: &Document, src: &Source, g: &Glossary, gs: &GlossarySource) -> Result<Option<String>, String> {
    let dom = roxmltree::Document::parse(&gs.xml).map_err(|e| e.to_string())?;
    let w = match dom.root_element().lookup_prefix(W) {
        Some(p) if !p.is_empty() => format!("{p}:"),
        _ => String::new(),
    };
    let mut splices: Vec<Splice> = Vec::new();
    let mut lists: Vec<(&[Block], &[Block])> = Vec::new();
    // Building blocks as read pair up with the glossary's first parts, in order.
    for ((range, orig), b) in gs.parts.iter().zip(&g.parts) {
        if b.state == PartState::Removed {
            splices.push((range.clone(), String::new()));
            continue;
        }
        lists.push((orig.as_slice(), b.body.as_slice()));
        let name = dom
            .descendants()
            .find(|n| n.range() == *range)
            .and_then(|n| child(n, "docPartPr"))
            .and_then(|n| child(n, "name"))
            .and_then(|n| n.attributes().find(|a| a.name() == "val" && a.namespace() == Some(W)));
        if let Some(a) = name.filter(|a| a.value() != b.name) {
            splices.push((a.range_value(), props::esc(&b.name)));
        }
    }
    let mut text = String::new();
    for (n, b) in g.parts.iter().enumerate().skip(gs.parts.len()).filter(|(_, b)| b.state == PartState::Added) {
        let body = new_blocks_xml(&gs.xml, &b.body, &doc.controls, &doc.people, &super::colours_of(doc))?;
        text.push_str(&part_xml_of(&w, b, n, &with_section(body, b, dom.root_element())));
    }
    if !text.is_empty() {
        let list = dom.descendants().find(|n| is_w(*n, "docParts")).ok_or("a glossary without its parts list")?;
        let r = list.range();
        let close = gs.xml[..r.end].rfind("</").filter(|&c| c > r.start).ok_or("a self-closed parts list")?;
        splices.push((close..close, text));
    }
    let (orig, now): (Vec<&[Block]>, Vec<&[Block]>) = lists.iter().copied().unzip();
    part_xml_with(
        &gs.xml,
        &boxes(&orig, &now),
        &lists,
        &splices,
        &super::SectionEdits::default(),
        &doc.controls,
        &gone_controls(doc, src),
        &doc.people,
        &super::colours_of(doc),
    )
}

#[cfg(test)]
mod tests {
    use super::super::super::*;
    use std::io::Read;

    fn fixture() -> Vec<u8> {
        let p = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/editor/FX-SUBTEMPLATES.docx");
        std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))
    }

    fn entries(bytes: &[u8]) -> Vec<(String, Vec<u8>)> {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
        (0..z.len())
            .map(|i| {
                let mut f = z.by_index(i).unwrap();
                let mut data = Vec::new();
                f.read_to_end(&mut data).unwrap();
                (f.name().unwrap().to_string(), data)
            })
            .collect()
    }

    fn doc_part<'a>(xml: &'a str, name: &str) -> &'a str {
        let at = xml.find(&format!("w:val=\"{name}\"")).unwrap();
        let start = xml[..at].rfind("<w:docPart>").unwrap();
        let end = at + xml[at..].find("</w:docPart>").unwrap() + "</w:docPart>".len();
        &xml[start..end]
    }

    #[test]
    fn a_new_glossary_takes_a_part_name_no_part_has() {
        let held = b"<x/>".to_vec();
        let bytes =
            write::repackage(&blank::blank_docx(), &[("word/glossary/document.xml".into(), held.clone())], zip::CompressionMethod::Deflated).unwrap();
        let (mut doc, docx) = read_editable(&bytes).unwrap();
        let block = BuildingBlock {
            name: "Note".into(),
            category: "General".into(),
            gallery: Gallery::Custom(1),
            guid: None,
            body: Vec::new(),
            state: PartState::Added,
            editable: true,
            section: None,
        };
        doc.glossary = Some(Glossary { parts: vec![block], ..Default::default() });
        let saved = write::save(&doc, &docx).unwrap();
        let files = entries(&saved);
        assert_eq!(files.iter().find(|(n, _)| n == "word/glossary/document.xml").map(|(_, d)| d), Some(&held), "the other part is kept");
        assert!(files.iter().any(|(n, _)| n == "word/glossary/document2.xml"));
        let (again, _) = read_editable(&saved).unwrap();
        assert_eq!(again.glossary.as_ref().map(|g| g.parts.len()), Some(1));
    }

    #[test]
    fn an_unedited_glossary_saves_as_read() {
        let bytes = fixture();
        let (doc, docx) = read_editable(&bytes).unwrap();
        assert_eq!(write::save(&doc, &docx).unwrap(), bytes);
    }

    #[test]
    fn an_edited_body_changes_only_its_building_block() {
        let bytes = fixture();
        let (mut doc, docx) = read_editable(&bytes).unwrap();
        let g = doc.glossary.as_mut().unwrap();
        let Block::Para(p) = &mut g.parts[0].body[0] else { panic!("a paragraph") };
        let Some(Inline::Text(t, _)) = p.inlines.iter_mut().find(|i| matches!(i, Inline::Text(..))) else { panic!("text") };
        *t = "Violation record".into();
        let saved = write::save(&doc, &docx).unwrap();
        let (before, after) = (entries(&bytes), entries(&saved));
        assert_eq!(before.len(), after.len());
        for ((n1, d1), (n2, d2)) in before.iter().zip(&after) {
            assert_eq!(n1, n2);
            if n1 != "word/glossary/document.xml" {
                assert_eq!(d1, d2, "{n1} changed");
            }
        }
        let old = String::from_utf8(before.iter().find(|(n, _)| n == "word/glossary/document.xml").unwrap().1.clone()).unwrap();
        let new = String::from_utf8(after.iter().find(|(n, _)| n == "word/glossary/document.xml").unwrap().1.clone()).unwrap();
        let violation = doc_part(&new, "Violation");
        assert!(violation.contains("Violation record"));
        assert!(violation.contains(r#"<w:pStyle w:val="Heading1"/>"#));
        // Everything outside Violation's building block is as read, ids included.
        assert_eq!(new.replace(violation, ""), old.replace(doc_part(&old, "Violation"), ""));
        assert!(!new.contains("~g~"));
        assert_eq!(doc_part(&new, "Greeting"), doc_part(&old, "Greeting"));
        // It reads back with the edit.
        let (again, _) = read_editable(&saved).unwrap();
        let Block::Para(p) = &again.glossary.as_ref().unwrap().parts[0].body[0] else { panic!("a paragraph") };
        assert!(p.inlines.iter().any(|i| matches!(i, Inline::Text(s, _) if s == "Violation record")));
    }
}

#[cfg(test)]
mod editing_tests {
    use crate::api::command::{Command, SubTemplateName};
    use crate::docx::{Block, Inline};
    use crate::editing::tests::{fonts, open};

    fn glossary_xml(bytes: &[u8]) -> String {
        let mut z = zip::ZipArchive::new(std::io::Cursor::new(bytes.to_vec())).unwrap();
        let mut f = z.by_name("word/glossary/document.xml").unwrap();
        let mut s = String::new();
        std::io::Read::read_to_string(&mut f, &mut s).unwrap();
        s
    }

    fn violation(xml: &str) -> &str {
        let at = xml.find(r#"w:val="Violation""#).unwrap();
        let start = xml[..at].rfind("<w:docPart>").unwrap();
        &xml[start..at + xml[at..].find("</w:docPart>").unwrap()]
    }

    fn edit(e: &mut crate::editing::Editor, name: &str) {
        e.execute(crate::editing::sub_templates::rules("SUBTEMPLATE", "Sub-templates"), fonts());
        e.execute(Command::EditSubTemplate(SubTemplateName { name: name.into(), category: None }), fonts());
    }

    #[test]
    fn edits_on_a_sub_template_save_into_its_building_block() {
        let mut e = open("FX-SUBTEMPLATES.docx");
        let before = crate::docx::write::save(e.document(), e.docx()).unwrap();
        edit(&mut e, "Violation");
        // A new paragraph at the end of the second paragraph (its comment is in the first).
        let Block::Para(p) = &e.document().glossary.as_ref().unwrap().parts[0].body[2] else { panic!("a paragraph") };
        let para = crate::layout::ParaId(p.id);
        e.select_range(para, crate::layout::Unit(100), crate::layout::Unit(100), fonts());
        e.execute(Command::InsertParagraph, fonts());
        e.execute(Command::InsertText("Added line".into()), fonts());
        e.execute(Command::CloseSubTemplate, fonts());
        let saved = crate::docx::write::save(e.document(), e.docx()).unwrap();
        let (old, new) = (glossary_xml(&before), glossary_xml(&saved));
        assert!(violation(&new).contains("Added line"));
        // The other building blocks are as read, and Violation's comment markers stay.
        assert_eq!(new.replace(violation(&new), ""), old.replace(violation(&old), ""));
        assert!(violation(&new).contains("commentReference"));
        let (again, _) = crate::docx::read_editable(&saved).unwrap();
        let body = &again.glossary.as_ref().unwrap().parts[0].body;
        assert!(body.iter().any(|b| matches!(b, Block::Para(p) if p.inlines.iter().any(|i| matches!(i, Inline::Text(s, _) if s == "Added line")))));
    }

    #[test]
    fn tracked_edits_on_a_sub_template_are_revisions_in_its_body() {
        let mut e = open("FX-SUBTEMPLATES.docx");
        edit(&mut e, "Appeals notice");
        e.execute(Command::SetTrackChanges(true), fonts());
        e.execute(Command::InsertText("Note: ".into()), fonts());
        let saved = crate::docx::write::save(e.document(), e.docx()).unwrap();
        let xml = glossary_xml(&saved);
        let at = xml.find(r#"w:val="Appeals notice""#).unwrap();
        let part = &xml[at..at + xml[at..].find("</w:docPart>").unwrap()];
        assert!(part.contains("<w:ins ") && part.contains("Note: "), "{part}");
    }
}

#[cfg(test)]
mod review_tests {
    use crate::api::command::{Command, SubTemplateName};
    use crate::editing::tests::{fonts, open};

    #[test]
    fn a_bodys_revisions_are_reviewed_while_it_is_edited() {
        let mut e = open("FX-SUBTEMPLATES.docx");
        e.execute(crate::editing::sub_templates::rules("SUBTEMPLATE", "Sub-templates"), fonts());
        e.execute(Command::EditSubTemplate(SubTemplateName { name: "Violation".into(), category: None }), fonts());
        e.execute(Command::AcceptAllRevisions(Default::default()), fonts());
        e.execute(Command::CloseSubTemplate, fonts());
        let saved = crate::docx::write::save(e.document(), e.docx()).unwrap();
        let (again, _) = crate::docx::read_editable(&saved).unwrap();
        let body = &again.glossary.as_ref().unwrap().parts[0].body;
        let tracked =
            body.iter().any(|b| matches!(b, crate::docx::Block::Para(p) if p.inlines.iter().any(|i| i.run().is_some_and(|r| r.rev.ins.is_some()))));
        assert!(!tracked, "the insertion in Violation was accepted");
        let text: String = format!("{body:?}");
        assert!(text.contains("again"), "accepting kept the inserted text");
    }
}
