//! A new document from built-in defaults

use std::collections::HashMap;
use std::rc::Rc;

use crate::document::definitions::{Definitions, ListHolders, StyleHolders, TypedDefs};
use crate::document::format::builtin::{BUILT_IN, definition};
use crate::document::format::cascade::{Cascade, Rules};
use crate::document::format::{
    CharProps, Defaults, DefaultsDef, DefinedIn, FontRef, Jc, LangProps, LineRule, Lists, ParaDirect, ParaProps, ScriptFonts, Style, StyleDef,
    StyleEntry, StyleSheet, ThemeColours, ThemeFonts,
};
use crate::document::graphic::theme::{ColourMap, Theme};
use crate::document::model::{Block, Columns, Document, Inline, NoteKind, NoteProps, NoteSeparator, Paragraph, Section, SectionBreak, Settings};
use crate::document::origin::Origin;
use crate::document::policy::LayoutPolicy;
use crate::document::section::VerticalAlignment;

impl Document {
    /// A new, empty document (File > New): one empty paragraph in a US Letter section with one-inch margins and
    /// half-inch header and footer distances; the built-in Normal and Default Paragraph Font styles over Word's
    /// document defaults (Calibri 11 points, English (United States), 8 points after, 1.08 lines); Word 2007 layout;
    /// the built-in theme.
    pub fn new() -> Document {
        let settings = Settings::built_in();
        let theme = Rc::new(Theme::built_in());
        let colour_map = ColourMap::default();
        let colours = ThemeColours::new(&theme, &colour_map);
        let res = definitions(colours, settings.rules());
        let c = res.cascade();
        let para = c.paragraph(&ParaProps::default(), None, None);
        let line_number_run = Some(Rc::new(c.run_style(c.doc_char())));
        let body = Paragraph {
            mark: Rc::new(c.run_style(&para.base)),
            style: Rc::new(para.style),
            list: None,
            inlines: Vec::new(),
            origin: Origin::NONE,
            id: crate::document::ident::next_para_id(),
            controls: Vec::new(),
            div: None,
            joined: crate::document::model::no_joins(),
        };
        Document {
            sections: vec![letter(vec![Block::Para(body)])],
            theme,
            colour_map,
            settings,
            line_number_run,
            definitions: Some(Rc::new(res)),
            ..Document::default()
        }
    }
}

impl Document {
    /// Word's built-in separator story `part` of notes of `kind`, in this document's styles: one left-aligned,
    /// single-spaced paragraph with no spacing or indents, holding the line; `None` for the continuation notice, which
    /// has none, or a document without styles.
    pub fn built_in_separator(&self, kind: NoteKind, part: NoteSeparator) -> Option<Vec<Block>> {
        let continuation = match part {
            NoteSeparator::Separator => false,
            NoteSeparator::Continuation => true,
            NoteSeparator::Notice => return None,
        };
        let c = self.definitions.as_deref()?.cascade();
        let props = ParaProps {
            align: Some(Jc::Left),
            indent_left: Some(0.0),
            indent_right: Some(0.0),
            indent_first: Some(0.0),
            space_before: Some(0.0),
            space_after: Some(0.0),
            line: Some(240.0),
            line_rule: Some(LineRule::Auto),
            ..ParaProps::default()
        };
        let mut para = c.paragraph(&props, None, None);
        para.style.direct = ParaDirect::typed(Rc::new(props));
        let run = Rc::new(c.run_style(&c.run_props(&para.base, &CharProps::default())));
        let line = Inline::Separator { continuation, full: continuation && kind == NoteKind::End, run };
        Some(vec![Block::Para(Paragraph {
            mark: Rc::new(c.run_style(&para.base)),
            style: Rc::new(para.style),
            list: None,
            inlines: vec![line],
            origin: Origin::NONE,
            id: crate::document::ident::next_para_id(),
            controls: Vec::new(),
            div: None,
            joined: crate::document::model::no_joins(),
        })])
    }
}

impl Settings {
    /// The settings of a document that writes none: Word 2007 layout, half-inch default tab stops and hyphenation
    /// zone.
    pub fn built_in() -> Settings {
        Settings { policy: LayoutPolicy { mode: 12, ..LayoutPolicy::default() }, default_tab: 36.0, hyphenation_zone: 18.0, ..Settings::default() }
    }

    /// The rules the style cascade follows under these settings.
    pub fn rules(&self) -> Rules {
        let compat = self.compat();
        let legacy = compat == crate::document::policy::Compat::Legacy;
        Rules {
            compat,
            word2002_rules: legacy && self.policy.use_word2002_table_style_rules,
            cell_size_rules: legacy && !self.policy.override_table_style_font_size_and_justification,
            open_type: !legacy || self.policy.enable_open_type_features,
        }
    }
}

/// A US Letter section of `blocks`: one-inch margins, half-inch header and footer distances, one column.
fn letter(blocks: Vec<Block>) -> Section {
    Section {
        break_kind: SectionBreak::NextPage,
        page_w: 612.0,
        page_h: 792.0,
        top: 72.0,
        bottom: 72.0,
        left: 72.0,
        right: 72.0,
        header: 36.0,
        footer: 36.0,
        gutter: 0.0,
        columns: Columns { num: 1, equal: true, space: 36.0, ..Columns::default() },
        title_pg: false,
        headers: [None; 3],
        footers: [None; 3],
        pg_start: None,
        pg_fmt: None,
        chapter: None,
        line_numbers: None,
        v_align: VerticalAlignment::Top,
        page_borders: None,
        page_borders_direct: Default::default(),
        line_grid: None,
        char_grid: Default::default(),
        notes: [NoteProps::default(), NoteProps::default()],
        no_endnote: false,
        text_flow: 0,
        rtl_gutter: false,
        footnote_columns: 0,
        form_protected: true,
        blocks,
        change: None,
        kept: Default::default(),
        origin: Origin::NONE,
    }
}

/// The new document's definitions: Word's document defaults, the built-in Normal and Default Paragraph Font styles,
/// no lists, the built-in theme's fonts in `colours`, following `rules`.
fn definitions(colours: ThemeColours, rules: Rules) -> Definitions {
    let calibri = || Some(FontRef::Family("Calibri".into()));
    let defaults = Rc::new(Defaults {
        char: Some(CharProps {
            fonts: ScriptFonts { latin: calibri(), latin_extended: calibri(), east_asian: calibri(), complex: calibri() },
            size: Some(11.0),
            complex_size: Some(11.0),
            lang: LangProps { latin: Some("en-US".into()), ..LangProps::default() },
            ..CharProps::default()
        }),
        para: Some(ParaProps { space_after: Some(8.0), line: Some(259.0), line_rule: Some(LineRule::Auto), ..ParaProps::default() }),
        foreign: None,
    });
    let style = |id: &str| {
        let b = BUILT_IN.iter().find(|b| b.id == id).expect("a built-in style");
        Style { default: Some(true), ..definition(b) }
    };
    // Normal as Word writes it: in the gallery, of no priority
    let normal = Rc::new(Style { priority: None, ..style("Normal") });
    let font = Rc::new(style("DefaultParagraphFont"));
    let mut sheet = StyleSheet {
        paragraph_order: vec![normal.id.clone()],
        default_paragraph: Some(normal.id.clone()),
        default_character: Some(font.id.clone()),
        defaults: Some(defaults.clone()),
        ..StyleSheet::default()
    };
    let mut held = HashMap::new();
    for (order, s) in [normal, font].into_iter().enumerate() {
        let entry = StyleEntry { style: s.clone(), order: Some(order as u32), origin: DefinedIn::Document, frozen: false, word_run_defaults: false };
        sheet.styles.insert(s.id.clone(), entry);
        held.insert(s.id.clone(), StyleDef::typed(s));
    }
    let styles =
        StyleHolders { sheet: sheet.clone(), styles: held, defaults: Some(DefaultsDef::typed(defaults)), latent: None, origin: Origin::NONE };
    let fonts = ThemeFonts { major: "Calibri Light".into(), minor: "Calibri".into(), ..ThemeFonts::default() };
    let cascade = Cascade::new(Rc::new(sheet), Rc::new(Lists::default()), fonts, colours, rules, |_| false);
    Definitions::new(TypedDefs {
        cascade: Rc::new(cascade),
        styles: Rc::new(styles),
        numbering: Rc::new(ListHolders::default()),
        origin: Origin::NONE,
    })
}
