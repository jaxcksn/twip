//! Web settings part: the HTML divisions

use std::collections::HashMap;

use super::{Document, package, props};
use crate::docx::Division;
use crate::docx::props::Border;

const WEB_SETTINGS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/webSettings";

/// How deep divisions nest in the part written, as deep as a part read can nest them before they are written flat.
const MAX_DEPTH: usize = 64;

/// A web settings part holding the document's HTML divisions, when it has some and the package read has no such part
/// (a part read is kept: its divisions are those read, which nothing edits): a new part beside the main part, with its
/// relationship and content type.
pub(super) fn web_settings_part(doc: &Document, src: &crate::docx::model::Source, parts: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let Some(divisions) = doc.definitions.as_deref().map(|d| d.cascade().divisions.clone()).filter(|d| !d.is_empty()) else { return Ok(()) };
    if package::related(&src.package, parts, &src.main, WEB_SETTINGS)?.is_some() {
        return Ok(());
    }
    let dir = src.main.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
    let name = package::free_name(&src.package, parts, &format!("{dir}webSettings.xml"))?;
    package::add_part(
        &src.package,
        parts,
        &src.main,
        &name,
        "application/vnd.openxmlformats-officedocument.wordprocessingml.webSettings+xml",
        WEB_SETTINGS,
    )?;
    package::set(parts, &name, web_settings_xml(&divisions).into_bytes());
    Ok(())
}

/// A web settings part of `divisions`: each in the division it is in, by id (those in none, or in one not there, at
/// the top).
fn web_settings_xml(divisions: &HashMap<i64, Division>) -> String {
    let mut children: HashMap<Option<i64>, Vec<i64>> = HashMap::new();
    for (id, d) in divisions {
        let parent = d.parent.filter(|p| p != id && divisions.contains_key(p));
        children.entry(parent).or_default().push(*id);
    }
    children.values_mut().for_each(|v| v.sort_unstable());
    let mut out = String::from(r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#);
    out.push_str(&format!("\n<w:webSettings xmlns:w=\"{}\"><w:divs>", crate::docx::xml::W));
    let mut written = std::collections::HashSet::new();
    for id in children.get(&None).into_iter().flatten() {
        div(*id, divisions, &children, 0, &mut written, &mut out);
    }
    // Those in a cycle of divisions in each other, or nested past the depth written: at the top
    let mut rest: Vec<i64> = divisions.keys().filter(|id| !written.contains(*id)).copied().collect();
    rest.sort_unstable();
    for id in rest {
        if !written.contains(&id) {
            div(id, divisions, &children, 0, &mut written, &mut out);
        }
    }
    out.push_str("</w:divs></w:webSettings>");
    out
}

/// A division margin of `pt` points as `w:val`: whole twips when it is a whole number of them, else points as a
/// universal measure, written in the fewest digits that read back as it is.
fn margin(pt: f64) -> String {
    let pt = if pt.is_finite() { pt } else { 0.0 };
    let twips = (pt * 20.0).round();
    if twips / 20.0 == pt && twips.abs() < 1e15 { format!("{}", twips as i64) } else { format!("{pt}pt") }
}

/// Division `id` as a `w:div`, then the divisions in it (`children`) not yet `written`, `depth` deep.
fn div(
    id: i64,
    divisions: &HashMap<i64, Division>,
    children: &HashMap<Option<i64>, Vec<i64>>,
    depth: usize,
    written: &mut std::collections::HashSet<i64>,
    out: &mut String,
) {
    written.insert(id);
    let d = &divisions[&id];
    out.push_str(&format!("<w:div w:id=\"{id}\">"));
    for (name, m) in ["marLeft", "marRight", "marTop", "marBottom"].into_iter().zip(d.margins) {
        out.push_str(&format!("<w:{name} w:val=\"{}\"/>", margin(m)));
    }
    if d.borders.iter().any(Option::is_some) {
        out.push_str("<w:divBdr>");
        for (name, b) in ["top", "left", "bottom", "right"].into_iter().zip(&d.borders) {
            if let Some(b) = b {
                out.push_str(&border(name, b));
            }
        }
        out.push_str("</w:divBdr>");
    }
    let inner: Vec<i64> = children.get(&Some(id)).into_iter().flatten().copied().filter(|c| !written.contains(c)).collect();
    if !inner.is_empty() && depth < MAX_DEPTH {
        out.push_str("<w:divsChild>");
        for c in inner {
            if !written.contains(&c) {
                div(c, divisions, children, depth + 1, written, out);
            }
        }
        out.push_str("</w:divsChild>");
    }
    out.push_str("</w:div>");
}

/// A division's border `name`: its style, width, space, shadow and colour (a theme colour's too).
fn border(name: &str, b: &Border) -> String {
    let color = b.color.map_or("auto".to_string(), |c| format!("{c:06X}"));
    let mut theme = String::new();
    if let Some(t) = b.color_theme
        && let Some(slot) = crate::docx::props::theme_name(t.slot)
    {
        theme.push_str(&format!(" w:themeColor=\"{slot}\""));
        for (attr, v) in [("themeTint", t.tint), ("themeShade", t.shade)] {
            if let Some(v) = v {
                theme.push_str(&format!(" w:{attr}=\"{v:02X}\""));
            }
        }
    }
    format!(
        "<w:{name} w:val=\"{}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{}\"{theme}{}/>",
        crate::docx::line_style::border_val(b.style),
        (b.width * 8.0).round() as i64,
        b.space.round() as i64,
        props::esc(&color),
        if b.shadow { " w:shadow=\"1\"" } else { "" }
    )
}
