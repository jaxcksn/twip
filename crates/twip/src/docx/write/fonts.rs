//! Font renames

use std::io::Cursor;

use crate::docx::Session;
use crate::docx::font_table::FontRename;

/// The style, numbering, theme and font table parts with the session's font renames applied, added to `parts`.
pub(super) fn font_renames(session: &Session, src: &crate::docx::model::Source, parts: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    if session.font_renames.is_empty() {
        return Ok(());
    }
    let mut zin = zip::ZipArchive::new(Cursor::new(&src.package[..])).map_err(|e| e.to_string())?;
    let mut read = |parts: &[(String, Vec<u8>)], n: &str| -> Result<Option<String>, String> {
        if let Some((_, b)) = parts.iter().find(|(m, _)| m == n) {
            return String::from_utf8(b.clone()).map(Some).map_err(|e| e.to_string());
        }
        let Ok(f) = zin.by_name(n) else { return Ok(None) };
        crate::docx::package::text(f, n).map(Some)
    };
    let main = src.main.clone();
    let (dir, file) = main.rsplit_once('/').unwrap_or(("", &main));
    let rels_name = if dir.is_empty() { format!("_rels/{file}.rels") } else { format!("{dir}/_rels/{file}.rels") };
    let rels = read(parts, &rels_name)?.ok_or("no main part relationships")?;
    for kind in ["styles", "numbering", "theme", "fontTable"] {
        let Some(name) = target(&rels, kind, dir) else { continue };
        let Some(xml) = read(parts, &name)? else { continue };
        let out = match kind {
            "theme" => rewrite(&xml, &["latin", "ea", "cs", "font"], &["typeface"], &session.font_renames, |_| false),
            "fontTable" => {
                let names: Vec<String> = roxmltree::Document::parse(&xml)
                    .map(|d| {
                        d.descendants()
                            .filter(|n| n.has_tag_name("font"))
                            .filter_map(|n| n.attributes().find(|a| a.name() == "name").map(|a| a.value().to_lowercase()))
                            .collect()
                    })
                    .unwrap_or_default();
                // An entry for the new name already: the old entry stays as it is.
                rewrite(&xml, &["font"], &["name"], &session.font_renames, |to| names.contains(&to.to_lowercase()))
            }
            _ => rewrite(&xml, &["rFonts"], &["ascii", "hAnsi", "eastAsia", "cs"], &session.font_renames, |_| false),
        };
        if out != xml {
            match parts.iter_mut().find(|(m, _)| *m == name) {
                Some(p) => p.1 = out.into_bytes(),
                None => parts.push((name, out.into_bytes())),
            }
        }
    }
    Ok(())
}

const FONT_TABLE: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/fontTable";

/// A font table part of the document's font descriptions, beside the main part with its relationship and content
/// type, when the package has none (a document read from no package): a package read with one keeps it, and its
/// descriptions are that part's.
pub(super) fn font_table_part(
    doc: &crate::docx::Document,
    src: &crate::docx::model::Source,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    use crate::docx::package;
    if doc.font_descriptions.is_empty() || package::related(&src.package, parts, &src.main, FONT_TABLE)?.is_some() {
        return Ok(());
    }
    let dir = src.main.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
    let name = package::free_name(&src.package, parts, &format!("{dir}fontTable.xml"))?;
    package::add_part(
        &src.package,
        parts,
        &src.main,
        &name,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.fontTable+xml",
        FONT_TABLE,
    )?;
    package::set(parts, &name, font_table_xml(&doc.font_descriptions).into_bytes());
    Ok(())
}

/// A font table of `fonts`, by name: each family's PANOSE classification, character set, class and pitch, in schema
/// order. The names are the lowercase ones the model holds them by (a family is matched by name whatever its case).
fn font_table_xml(fonts: &std::collections::HashMap<String, crate::docx::font_table::FontDescription>) -> String {
    use crate::docx::font_table::{FontClass, FontPitch};
    use std::fmt::Write;
    let mut names: Vec<&String> = fonts.keys().collect();
    names.sort();
    let mut out = format!(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>{}<w:fonts xmlns:w="{}">"#, "\n", crate::docx::xml::W);
    for name in names {
        let d = &fonts[name];
        let _ = write!(out, r#"<w:font w:name="{}">"#, super::props::esc(name));
        if let Some(p) = d.panose {
            let hex: String = p.iter().map(|b| format!("{b:02X}")).collect();
            let _ = write!(out, r#"<w:panose1 w:val="{hex}"/>"#);
        }
        if let Some(c) = d.charset {
            let _ = write!(out, r#"<w:charset w:val="{c:02X}"/>"#);
        }
        if let Some(c) = d.class {
            let v = match c {
                FontClass::Roman => "roman",
                FontClass::Swiss => "swiss",
                FontClass::Modern => "modern",
                FontClass::Script => "script",
                FontClass::Decorative => "decorative",
                FontClass::Auto => "auto",
            };
            let _ = write!(out, r#"<w:family w:val="{v}"/>"#);
        }
        if let Some(p) = d.pitch {
            let v = match p {
                FontPitch::Fixed => "fixed",
                FontPitch::Variable => "variable",
                FontPitch::Default => "default",
            };
            let _ = write!(out, r#"<w:pitch w:val="{v}"/>"#);
        }
        out.push_str("</w:font>");
    }
    out.push_str("</w:fonts>");
    out
}

/// The part a main-part relationship of `kind` targets, as a package path.
fn target(rels: &str, kind: &str, dir: &str) -> Option<String> {
    let t = rels
        .split("<Relationship ")
        .find(|r| r.contains(&format!("relationships/{kind}\"")))
        .and_then(|r| r.split("Target=\"").nth(1))
        .and_then(|t| t.split('"').next())?;
    Some(match t.strip_prefix('/') {
        Some(abs) => abs.to_string(),
        None if dir.is_empty() => t.to_string(),
        None => format!("{dir}/{t}"),
    })
}

/// `xml` with the attributes `attrs` of the elements `tags` (local names, any prefix) renamed by `renames`, in order.
/// Everything else is kept byte for byte. `keep(to)` leaves a rename to `to` undone.
// shortcut: tags are found by scanning for `<` and `>`; a `>` inside an attribute value or a comment ends the tag
// early. Parse with positions if a part needs it.
fn rewrite(xml: &str, tags: &[&str], attrs: &[&str], renames: &[FontRename], keep: impl Fn(&str) -> bool) -> String {
    let mut out = String::with_capacity(xml.len());
    let mut rest = xml;
    while let Some(lt) = rest.find('<') {
        out.push_str(&rest[..lt]);
        rest = &rest[lt..];
        let end = rest.find('>').map_or(rest.len(), |e| e + 1);
        out.push_str(&rewrite_tag(&rest[..end], tags, attrs, renames, &keep));
        rest = &rest[end..];
    }
    out.push_str(rest);
    out
}

fn rewrite_tag(tag: &str, tags: &[&str], attrs: &[&str], renames: &[FontRename], keep: &impl Fn(&str) -> bool) -> String {
    if tag.starts_with("</") || tag.starts_with("<?") || tag.starts_with("<!") {
        return tag.to_string();
    }
    let name: String = tag[1..].chars().take_while(|c| !c.is_whitespace() && *c != '/' && *c != '>').collect();
    if !tags.contains(&local(&name)) {
        return tag.to_string();
    }
    let mut out = String::with_capacity(tag.len());
    let mut rest = tag;
    while let Some(eq) = rest.find('=') {
        let quote = rest[eq + 1..].chars().next();
        let (Some(q @ ('"' | '\'')), Some(attr)) = (quote, rest[..eq].rsplit(|c: char| c.is_whitespace()).next()) else { break };
        let open = eq + 2;
        let Some(len) = rest[open..].find(q) else { break };
        out.push_str(&rest[..open]);
        let value = &rest[open..open + len];
        let renamed = attrs.contains(&local(attr)).then(|| renamed(&unescape(value), renames)).flatten().filter(|to| !keep(to));
        match renamed {
            Some(to) => out.push_str(&crate::docx::write::props::esc(&to)),
            None => out.push_str(value),
        }
        rest = &rest[open + len..];
    }
    out.push_str(rest);
    out
}

fn local(name: &str) -> &str {
    name.rsplit(':').next().unwrap_or(name)
}

fn unescape(v: &str) -> String {
    v.replace("&quot;", "\"").replace("&apos;", "'").replace("&lt;", "<").replace("&gt;", ">").replace("&amp;", "&")
}

/// `family` after the renames, when one applies.
fn renamed(family: &str, renames: &[FontRename]) -> Option<String> {
    let mut out: Option<String> = None;
    for r in renames {
        if out.as_deref().unwrap_or(family).eq_ignore_ascii_case(&r.from) {
            out = Some(r.to.clone());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_renamed_attribute_values_change() {
        let renames = [FontRename { from: "Calibri".into(), to: "Aptos & Co".into() }];
        let xml = r#"<w:style w:styleId="A"><w:rPr><w:rFonts w:ascii="Calibri" w:hAnsi="calibri" w:eastAsia="MS Gothic"  w:hint='eastAsia'/><w:sz w:val="22"/></w:rPr><w:name w:val="Calibri"/></w:style>"#;
        let out = rewrite(xml, &["rFonts"], &["ascii", "hAnsi", "eastAsia", "cs"], &renames, |_| false);
        assert_eq!(
            out,
            r#"<w:style w:styleId="A"><w:rPr><w:rFonts w:ascii="Aptos &amp; Co" w:hAnsi="Aptos &amp; Co" w:eastAsia="MS Gothic"  w:hint='eastAsia'/><w:sz w:val="22"/></w:rPr><w:name w:val="Calibri"/></w:style>"#
        );
        let theme = r#"<a:minorFont><a:latin typeface="Calibri" panose="020F0502020204030204"/><a:ea typeface=""/></a:minorFont>"#;
        assert_eq!(
            rewrite(theme, &["latin", "ea", "cs", "font"], &["typeface"], &renames, |_| false),
            r#"<a:minorFont><a:latin typeface="Aptos &amp; Co" panose="020F0502020204030204"/><a:ea typeface=""/></a:minorFont>"#
        );
        let chained = [FontRename { from: "A".into(), to: "B".into() }, FontRename { from: "B".into(), to: "C".into() }];
        assert_eq!(renamed("a", &chained).as_deref(), Some("C"));
    }
}
