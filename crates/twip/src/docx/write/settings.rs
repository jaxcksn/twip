//! Document settings: compatibility, typography, the opening view and the colour map

use super::{W, attr, child, is_w, props, set_setting};
use crate::document::policy::LayoutPolicy;
use crate::docx::Document;
use crate::docx::model::Settings;
use crate::drawing::colour::SchemeSlot;
use crate::drawing::theme::ColourMap;

/// `out`, the settings part being written over `xml`, as read with `read`, with the settings of `doc` that differ from
/// those read: compatibility (`w:compat`), punctuation compression, the decimal symbol and list separator, strict line
/// breaking, the opening view and the colour map. `w` is the part's WordprocessingML prefix.
pub(super) fn document_settings(doc: &Document, xml: &str, read: &Settings, w: &str, out: &mut String) -> Result<(), String> {
    let now = &doc.settings;
    let (view, map) = {
        let dom = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
        let root = dom.root_element();
        (crate::docx::reader::opening_view(root), crate::docx::drawing::theme::colour_map(Some(root)))
    };
    if read.policy != now.policy {
        let el = compat_xml(out, w, &now.policy, read.policy.other == now.policy.other)?;
        set_setting(out, "compat", el)?;
    }
    if read.compress_punctuation != now.compress_punctuation {
        let v = if now.compress_punctuation { "compressPunctuation" } else { "doNotCompress" };
        set_setting(out, "characterSpacingControl", Some(format!("<{w}characterSpacingControl {w}val=\"{v}\"/>")))?;
    }
    for (name, was, is) in [("decimalSymbol", read.decimal_symbol, now.decimal_symbol), ("listSeparator", read.list_separator, now.list_separator)] {
        if was != is {
            set_setting(out, name, is.map(|c| format!("<{w}{name} {w}val=\"{}\"/>", props::esc(c.encode_utf8(&mut [0; 4])))))?;
        }
    }
    for (name, was, is) in
        [("strictFirstAndLastChars", read.strict_kinsoku, now.strict_kinsoku), ("doNotDisplayPageBoundaries", view.1, now.hides_page_boundaries)]
    {
        if was != is {
            set_setting(out, name, is.then(|| format!("<{w}{name}/>")))?;
        }
    }
    let show = |s: &crate::document::review::ShowMarkup| (s.insertions_deletions, s.formatting, s.comments);
    let hidden = |s: &Settings| (s.hides_markup_area, s.hides_ink);
    if show(&view.0) != show(&now.revision_view) || hidden(read) != hidden(now) {
        let el = revision_view_xml(out, w, show(&now.revision_view), hidden(now))?;
        set_setting(out, "revisionView", el)?;
    }
    if map != doc.colour_map {
        set_setting(out, "clrSchemeMapping", Some(colour_map_xml(&doc.colour_map, w)))?;
    }
    Ok(())
}

/// The compatibility options a policy field stands for, as `w:compat` children, in its field order.
fn options(p: &LayoutPolicy) -> [(&'static str, bool); 34] {
    [
        ("adjustLineHeightInTable", p.adjust_line_height_in_table),
        ("alignTablesRowByRow", p.align_tables_row_by_row),
        ("allowSpaceOfSameStyleInTable", p.allow_space_of_same_style_in_table),
        ("applyBreakingRules", p.apply_breaking_rules),
        ("balanceSingleByteDoubleByteWidth", p.balance_single_byte_double_byte_width),
        ("doNotAutofitConstrainedTables", p.do_not_autofit_constrained_tables),
        ("doNotBreakWrappedTables", p.do_not_break_wrapped_tables),
        ("doNotExpandShiftReturn", p.do_not_expand_shift_return),
        ("doNotSuppressIndentation", p.do_not_suppress_indentation),
        ("doNotUseHTMLParagraphAutoSpacing", p.do_not_use_html_paragraph_auto_spacing),
        ("doNotUseIndentAsNumberingTabStop", p.do_not_use_indent_as_numbering_tab_stop),
        ("doNotVertAlignCellWithSp", p.do_not_vert_align_cell_with_sp),
        ("footnoteLayoutLikeWW8", p.footnote_layout_like_ww8),
        ("growAutofit", p.grow_autofit),
        ("layoutRawTableWidth", p.layout_raw_table_width),
        ("mwSmallCaps", p.mw_small_caps),
        ("noColumnBalance", p.no_column_balance),
        ("noExtraLineSpacing", p.no_extra_line_spacing),
        ("noLeading", p.no_leading),
        ("noSpaceRaiseLower", p.no_space_raise_lower),
        ("noTabHangInd", p.no_tab_hang_ind),
        ("showBreaksInFrames", p.show_breaks_in_frames),
        ("spacingInWholePoints", p.spacing_in_whole_points),
        ("splitPgBreakAndParaMark", p.split_pg_break_and_para_mark),
        ("suppressBottomSpacing", p.suppress_bottom_spacing),
        ("suppressSpBfAfterPgBrk", p.suppress_sp_bf_after_pg_brk),
        ("suppressSpacingAtTopOfPage", p.suppress_spacing_at_top_of_page),
        ("suppressTopSpacing", p.suppress_top_spacing),
        ("suppressTopSpacingWP", p.suppress_top_spacing_wp),
        ("ulTrailSpace", p.ul_trail_space),
        ("useSingleBorderforContiguousCells", p.use_single_border_for_contiguous_cells),
        ("useWord2002TableStyleRules", p.use_word2002_table_style_rules),
        ("useWord97LineBreakRules", p.use_word97_line_break_rules),
        ("wpJustification", p.wp_justification),
    ]
}

/// The compatibility options a policy field stands for, as on/off `w:compatSetting`s.
fn setting_options(p: &LayoutPolicy) -> [(&'static str, bool); 4] {
    [
        ("overrideTableStyleFontSizeAndJustification", p.override_table_style_font_size_and_justification),
        ("enableOpenTypeFeatures", p.enable_open_type_features),
        ("allowHyphenationAtTrackBottom", p.allow_hyphenation_at_track_bottom),
        ("allowTextAfterFloatingTableBreak", p.allow_text_after_floating_table_break),
    ]
}

/// CT_Compat's children, in schema order: the `w:compatSetting`s follow.
const COMPAT_ORDER: &[&str] = &[
    "useSingleBorderforContiguousCells",
    "wpJustification",
    "noTabHangInd",
    "noLeading",
    "spaceForUL",
    "noColumnBalance",
    "balanceSingleByteDoubleByteWidth",
    "noExtraLineSpacing",
    "doNotLeaveBackslashAlone",
    "ulTrailSpace",
    "doNotExpandShiftReturn",
    "spacingInWholePoints",
    "lineWrapLikeWord6",
    "printBodyTextBeforeHeader",
    "printColBlack",
    "wpSpaceWidth",
    "showBreaksInFrames",
    "subFontBySize",
    "suppressBottomSpacing",
    "suppressTopSpacing",
    "suppressSpacingAtTopOfPage",
    "suppressTopSpacingWP",
    "suppressSpBfAfterPgBrk",
    "swapBordersFacingPages",
    "convMailMergeEsc",
    "truncateFontHeightsLikeWP6",
    "mwSmallCaps",
    "usePrinterMetrics",
    "doNotSuppressParagraphBorders",
    "wrapTrailSpaces",
    "footnoteLayoutLikeWW8",
    "shapeLayoutLikeWW8",
    "alignTablesRowByRow",
    "forgetLastTabAlignment",
    "adjustLineHeightInTable",
    "autoSpaceLikeWord95",
    "noSpaceRaiseLower",
    "doNotUseHTMLParagraphAutoSpacing",
    "layoutRawTableWidth",
    "layoutTableRowsApart",
    "useWord97LineBreakRules",
    "doNotBreakWrappedTables",
    "doNotSnapToGridInCell",
    "selectFldWithFirstOrLastChar",
    "applyBreakingRules",
    "doNotWrapTextWithPunct",
    "doNotUseEastAsianBreakRules",
    "useWord2002TableStyleRules",
    "growAutofit",
    "useFELayout",
    "useNormalStyleForList",
    "doNotUseIndentAsNumberingTabStop",
    "useAltKinsokuLineBreakRules",
    "allowSpaceOfSameStyleInTable",
    "doNotSuppressIndentation",
    "doNotAutofitConstrainedTables",
    "autofitToFirstFixedWidthCell",
    "underlineTabInNumList",
    "displayHangulFixedWidth",
    "splitPgBreakAndParaMark",
    "doNotVertAlignCellWithSp",
    "doNotBreakConstrainedForcedTable",
    "doNotVertAlignInTxbx",
    "useAnsiKerningPairs",
    "cachedColBalance",
];

/// The `w:compatSetting`s' namespace for Word's own settings.
const WORD_SETTINGS: &str = "http://schemas.microsoft.com/office/word";

/// Whether the reader reads `w:compat` child `name` as a policy field.
pub(crate) fn held_option(name: &str) -> bool {
    options(&LayoutPolicy::default()).iter().any(|(n, _)| *n == name)
}

/// Whether the reader reads a `w:compatSetting` of `name` as a policy field (the mode among them).
pub(crate) fn held_setting(name: &str) -> bool {
    name == "compatibilityMode"
        || name == "useWord2013TrackBottomHyphenation"
        || setting_options(&LayoutPolicy::default()).iter().any(|(n, _)| *n == name)
}

/// `w:compat` for policy `p` over the one `xml` holds: the options it holds written as the reader reads them (the
/// mode as `compatibilityMode`, while it isn't the mode a part without one reads as or the part names one), the
/// children it doesn't hold kept (`kept`: those `xml` holds, else those `p` keeps), in schema order. `None` when
/// nothing is left.
fn compat_xml(xml: &str, w: &str, p: &LayoutPolicy, kept: bool) -> Result<Option<String>, String> {
    let dom = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let old = dom.root_element().children().find(|c| is_w(*c, "compat"));
    let mut ordered: Vec<(usize, String)> = Vec::new();
    let mut rest: Vec<String> = Vec::new();
    let mut settings: Vec<String> = Vec::new();
    let mut named_mode = false;
    // Each child kept where its kind goes
    let mut keep = |c: roxmltree::Node, raw: String| {
        let name = c.tag_name().name();
        if is_w(c, "compatSetting") {
            settings.push(raw);
            return;
        }
        match COMPAT_ORDER.iter().position(|n| *n == name).filter(|_| c.tag_name().namespace() == Some(W)) {
            Some(k) => ordered.push((k, raw)),
            None => rest.push(raw),
        }
    };
    for c in old.into_iter().flat_map(|o| o.children()).filter(|c| c.is_element()) {
        if is_w(c, "compatSetting") {
            let name = attr(c, "name").unwrap_or("");
            named_mode |= name == "compatibilityMode";
            if !held_setting(name) && kept {
                keep(c, xml[c.range()].to_string());
            }
            continue;
        }
        if !(c.tag_name().namespace() == Some(W) && held_option(c.tag_name().name())) && kept {
            keep(c, xml[c.range()].to_string());
        }
    }
    // The namespaces the wrapper read declares itself, which the children kept as read may use
    let decls: String = old
        .and_then(|o| {
            let raw = &xml[o.range()];
            crate::docx::binding::tag_end(raw).map(|e| raw[..e].trim_end_matches('/'))
        })
        .into_iter()
        .flat_map(crate::docx::binding::tag_attrs)
        .filter(|(name, ..)| *name == "xmlns" || name.starts_with("xmlns:"))
        .map(|(name, value, _)| format!(" {name}=\"{value}\""))
        .collect();
    if !kept {
        // Each declaring what it uses that the part's root doesn't bind
        let root = dom.root_element();
        for f in p.other.iter() {
            let unbound: Vec<(String, String)> = f
                .bindings
                .iter()
                .filter(|(pre, uri)| root.lookup_namespace_uri((!pre.is_empty()).then_some(&**pre)) != Some(&**uri))
                .map(|(pre, uri)| (pre.to_string(), uri.to_string()))
                .collect();
            let raw = crate::docx::foreign::declaring(f, &unbound).map_or_else(|| f.payload.to_string(), |d| d.payload.to_string());
            crate::docx::foreign::reread(f, |c| keep(c, raw));
        }
    }
    drop(dom);
    for (name, on) in options(p) {
        if on {
            ordered.push((COMPAT_ORDER.iter().position(|n| *n == name).unwrap_or(COMPAT_ORDER.len()), format!("<{w}{name}/>")));
        }
    }
    ordered.sort_by_key(|(k, _)| *k);
    let setting = |name: &str, val: &str| format!("<{w}compatSetting {w}name=\"{name}\" {w}uri=\"{WORD_SETTINGS}\" {w}val=\"{val}\"/>");
    let mut written: Vec<String> = Vec::new();
    if named_mode || p.mode != 12 {
        written.push(setting("compatibilityMode", &p.mode.to_string()));
    }
    written.extend(setting_options(p).into_iter().filter(|(_, on)| *on).map(|(name, _)| setting(name, "1")));
    if p.word2013_track_bottom_hyphenation_off {
        written.push(setting("useWord2013TrackBottomHyphenation", "0"));
    }
    let children: String = ordered.into_iter().map(|(_, x)| x).chain(rest).chain(written).chain(settings).collect();
    Ok((!children.is_empty()).then(|| format!("<{w}compat{decls}>{children}</{w}compat>")))
}

/// `w:revisionView` showing insertions and deletions, formatting and comments as `show` says, and hiding the markup
/// area's indicators and the ink annotations as `hidden` says, over the one `xml` holds: its other attributes kept,
/// and those two as written while they say so. `None` when it shows them all and has nothing else.
fn revision_view_xml(
    xml: &str,
    w: &str,
    (ins_del, formatting, comments): (bool, bool, bool),
    hidden: (bool, bool),
) -> Result<Option<String>, String> {
    let dom = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let typed = ["insDel", "formatting", "comments"];
    let views = [("markup", hidden.0), ("inkAnnotations", hidden.1)];
    let el = child(dom.root_element(), "revisionView");
    let mut attrs: String = el
        .into_iter()
        .flat_map(|v| v.attributes())
        .filter(|a| matches!(a.namespace(), Some(W) | None) && !typed.contains(&a.name()))
        .filter(|a| views.iter().all(|(n, hide)| a.name() != *n || crate::docx::xml::on_off_str(Some(a.value())) != *hide))
        .map(|a| format!(" {w}{}=\"{}\"", a.name(), props::esc(a.value())))
        .collect();
    for (name, hide) in views {
        let as_read = el.and_then(|v| v.attributes().find(|a| a.name() == name)).is_some_and(|a| !crate::docx::xml::on_off_str(Some(a.value())));
        if hide && !as_read {
            attrs.push_str(&format!(" {w}{name}=\"0\""));
        }
    }
    for (name, on) in typed.into_iter().zip([ins_del, formatting, comments]) {
        if !on {
            attrs.push_str(&format!(" {w}{name}=\"0\""));
        }
    }
    Ok((!attrs.is_empty()).then(|| format!("<{w}revisionView{attrs}/>")))
}

/// `w:clrSchemeMapping` of `m`, every role written.
fn colour_map_xml(m: &ColourMap, w: &str) -> String {
    let slot = |s: SchemeSlot| match s {
        SchemeSlot::Dk1 => "dark1".to_string(),
        SchemeSlot::Lt1 => "light1".to_string(),
        SchemeSlot::Dk2 => "dark2".to_string(),
        SchemeSlot::Lt2 => "light2".to_string(),
        SchemeSlot::Hlink => "hyperlink".to_string(),
        SchemeSlot::FolHlink => "followedHyperlink".to_string(),
        SchemeSlot::Accent(n) => format!("accent{n}"),
        other => other.name(),
    };
    let roles = [("bg1", m.bg1), ("t1", m.tx1), ("bg2", m.bg2), ("t2", m.tx2)]
        .into_iter()
        .chain((1..=6).map(|k| (["accent1", "accent2", "accent3", "accent4", "accent5", "accent6"][k - 1], m.accents[k - 1])))
        .chain([("hyperlink", m.hlink), ("followedHyperlink", m.fol_hlink)]);
    let attrs: String = roles.map(|(role, s)| format!(" {w}{role}=\"{}\"", slot(s))).collect();
    format!("<{w}clrSchemeMapping{attrs}/>")
}
