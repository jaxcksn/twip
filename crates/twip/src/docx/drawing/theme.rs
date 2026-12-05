//! Theme and colour map reading

use roxmltree::Node;

use super::colour::child_colour;
use super::paint::{effect_list, fill, line};
use crate::docx::xml::{A, W, is};
use crate::drawing::colour::SchemeSlot;
use crate::drawing::theme::{ColourMap, Theme};
use crate::format::ThemeFonts;

/// The theme part `root`'s own scheme `name` (`clrScheme`, `fontScheme` or `fmtScheme` of its `a:themeElements`).
pub(crate) fn theme_element<'a, 'i>(root: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    let elements = Some(root).filter(|r| is(*r, A, "theme"))?.children().find(|c| is(*c, A, "themeElements"))?;
    elements.children().find(|c| is(*c, A, name))
}

/// A theme part's colours and format scheme over the default theme's; Word's built-in theme lines without one.
pub fn theme(xml: Option<&str>) -> Theme {
    let Some(doc) = xml.and_then(|x| roxmltree::Document::parse(x).ok()) else { return Theme::built_in() };
    let mut t = Theme::default();
    if let Some(cs) = theme_element(doc.root_element(), "clrScheme") {
        for (i, name) in ["dk1", "lt1", "dk2", "lt2", "accent1", "accent2", "accent3", "accent4", "accent5", "accent6", "hlink", "folHlink"]
            .into_iter()
            .enumerate()
        {
            let c = cs.children().find(|c| is(*c, A, name)).and_then(child_colour);
            if let Some(c) = c {
                t.colours[i] = c.resolve(&Theme::default(), &ColourMap::default(), None);
            }
        }
    }
    format_scheme(&mut t, doc.root_element());
    t
}

fn format_scheme(t: &mut Theme, root: Node) {
    if let Some(fs) = theme_element(root, "fmtScheme") {
        let list = |name: &str| fs.children().find(|c| is(*c, A, name)).into_iter().flat_map(|l| l.children().filter(Node::is_element));
        t.fills = list("fillStyleLst").filter_map(fill).collect();
        t.lines = list("lnStyleLst").map(line).collect();
        t.effects = list("effectStyleLst").map(|e| e.children().find(|c| is(*c, A, "effectLst")).map(effect_list).unwrap_or_default()).collect();
        t.bg_fills = list("bgFillStyleLst").filter_map(fill).collect();
    }
}

/// The settings' `w:clrSchemeMapping` over the default map.
pub fn colour_map(settings_root: Option<Node>) -> ColourMap {
    let mut m = ColourMap::default();
    let Some(n) = settings_root.and_then(|r| r.children().find(|c| is(*c, W, "clrSchemeMapping"))) else { return m };
    let slot = |v: &str| {
        use SchemeSlot::*;
        Some(match v {
            "dark1" => Dk1,
            "light1" => Lt1,
            "dark2" => Dk2,
            "light2" => Lt2,
            "hyperlink" => Hlink,
            "followedHyperlink" => FolHlink,
            _ => Accent(v.strip_prefix("accent")?.parse().ok().filter(|n| (1..=6).contains(n))?),
        })
    };
    let get = |k: &str| n.attribute((W, k)).and_then(slot);
    m.bg1 = get("bg1").unwrap_or(m.bg1);
    m.tx1 = get("t1").unwrap_or(m.tx1);
    m.bg2 = get("bg2").unwrap_or(m.bg2);
    m.tx2 = get("t2").unwrap_or(m.tx2);
    for i in 0..6 {
        m.accents[i] = get(&format!("accent{}", i + 1)).unwrap_or(m.accents[i]);
    }
    m.hlink = get("hyperlink").unwrap_or(m.hlink);
    m.fol_hlink = get("followedHyperlink").unwrap_or(m.fol_hlink);
    m
}

/// The fonts of a theme part's XML (Calibri Light and Calibri without one).
pub fn theme_fonts(theme: Option<&str>) -> ThemeFonts {
    let mut t = ThemeFonts { major: "Calibri Light".into(), minor: "Calibri".into(), ..Default::default() };
    let Some(xml) = theme else { return t };
    let Ok(doc) = roxmltree::Document::parse(xml) else { return t };
    let face = |scheme: Node, kind: &str| {
        scheme.children().find(|c| is(*c, A, kind)).and_then(|n| n.attribute("typeface")).filter(|s| !s.is_empty()).map(str::to_string)
    };
    let scheme = theme_element(doc.root_element(), "fontScheme");
    for n in scheme.into_iter().flat_map(|s| s.children()).filter(|n| is(*n, A, "majorFont") || is(*n, A, "minorFont")) {
        let major = n.tag_name().name() == "majorFont";
        let (latin, ea, cs) = (face(n, "latin"), face(n, "ea"), face(n, "cs"));
        if major {
            if let Some(l) = latin {
                t.major = l;
            }
            t.major_ea = ea;
            t.major_cs = cs;
        } else {
            if let Some(l) = latin {
                t.minor = l;
            }
            t.minor_ea = ea;
            t.minor_cs = cs;
        }
    }
    t
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::drawing::colour::Rgba;

    const THEME: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements>
        <a:clrScheme name="T"><a:dk1><a:sysClr val="windowText" lastClr="000000"/></a:dk1><a:lt1><a:sysClr val="window" lastClr="FFFFFF"/></a:lt1>
        <a:dk2><a:srgbClr val="44546A"/></a:dk2><a:lt2><a:srgbClr val="E7E6E6"/></a:lt2><a:accent1><a:srgbClr val="4472C4"/></a:accent1>
        <a:accent2><a:srgbClr val="ED7D31"/></a:accent2><a:accent3><a:srgbClr val="A5A5A5"/></a:accent3><a:accent4><a:srgbClr val="FFC000"/></a:accent4>
        <a:accent5><a:srgbClr val="5B9BD5"/></a:accent5><a:accent6><a:srgbClr val="70AD47"/></a:accent6><a:hlink><a:srgbClr val="0563C1"/></a:hlink>
        <a:folHlink><a:srgbClr val="954F72"/></a:folHlink></a:clrScheme>
        <a:fmtScheme name="T"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:noFill/></a:fillStyleLst>
        <a:lnStyleLst><a:ln w="6350"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:ln></a:lnStyleLst>
        <a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill></a:bgFillStyleLst>
        </a:fmtScheme></a:themeElements></a:theme>"#;

    /// The Office theme's format scheme as its theme part writes it.
    const OFFICE_FMT: &str = r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fmtScheme name="Office"><a:fillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:lumMod val="110000"/><a:satMod val="105000"/><a:tint val="67000"/></a:schemeClr></a:gs><a:gs pos="50000"><a:schemeClr val="phClr"><a:lumMod val="105000"/><a:satMod val="103000"/><a:tint val="73000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:lumMod val="105000"/><a:satMod val="109000"/><a:tint val="81000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:satMod val="103000"/><a:lumMod val="102000"/><a:tint val="94000"/></a:schemeClr></a:gs><a:gs pos="50000"><a:schemeClr val="phClr"><a:satMod val="110000"/><a:lumMod val="100000"/><a:shade val="100000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:lumMod val="99000"/><a:satMod val="120000"/><a:shade val="78000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill></a:fillStyleLst><a:lnStyleLst><a:ln w="6350" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln><a:ln w="12700" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln><a:ln w="19050" cap="flat" cmpd="sng" algn="ctr"><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:prstDash val="solid"/><a:miter lim="800000"/></a:ln></a:lnStyleLst><a:effectStyleLst><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst/></a:effectStyle><a:effectStyle><a:effectLst><a:outerShdw blurRad="57150" dist="19050" dir="5400000" algn="ctr" rotWithShape="0"><a:srgbClr val="000000"><a:alpha val="63000"/></a:srgbClr></a:outerShdw></a:effectLst></a:effectStyle></a:effectStyleLst><a:bgFillStyleLst><a:solidFill><a:schemeClr val="phClr"/></a:solidFill><a:solidFill><a:schemeClr val="phClr"><a:tint val="95000"/><a:satMod val="170000"/></a:schemeClr></a:solidFill><a:gradFill rotWithShape="1"><a:gsLst><a:gs pos="0"><a:schemeClr val="phClr"><a:tint val="93000"/><a:satMod val="150000"/><a:shade val="98000"/><a:lumMod val="102000"/></a:schemeClr></a:gs><a:gs pos="50000"><a:schemeClr val="phClr"><a:tint val="98000"/><a:satMod val="130000"/><a:shade val="90000"/><a:lumMod val="103000"/></a:schemeClr></a:gs><a:gs pos="100000"><a:schemeClr val="phClr"><a:shade val="63000"/><a:satMod val="120000"/></a:schemeClr></a:gs></a:gsLst><a:lin ang="5400000" scaled="0"/></a:gradFill></a:bgFillStyleLst></a:fmtScheme></a:themeElements></a:theme>"#;

    #[test]
    fn the_default_theme_is_the_office_format_scheme_as_read() {
        let mut read = Theme::default();
        let doc = roxmltree::Document::parse(OFFICE_FMT).expect("xml");
        format_scheme(&mut read, doc.root_element());
        assert_eq!(read, Theme::default());
    }

    #[test]
    fn a_theme_gives_its_colours_and_style_lists() {
        let t = theme(Some(THEME));
        assert_eq!(t.colour(SchemeSlot::Accent(1)), Rgba::rgb(0x4472C4));
        assert_eq!(t.colour(SchemeSlot::Dk2), Rgba::rgb(0x44546A));
        assert_eq!((t.fills.len(), t.lines.len(), t.effects.len(), t.bg_fills.len()), (2, 1, 1, 1));
        assert_eq!(theme(None).colour(SchemeSlot::Accent(1)), Rgba::rgb(0x156082));
    }

    #[test]
    fn the_theme_fonts_are_its_font_scheme_s_own() {
        let xml = concat!(
            r#"<a:theme xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:themeElements><a:fontScheme name="T">"#,
            r#"<a:majorFont><a:latin typeface="Major"/><a:ea typeface=""/><a:cs typeface=""/></a:majorFont>"#,
            r#"<a:minorFont><a:latin typeface="Minor"/><a:ea typeface="Minor EA"/><a:cs typeface=""/></a:minorFont>"#,
            r#"<a:extLst><a:ext uri="urn:x"><a:majorFont><a:latin typeface="Other"/><a:ea typeface="Other EA"/></a:majorFont></a:ext></a:extLst>"#,
            r#"</a:fontScheme></a:themeElements><a:extraClrSchemeLst><a:extraClrScheme><a:minorFont><a:latin typeface="Extra"/></a:minorFont>"#,
            r#"</a:extraClrScheme></a:extraClrSchemeLst></a:theme>"#
        );
        let t = theme_fonts(Some(xml));
        assert_eq!((t.major.as_str(), t.major_ea.as_deref()), ("Major", None));
        assert_eq!((t.minor.as_str(), t.minor_ea.as_deref()), ("Minor", Some("Minor EA")));
    }

    #[test]
    fn the_colour_map_remaps_background_and_text() {
        let xml = r#"<w:settings xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:clrSchemeMapping w:bg1="dark1" w:t1="light1"/></w:settings>"#;
        let doc = roxmltree::Document::parse(xml).unwrap();
        let m = colour_map(Some(doc.root_element()));
        assert_eq!(m.map(SchemeSlot::Bg1), SchemeSlot::Dk1);
        assert_eq!(m.map(SchemeSlot::Tx1), SchemeSlot::Lt1);
        assert_eq!(m.map(SchemeSlot::Accent(3)), SchemeSlot::Accent(3));
    }
}
