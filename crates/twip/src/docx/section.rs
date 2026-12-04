//! Section and table values as OOXML literals

use super::model::{HeightRule, LineNumberingRestart, PageBorderDisplay, VerticalAlignment};

/// CT_SectPr's children a section types (`w15:footnoteColumns` among them) and its tracked change: the others are
/// kept ([`super::model::Section::kept`]).
pub(crate) const TYPED: [&str; 20] = [
    "headerReference",
    "footerReference",
    "footnotePr",
    "endnotePr",
    "type",
    "pgSz",
    "pgMar",
    "pgBorders",
    "lnNumType",
    "pgNumType",
    "cols",
    "formProt",
    "vAlign",
    "noEndnote",
    "titlePg",
    "textDirection",
    "rtlGutter",
    "docGrid",
    "footnoteColumns",
    "sectPrChange",
];

/// Whether `n`, a `w:sectPr`'s child, is one a section types.
pub(crate) fn typed(n: roxmltree::Node) -> bool {
    TYPED.contains(&n.tag_name().name()) && matches!(n.tag_name().namespace(), Some(super::xml::W | super::xml::W15))
}

/// The character grid of a `w:docGrid` of type `ty` and character pitch `space`.
pub(crate) fn char_grid(ty: Option<&str>, space: Option<&str>) -> super::model::CharGrid {
    use super::model::CharGridKind;
    let kind = match ty {
        Some("linesAndChars") => Some(CharGridKind::LinesAndChars),
        Some("snapToChars") => Some(CharGridKind::SnapToChars),
        _ => None,
    };
    super::model::CharGrid { kind, space: space.and_then(|v| v.trim().parse().ok()) }
}

/// A `w:docGrid`'s `w:type` for a grid of lines or not (`lines`) and character grid `chars`.
pub(crate) fn doc_grid_type(lines: bool, chars: super::model::CharGrid) -> &'static str {
    use super::model::CharGridKind;
    match (lines, chars.kind) {
        (false, _) => "default",
        (true, None) => "lines",
        (true, Some(CharGridKind::LinesAndChars)) => "linesAndChars",
        (true, Some(CharGridKind::SnapToChars)) => "snapToChars",
    }
}

/// A `w:vAlign` value.
pub fn v_align_literal(v: VerticalAlignment) -> &'static str {
    match v {
        VerticalAlignment::Top => "top",
        VerticalAlignment::Center => "center",
        VerticalAlignment::Both => "both",
        VerticalAlignment::Bottom => "bottom",
    }
}

/// A section's `w:vAlign`; an unknown value is top.
pub fn section_v_align(s: &str) -> VerticalAlignment {
    match s {
        "center" => VerticalAlignment::Center,
        "both" => VerticalAlignment::Both,
        "bottom" => VerticalAlignment::Bottom,
        _ => VerticalAlignment::Top,
    }
}

/// A cell's `w:vAlign`; an unknown value is `both`, which aligns as top but isn't top.
pub fn cell_v_align(s: &str) -> VerticalAlignment {
    match s {
        "top" => VerticalAlignment::Top,
        "center" => VerticalAlignment::Center,
        "bottom" => VerticalAlignment::Bottom,
        _ => VerticalAlignment::Both,
    }
}

/// A `w:pgBorders/@w:display` value.
pub fn page_border_display_literal(d: PageBorderDisplay) -> &'static str {
    match d {
        PageBorderDisplay::AllPages => "allPages",
        PageBorderDisplay::FirstPage => "firstPage",
        PageBorderDisplay::NotFirstPage => "notFirstPage",
    }
}

/// A `w:pgBorders/@w:display`; an unknown value is every page.
pub fn page_border_display(s: &str) -> PageBorderDisplay {
    match s {
        "firstPage" => PageBorderDisplay::FirstPage,
        "notFirstPage" => PageBorderDisplay::NotFirstPage,
        _ => PageBorderDisplay::AllPages,
    }
}

/// A `w:trHeight/@w:hRule` value.
pub fn height_rule_literal(r: HeightRule) -> &'static str {
    match r {
        HeightRule::Auto => "auto",
        HeightRule::Exact => "exact",
        HeightRule::AtLeast => "atLeast",
    }
}

/// A `w:trHeight/@w:hRule`; an unknown value is at least.
pub fn height_rule(s: &str) -> HeightRule {
    match s {
        "auto" => HeightRule::Auto,
        "exact" => HeightRule::Exact,
        _ => HeightRule::AtLeast,
    }
}

/// A `w:lnNumType/@w:restart` value; an unrecognised one is written as the schema's default, `newPage`.
pub fn line_numbering_restart_literal(r: LineNumberingRestart) -> &'static str {
    match r {
        LineNumberingRestart::NewPage | LineNumberingRestart::Unrecognised => "newPage",
        LineNumberingRestart::NewSection => "newSection",
        LineNumberingRestart::Continuous => "continuous",
    }
}

/// A `w:lnNumType/@w:restart`.
pub fn line_numbering_restart(s: &str) -> LineNumberingRestart {
    match s {
        "newPage" => LineNumberingRestart::NewPage,
        "newSection" => LineNumberingRestart::NewSection,
        "continuous" => LineNumberingRestart::Continuous,
        _ => LineNumberingRestart::Unrecognised,
    }
}
