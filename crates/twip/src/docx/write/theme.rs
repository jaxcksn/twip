//! Theme part

use std::ops::Range;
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
pub(super) fn theme_part(
    doc: &Document,
    session: &Session,
    src: &crate::docx::model::Source,
    parts: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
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
    let fonts_changed = *fonts != read;
    let over = package::read(&src.package, parts, &name)?.and_then(|x| patched(&x, theme, &doc.theme, fonts_changed.then_some(fonts)));
    let xml = over.unwrap_or_else(|| theme_xml(&doc.theme, fonts));
    package::set(parts, &name, xml.into_bytes());
    Ok(())
}

/// The theme part `xml`, read as `was`, with what of `t` differs from `was` written over it, and `fonts` (when they
/// changed) over its font scheme's Latin, East Asian and complex-script faces: the rest kept as read (script faces,
/// names, 3D styles, extensions). `None` when it lacks an element written over, or doesn't bind `a` there to
/// DrawingML.
fn patched(xml: &str, was: &Theme, t: &Theme, fonts: Option<&ThemeFonts>) -> Option<String> {
    use crate::docx::xml::{A, is};
    use roxmltree::Node;
    let dom = roxmltree::Document::parse(xml).ok()?;
    let root = dom.root_element();
    let bound = |n: Node| n.lookup_namespace_uri(Some("a")) == Some(A);
    let mut edits: Vec<(Range<usize>, String)> = Vec::new();
    // Colours
    if was.colours != t.colours {
        let scheme = crate::docx::drawing::theme::theme_element(root, "clrScheme")?;
        for ((name, w), c) in SLOTS.iter().zip(&was.colours).zip(&t.colours) {
            if w != c {
                let slot = scheme.children().find(|n| is(*n, A, name)).filter(|n| bound(*n))?;
                edits.push((slot.range(), format!("<a:{name}>{}</a:{name}>", colour_xml(&rgba(*c)))));
            }
        }
    }
    // Format scheme: each style changed, or each list whose styles aren't all read
    fn list<T: PartialEq>(
        scheme: Option<Node>,
        name: &str,
        (was, now): (&[T], &[T]),
        one: impl Fn(Node, &T) -> Option<(Range<usize>, String)>,
        whole: impl Fn(&T) -> String,
        edits: &mut Vec<(Range<usize>, String)>,
    ) -> Option<()> {
        if was == now {
            return Some(());
        }
        let l = scheme?.children().find(|n| is(*n, A, name)).filter(|n| n.lookup_namespace_uri(Some("a")) == Some(A))?;
        let items: Vec<Node> = l.children().filter(Node::is_element).collect();
        if items.len() == was.len() && was.len() == now.len() {
            for ((n, w), v) in items.into_iter().zip(was).zip(now) {
                if w != v {
                    edits.push(one(n, v)?);
                }
            }
        } else {
            edits.push((l.range(), format!("<a:{name}>{}</a:{name}>", now.iter().map(whole).collect::<String>())));
        }
        Some(())
    }
    let fmt = crate::docx::drawing::theme::theme_element(root, "fmtScheme");
    let styles = |n: Node, x: String| Some((n.range(), x));
    list(fmt, "fillStyleLst", (&was.fills, &t.fills), |n, f| styles(n, fill_xml(f)), fill_xml, &mut edits)?;
    list(fmt, "lnStyleLst", (&was.lines, &t.lines), |n, l| styles(n, line_xml(l)), line_xml, &mut edits)?;
    // An effect style's effects, its 3D scene and shape kept
    let effect = |n: Node, e: &crate::drawing::paint::EffectList| match n.children().find(|c| is(*c, A, "effectLst")) {
        Some(l) => Some((l.range(), effects_xml(e))),
        None => {
            let raw = &xml[n.range()];
            let gt = crate::docx::binding::tag_end(raw)?;
            let at = n.range().start + gt + 1;
            if raw[..gt].ends_with('/') {
                Some((n.range(), format!("<a:effectStyle>{}</a:effectStyle>", effects_xml(e))))
            } else {
                Some((at..at, effects_xml(e)))
            }
        }
    };
    let whole = |e: &crate::drawing::paint::EffectList| format!("<a:effectStyle>{}</a:effectStyle>", effects_xml(e));
    list(fmt, "effectStyleLst", (&was.effects, &t.effects), effect, whole, &mut edits)?;
    list(fmt, "bgFillStyleLst", (&was.bg_fills, &t.bg_fills), |n, f| styles(n, fill_xml(f)), fill_xml, &mut edits)?;
    // Fonts
    if let Some(f) = fonts {
        let scheme = crate::docx::drawing::theme::theme_element(root, "fontScheme")?;
        for (tag, latin, ea, cs) in [("majorFont", &f.major, &f.major_ea, &f.major_cs), ("minorFont", &f.minor, &f.minor_ea, &f.minor_cs)] {
            let faces = scheme.children().find(|n| is(*n, A, tag))?;
            for (kind, want) in [("latin", latin.as_str()), ("ea", ea.as_deref().unwrap_or("")), ("cs", cs.as_deref().unwrap_or(""))] {
                let n = faces.children().find(|n| is(*n, A, kind)).filter(|n| bound(*n))?;
                if n.attribute("typeface").unwrap_or("") != want {
                    edits.push((n.range(), format!(r#"<a:{kind} typeface="{}"/>"#, props::esc(want))));
                }
            }
        }
    }
    edits.sort_unstable_by_key(|(r, _)| std::cmp::Reverse(r.start));
    let mut out = xml.to_string();
    for (r, x) in edits {
        out.replace_range(r, &x);
    }
    Some(out)
}

/// The colour scheme's slots, in order.
const SLOTS: [&str; 12] = ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"];

/// A theme part of `t`'s colours, fills, lines, effects and background fills, and of `fonts`.
pub(super) fn theme_xml(t: &Theme, fonts: &ThemeFonts) -> String {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx::drawing::theme::{theme, theme_fonts};
    use crate::drawing::colour::SchemeSlot;

    const THEME: &str = concat!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" name="Read">"#,
        r#"<a:themeElements><a:clrScheme name="Read"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>"#,
        r#"<a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1><a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2>"#,
        r#"<a:accent1><a:srgbClr val="4472C4"/></a:accent1><a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3>"#,
        r#"<a:accent4><a:srgbClr val="FFC000"/></a:accent4><a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6>"#,
        r#"<a:hlink><a:srgbClr val="0563C1"/></a:hlink><a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme>"#,
        r#"<a:fontScheme name="Read"><a:majorFont><a:latin typeface="Calibri Light" panose="020F0302020204030204"/><a:ea typeface=""/><a:cs typeface=""/>"#,
        r#"<a:font script="Jpan" typeface="Yu Mincho"/></a:majorFont><a:minorFont><a:latin typeface="Calibri"/><a:ea typeface=""/><a:cs typeface=""/>"#,
        r#"<a:font script="Jpan" typeface="Yu Gothic"/></a:minorFont></a:fontScheme>"#,
        r#"<a:fmtScheme name="Read"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:fillStyleLst>"#,
        r#"<a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>"#,
        r#"<a:effectStyleLst><a:effectStyle><a:effectLst/><a:scene3d><a:camera prst="orthographicFront"/><a:lightRig rig="threePt" dir="t"/></a:scene3d>"#,
        r#"</a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst></a:fmtScheme>"#,
        r#"</a:themeElements><a:objectDefaults/><a:extraClrSchemeLst/><a:extLst><a:ext uri="urn:x"/></a:extLst></a:theme>"#
    );

    #[test]
    fn a_theme_written_over_keeps_what_the_model_does_not_hold() {
        let was = theme(Some(THEME));
        let mut t = was.clone();
        t.colours[4] = Rgba::rgb(0x123456);
        t.effects[0] = Theme::default().effects[2].clone();
        assert_ne!(t.effects[0], was.effects[0], "another effect");
        let fonts = ThemeFonts { major: "Cambria".into(), ..theme_fonts(Some(THEME)) };
        let out = patched(THEME, &was, &t, Some(&fonts)).expect("written over");
        for kept in [
            r#"<a:font script="Jpan" typeface="Yu Mincho"/>"#,
            r#"<a:font script="Jpan" typeface="Yu Gothic"/>"#,
            r#"<a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1>"#,
            r#"<a:latin typeface="Calibri"/>"#,
            r#"<a:scene3d>"#,
            r#"name="Read""#,
            r#"<a:ext uri="urn:x"/>"#,
        ] {
            assert!(out.contains(kept), "{kept} in {out}");
        }
        assert!(out.contains(r#"<a:latin typeface="Cambria"/>"#) && !out.contains("Calibri Light"), "{out}");
        assert_eq!(theme(Some(&out)), t, "the model's theme");
        assert_eq!(theme_fonts(Some(&out)), fonts, "the model's fonts");
        assert_eq!(theme(Some(&out)).colour(SchemeSlot::Accent(1)), Rgba::rgb(0x123456));
        // Its fonts as read: left alone
        let out = patched(THEME, &was, &t, None).expect("written over");
        assert!(out.contains(r#"<a:latin typeface="Calibri Light" panose="020F0302020204030204"/>"#), "{out}");
    }

    #[test]
    fn a_theme_lacking_what_is_written_over_is_written_whole() {
        let was = theme(Some(THEME));
        let mut t = was.clone();
        t.colours[4] = Rgba::rgb(0x123456);
        let bare = THEME.replace(r#"<a:accent1><a:srgbClr val="4472C4"/></a:accent1>"#, "");
        assert!(patched(&bare, &was, &t, None).is_none());
        let other = THEME.replace("xmlns:a=", "xmlns:d=").replace("<a:", "<d:").replace("</a:", "</d:");
        assert!(patched(&other, &was, &t, None).is_none(), "another prefix");
    }
}
