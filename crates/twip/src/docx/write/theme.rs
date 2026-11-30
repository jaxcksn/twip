//! Theme part

use std::rc::Rc;

use super::drawing::{colour_xml, effects_xml, fill_xml, line_xml};
use super::{Document, Session, package, props};
use crate::drawing::colour::{Colour, ColourBase, ColourMod, Rgba};
use crate::drawing::theme::Theme;
use crate::drawing::units::Pct;
use crate::format::ThemeFonts;

const THEME: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships/theme";

/// The theme part, when the theme or its fonts differ from those read (the session's font renames applied to them):
/// written from the model, in place of the part read, else as a new part beside the main part with its relationship
/// and content type.
pub(super) fn theme_part(doc: &Document, session: &Session, parts: &mut Vec<(String, Vec<u8>)>) -> Result<(), String> {
    let src = session.source.as_ref().ok_or("the document was not read for editing")?;
    let (theme, read) = &src.theme;
    let mut read = read.clone();
    for r in &session.font_renames {
        let slots = [&mut read.major, &mut read.minor]
            .into_iter()
            .chain([&mut read.major_ea, &mut read.minor_ea, &mut read.major_cs, &mut read.minor_cs].into_iter().flatten());
        for slot in slots.filter(|s| s.eq_ignore_ascii_case(&r.from)) {
            *slot = r.to.clone();
        }
    }
    let definitions = doc.definitions.as_deref().map(|d| d.cascade());
    let fonts = definitions.as_ref().map_or(&read, |c| &c.theme);
    if (Rc::ptr_eq(theme, &doc.theme) || **theme == *doc.theme) && *fonts == read {
        return Ok(());
    }
    let name = match package::related(&src.package, parts, &src.main, THEME)? {
        Some(n) => n,
        None => {
            let dir = src.main.rsplit_once('/').map_or(String::new(), |(d, _)| format!("{d}/"));
            let n = package::free_name(&src.package, parts, &format!("{dir}theme/theme1.xml"))?;
            package::add_part(&src.package, parts, &src.main, &n, "application/vnd.openxmlformats-officedocument.theme+xml", THEME)?;
            n
        }
    };
    package::set(parts, &name, theme_xml(&doc.theme, fonts).into_bytes());
    Ok(())
}

/// A theme part of `t`'s colours, fills, lines, effects and background fills, and of `fonts`.
pub(super) fn theme_xml(t: &Theme, fonts: &ThemeFonts) -> String {
    const SLOTS: [&str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];
    let colours: String = SLOTS.iter().zip(&t.colours).map(|(n, c)| format!("<a:{n}>{}</a:{n}>", colour_xml(&rgba(*c)))).collect();
    let face = |tag: &str, latin: &str, ea: &Option<String>, cs: &Option<String>| {
        let f = |s: &Option<String>| props::esc(s.as_deref().unwrap_or(""));
        format!(r#"<a:{tag}><a:latin typeface="{}"/><a:ea typeface="{}"/><a:cs typeface="{}"/></a:{tag}>"#, props::esc(latin), f(ea), f(cs))
    };
    let major = face("majorFont", &fonts.major, &fonts.major_ea, &fonts.major_cs);
    let minor = face("minorFont", &fonts.minor, &fonts.minor_ea, &fonts.minor_cs);
    let fills: String = t.fills.iter().map(fill_xml).collect();
    let lines: String = t.lines.iter().map(line_xml).collect();
    let effects: String = t.effects.iter().map(|e| format!("<a:effectStyle>{}</a:effectStyle>", effects_xml(e))).collect();
    let bg: String = t.bg_fills.iter().map(fill_xml).collect();
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<a:theme xmlns:a="{a}" xmlns:r="{r}" name="Custom"><a:themeElements><a:clrScheme name="Custom">{colours}</a:clrScheme>"#,
            r#"<a:fontScheme name="Custom">{major}{minor}</a:fontScheme><a:fmtScheme name="Custom"><a:fillStyleLst>{fills}</a:fillStyleLst>"#,
            r#"<a:lnStyleLst>{lines}</a:lnStyleLst><a:effectStyleLst>{effects}</a:effectStyleLst><a:bgFillStyleLst>{bg}</a:bgFillStyleLst>"#,
            r#"</a:fmtScheme></a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/></a:theme>"#
        ),
        a = crate::docx::xml::A,
        r = crate::docx::xml::R,
        colours = colours,
        major = major,
        minor = minor,
        fills = fills,
        lines = lines,
        effects = effects,
        bg = bg,
    )
}

/// A theme colour as written: its RGB, and its alpha when it isn't opaque.
fn rgba(c: Rgba) -> Colour {
    let rgb = (u32::from(c.r) << 16) | (u32::from(c.g) << 8) | u32::from(c.b);
    let mods = if c.a == 255 { Vec::new() } else { vec![ColourMod::Alpha(Pct((f64::from(c.a) * 100_000.0 / 255.0).round() as i32))] };
    Colour { base: ColourBase::Srgb(rgb), mods }
}
