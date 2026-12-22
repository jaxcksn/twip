//! List counters on typed definitions

use std::rc::Rc;

use super::definitions::{ListHolders, StyleHolders};
use super::list_xml::NumberingXml;
use super::props::ThemeColours;
use super::style_xml::StylesPart;
use crate::document::paragraph::ListId;
use crate::format::ThemeFonts;
use crate::format::cascade::{Cascade, Rules};
use crate::format::counters::Counters;

const NS: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

fn level(ilvl: u8, fmt: &str, text: &str, more: &str) -> String {
    format!(r#"<w:lvl w:ilvl="{ilvl}"><w:start w:val="1"/><w:numFmt w:val="{fmt}"/>{more}<w:lvlText w:val="{text}"/></w:lvl>"#)
}

#[test]
fn a_list_numbering_with_its_overrides_alone_counts_on_its_own() {
    let numbering = format!(
        r#"<w:numbering {NS}><w:abstractNum w:abstractNumId="1"><w:numStyleLink w:val="Missing"/></w:abstractNum><w:num w:numId="2"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0">{}</w:lvlOverride></w:num><w:num w:numId="3"><w:abstractNumId w:val="1"/><w:lvlOverride w:ilvl="0">{}</w:lvlOverride></w:num><w:num w:numId="4"><w:lvlOverride w:ilvl="1">{}</w:lvlOverride></w:num></w:numbering>"#,
        level(0, "decimal", "%1)", ""),
        level(0, "upperLetter", "%1.", ""),
        level(1, "lowerRoman", "%2", ""),
    );
    let c = Cascade::new(
        Rc::new(StyleHolders::parse(None).sheet),
        Rc::new(ListHolders::parse(Some(&numbering)).lists()),
        ThemeFonts::default(),
        ThemeColours::default(),
        Rules::default(),
        super::style_xml::other_regions,
    );
    let mut typed = Counters::default();
    let steps = [(2, 0, "1)"), (2, 0, "2)"), (3, 0, "A."), (2, 0, "3)"), (4, 1, "i"), (4, 1, "ii"), (3, 0, "B.")];
    for (list, ilvl, want) in steps {
        assert!(c.level(ListId(list), ilvl).is_some(), "{list} {ilvl}");
        assert_eq!(typed.next(&c, ListId(list), ilvl).as_deref(), Some(want), "{list} {ilvl}");
    }
    assert_eq!(typed.next(&c, ListId(9), 0), None);
}
