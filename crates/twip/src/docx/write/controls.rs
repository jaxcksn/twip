//! Content control kind elements

use roxmltree::Node;

use super::super::binding::{tag_attrs, tag_end, unescape};
use super::super::model::{ControlAppearance, ControlBinding, ControlKind, ControlProps, DateStorage, KindXml, Lock};
use super::super::xml::W;
use super::props::{Cx, esc};

/// The `w:lock` value of `l`, `None` for no lock.
pub(crate) fn lock_val(l: Lock) -> Option<&'static str> {
    match l {
        Lock::None => None,
        Lock::ControlLocked => Some("sdtLocked"),
        Lock::ContentLocked => Some("contentLocked"),
        Lock::Both => Some("sdtContentLocked"),
    }
}

/// The `w15:appearance` value of `a`.
pub(super) fn appearance_val(a: ControlAppearance) -> &'static str {
    match a {
        ControlAppearance::BoundingBox => "boundingBox",
        ControlAppearance::Tags => "tags",
        ControlAppearance::Hidden => "hidden",
    }
}

/// The `w:storeMappedDataAs` value of `s`.
fn storage_val(s: DateStorage) -> &'static str {
    match s {
        DateStorage::Text => "text",
        DateStorage::Date => "date",
        DateStorage::DateTime => "dateTime",
    }
}

/// A date control's `w:date` in the part `cx` describes: as read while its settings are; else the element as read
/// with the settings that changed set in it, or (for one not read, or one that doesn't read there) one from its
/// settings.
pub(super) fn date_xml(cx: &Cx, p: &ControlProps) -> String {
    let ControlKind::Date { format, lid, calendar, storage, full_date } = &p.kind else { return String::new() };
    match &p.kind_xml {
        Some(k) if k.kind == p.kind => return k.xml.clone(),
        Some(KindXml { xml, kind: ControlKind::Date { format: f0, lid: l0, calendar: c0, storage: s0, full_date: d0 } }) => {
            let kept = || {
                let mut x = xml.clone();
                if format != f0 {
                    x = with_child_val(cx, &x, "dateFormat", format, None)?;
                }
                // A locale is set, never cleared: no edit takes one away.
                if let Some(l) = lid.as_deref().filter(|_| lid != l0) {
                    x = with_child_val(cx, &x, "lid", l, Some("dateFormat"))?;
                }
                let calendar = calendar.as_deref().filter(|_| calendar != c0);
                x = date_storage_xml(cx, x, calendar, storage.filter(|_| storage != s0))?;
                if full_date != d0 {
                    x = with_full_date(cx, &x, full_date.as_deref())?;
                }
                Some(x)
            };
            if let Some(x) = kept() {
                return x;
            }
        }
        _ => {}
    }
    // One from its settings
    let w = &cx.w;
    let (calendar, storage) = match (calendar.as_deref(), storage) {
        (None, None) => (Some("gregorian"), Some(DateStorage::DateTime)),
        (c, s) => (c, *s),
    };
    let child = |name: &str, v: Option<&str>| v.map_or(String::new(), |v| format!("<{w}{name} {w}val=\"{}\"/>", esc(v)));
    format!(
        "<{w}date{}>{}{}{}{}</{w}date>",
        full_date.as_deref().map_or(String::new(), |f| format!(" {w}fullDate=\"{}\"", esc(f))),
        child("dateFormat", Some(format)),
        child("lid", lid.as_deref()),
        child("storeMappedDataAs", storage.map(storage_val)),
        child("calendar", calendar)
    )
}

/// The `val` attribute (any prefix) of element `x`'s start tag, unescaped.
pub(super) fn val(x: &str) -> Option<String> {
    attribute(x, "val")
}

/// Attribute `local` (any prefix) of element `x`'s start tag, unescaped.
fn attribute(x: &str, local: &str) -> Option<String> {
    let head = &x[..tag_end(x)?];
    tag_attrs(head).find(|(name, ..)| name.rsplit(':').next() == Some(local)).map(|(_, v, _)| unescape(v))
}

/// A `w:placeholder`'s building block name (its `w:docPart`'s `val`, any prefix).
pub(super) fn placeholder_of(x: &str) -> Option<String> {
    let mut from = 1;
    while let Some(k) = x[from..].find('<').map(|k| from + k) {
        let name = x[k + 1..].split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or_default();
        if name.rsplit(':').next() == Some("docPart") {
            return val(&x[k..]);
        }
        from = k + 1;
    }
    None
}

/// A `w:dataBinding`'s attributes.
pub(super) fn binding_of(x: &str) -> ControlBinding {
    ControlBinding { xpath: attribute(x, "xpath"), prefix_mappings: attribute(x, "prefixMappings"), store_item_id: attribute(x, "storeItemID") }
}

/// A `w:placeholder` naming building block `name`, in the main namespace's prefix `w`.
pub(super) fn placeholder_xml(w: &str, name: &str) -> String {
    format!("<{w}placeholder><{w}docPart {w}val=\"{}\"/></{w}placeholder>", esc(name))
}

/// A `w:dataBinding` of `b`, in the main namespace's prefix `w`.
pub(super) fn binding_xml(w: &str, b: &ControlBinding) -> String {
    let mut x = format!("<{w}dataBinding");
    if let Some(p) = &b.prefix_mappings {
        x.push_str(&format!(" {w}prefixMappings=\"{}\"", esc(p)));
    }
    if let Some(p) = &b.xpath {
        x.push_str(&format!(" {w}xpath=\"{}\"", esc(p)));
    }
    if let Some(i) = &b.store_item_id {
        x.push_str(&format!(" {w}storeItemID=\"{}\"", esc(i)));
    }
    x + "/>"
}

/// A checkbox's `w14:checkbox` once its symbols are set (from its settings, `checked` as given; Word's font for a
/// symbol without one): `None` while it keeps its element as read, or for a new one whose symbols weren't set.
pub(super) fn checkbox_edited(p: &ControlProps, checked: bool) -> Option<String> {
    let ControlKind::Checkbox { checked: on, unchecked: off, checked_font, unchecked_font, .. } = &p.kind else { return None };
    match &p.kind_xml {
        Some(k) if k.kind == p.kind => return None,
        None if checked_font.is_none() && unchecked_font.is_none() => return None,
        _ => {}
    }
    let font = |f: &Option<String>| esc(f.as_deref().unwrap_or("MS Gothic"));
    Some(format!(
        r#"<w14:checkbox xmlns:w14="{}"><w14:checked w14:val="{}"/><w14:checkedState w14:val="{:04X}" w14:font="{}"/><w14:uncheckedState w14:val="{:04X}" w14:font="{}"/></w14:checkbox>"#,
        super::super::xml::W14,
        u8::from(checked),
        *on as u32,
        font(checked_font),
        *off as u32,
        font(unchecked_font)
    ))
}

/// A kept `w:date` with its calendar and storage set where given, as [`with_child_val`].
fn date_storage_xml(cx: &Cx, mut x: String, calendar: Option<&str>, storage: Option<DateStorage>) -> Option<String> {
    let has = |x: &str, local: &str| read(cx, x, |el, _| Some(own_child(el, local).is_some()));
    let after_lid = if has(&x, "lid")? { "lid" } else { "dateFormat" };
    if let Some(s) = storage {
        x = with_child_val(cx, &x, "storeMappedDataAs", storage_val(s), Some(after_lid))?;
    }
    if let Some(cal) = calendar {
        let after = if has(&x, "storeMappedDataAs")? { "storeMappedDataAs" } else { after_lid };
        x = with_child_val(cx, &x, "calendar", cal, Some(after))?;
    }
    Some(x)
}

/// A `w:date` with the full date `want` (its `w:fullDate`, any prefix, else one in no namespace, replaced), or without
/// one (neither), in the element's own prefix; `None` when it doesn't read in the part `cx` describes.
fn with_full_date(cx: &Cx, xml: &str, want: Option<&str>) -> Option<String> {
    let (have, gone, end) = read(cx, xml, |el, base| {
        let at = |a: roxmltree::Attribute| a.range().start - base..a.range().end - base;
        let have = own_attr(el, "fullDate").map(|a| (Some(a.value()) == want, at(a)));
        let gone: Vec<_> =
            el.attributes().filter(|a| want.is_none() && a.name() == "fullDate" && a.namespace().is_none_or(|ns| ns == W)).map(at).collect();
        Some((have, gone, tag_end(xml)?))
    })?;
    match &have {
        Some((true, _)) => return Some(xml.to_string()),
        None if want.is_none() => return Some(xml.to_string()),
        _ => {}
    }
    let mut head = xml[..end].to_string();
    let at = name_end(&head);
    let prefix = head[1..at].split_once(':').map_or(String::new(), |(p, _)| format!("{p}:"));
    let mut cut: Vec<_> = have.map(|(_, r)| r).into_iter().chain(gone).collect();
    cut.sort_unstable_by_key(|r| std::cmp::Reverse(r.start));
    cut.dedup();
    for r in cut {
        head.replace_range(head[..r.start].trim_end().len()..r.end, "");
    }
    if let Some(f) = want {
        head.insert_str(at, &format!(" {prefix}fullDate=\"{}\"", esc(f)));
    }
    Some(head + &xml[end..])
}

/// Element `xml` with its child `local`'s `val` set to `val`: a child it doesn't have is added (after child `after`,
/// else first), written in the part's main prefix. Children and attributes are the element's in the main namespace,
/// whatever their prefix, as the part `cx` binds them; `None` when it doesn't read there.
fn with_child_val(cx: &Cx, xml: &str, local: &str, val: &str, after: Option<&str>) -> Option<String> {
    let w = &cx.w;
    read(cx, xml, |el, base| {
        if let Some(c) = own_child(el, local) {
            return Some(match own_attr(c, "val") {
                Some(a) => {
                    let (from, to) = (a.range_value().start - base, a.range_value().end - base);
                    // Its own quotes kept
                    let v = if xml[..from].ends_with('\'') { esc(val).replace('\'', "&apos;") } else { esc(val) };
                    format!("{}{v}{}", &xml[..from], &xml[to..])
                }
                None => {
                    let start = c.range().start - base;
                    let at = start + name_end(&xml[start..]);
                    format!("{} {w}val=\"{}\"{}", &xml[..at], esc(val), &xml[at..])
                }
            });
        }
        let child = format!("<{w}{local} {w}val=\"{}\"/>", esc(val));
        if let Some(c) = after.and_then(|a| own_child(el, a)) {
            let at = c.range().end - base;
            return Some(format!("{}{child}{}", &xml[..at], &xml[at..]));
        }
        let at = tag_end(xml)? + 1;
        // A root without children opens for the child
        Some(match xml[..at].strip_suffix("/>") {
            Some(head) => {
                let name = &xml[1..name_end(xml)];
                format!("{}>{child}</{name}>{}", head.trim_end(), &xml[at..])
            }
            None => format!("{}{child}{}", &xml[..at], &xml[at..]),
        })
    })
}

fn name_end(tag: &str) -> usize {
    tag.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(tag.len())
}

/// Element `xml` read in the part `cx` describes: `f` of it and where `xml` starts in the text read.
fn read<T>(cx: &Cx, xml: &str, f: impl FnOnce(Node, usize) -> Option<T>) -> Option<T> {
    cx.parse(xml, |_, el| f(el, el.range().start)).flatten()
}

/// Attribute `local` of `el` in the main namespace (any prefix), else in none, as the reader reads it.
fn own_attr<'a, 'i>(el: Node<'a, 'i>, local: &str) -> Option<roxmltree::Attribute<'a, 'i>> {
    let named = |ns| el.attributes().find(|a| a.namespace() == ns && a.name() == local);
    named(Some(W)).or_else(|| named(None))
}

/// `el`'s first child `local` in the main namespace, any prefix.
fn own_child<'a, 'i>(el: Node<'a, 'i>, local: &str) -> Option<Node<'a, 'i>> {
    el.children().find(|c| c.tag_name().namespace() == Some(W) && c.tag_name().name() == local)
}

#[cfg(test)]
mod tests {
    use super::{date_xml, with_child_val};
    use crate::docx::model::{ControlKind, ControlProps, KindXml};
    use crate::docx::write::props::Cx;
    use crate::docx::xml::W;

    /// A part binding `w` and `q` to the main namespace.
    fn cx() -> Cx {
        Cx::of_xml(&format!(r#"<w:document xmlns:w="{W}" xmlns:q="{W}">"#))
    }

    #[test]
    fn a_child_and_its_value_are_the_main_namespaces_in_any_prefix() {
        let date = |format: &str, full: Option<&str>| ControlKind::Date {
            format: format.into(),
            lid: None,
            calendar: None,
            storage: None,
            full_date: full.map(str::to_string),
        };
        let edit = |x: &str| {
            let props = ControlProps {
                kind: date("d MMM", Some("2027-02-03T00:00:00Z")),
                kind_xml: Some(KindXml { xml: x.into(), kind: date("d", Some("2026-01-01T00:00:00Z")) }),
                ..ControlProps::default()
            };
            date_xml(&cx(), &props)
        };
        assert_eq!(
            edit(r#"<w:date q:fullDate="2026-01-01T00:00:00Z"><q:dateFormat q:val="d"/></w:date>"#),
            r#"<w:date w:fullDate="2027-02-03T00:00:00Z"><q:dateFormat q:val="d MMM"/></w:date>"#
        );
        assert_eq!(
            edit(r#"<w:date><w:dateFormat q:val="d"/><x:dateFormat xmlns:x="urn:x" x:val="d"/></w:date>"#),
            r#"<w:date w:fullDate="2027-02-03T00:00:00Z"><w:dateFormat q:val="d MMM"/><x:dateFormat xmlns:x="urn:x" x:val="d"/></w:date>"#
        );
        // Not read in the part: one from its settings
        assert_eq!(
            edit(r#"<w:date><z:dateFormat z:val="d"/></w:date>"#),
            r#"<w:date w:fullDate="2027-02-03T00:00:00Z"><w:dateFormat w:val="d MMM"/><w:storeMappedDataAs w:val="dateTime"/><w:calendar w:val="gregorian"/></w:date>"#
        );
    }

    #[test]
    fn a_child_value_is_set_where_its_attribute_is() {
        let x = r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val = "M/d/yyyy"/></w:date>"#;
        assert_eq!(
            with_child_val(&cx(), x, "dateFormat", "d MMM", None).expect("reads"),
            r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val = "d MMM"/></w:date>"#
        );
        let x = r#"<w:date><w:dateFormat w:x="1"/></w:date>"#;
        assert_eq!(with_child_val(&cx(), x, "dateFormat", "d", None).expect("reads"), r#"<w:date><w:dateFormat w:val="d" w:x="1"/></w:date>"#);
    }

    #[test]
    fn a_child_goes_inside_a_root_without_children() {
        let x = r#"<w:date w:fullDate="2026-01-01T00:00:00Z"/>"#;
        let with = with_child_val(&cx(), x, "dateFormat", "d", None).expect("reads");
        assert_eq!(with, r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val="d"/></w:date>"#);
        assert_eq!(
            with_child_val(&cx(), &with, "lid", "en-GB", Some("dateFormat")).expect("reads"),
            r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val="d"/><w:lid w:val="en-GB"/></w:date>"#
        );
        assert_eq!(
            with_child_val(&cx(), "<w:date/>", "lid", "en-GB", Some("dateFormat")).expect("reads"),
            r#"<w:date><w:lid w:val="en-GB"/></w:date>"#
        );
    }

    #[test]
    fn a_child_goes_after_a_siblings_end_tag() {
        let x = r#"<w:date><w:lid w:val="en-US"></w:lid></w:date>"#;
        assert_eq!(
            with_child_val(&cx(), x, "storeMappedDataAs", "date", Some("lid")).expect("reads"),
            r#"<w:date><w:lid w:val="en-US"></w:lid><w:storeMappedDataAs w:val="date"/></w:date>"#
        );
        let x = r#"<w:date><w:lid w:val="en-US"><x:y xmlns:x="urn:x"><w:lid/></x:y></w:lid ></w:date>"#;
        assert_eq!(
            with_child_val(&cx(), x, "storeMappedDataAs", "date", Some("lid")).expect("reads"),
            r#"<w:date><w:lid w:val="en-US"><x:y xmlns:x="urn:x"><w:lid/></x:y></w:lid ><w:storeMappedDataAs w:val="date"/></w:date>"#
        );
    }

    #[test]
    fn a_child_is_one_of_the_elements_own_children() {
        let x =
            r#"<w:date><w:dateFormat w:val="d"/><x:ext xmlns:x="urn:x"><w:lid w:val="fr-FR"/></x:ext><x:lid xmlns:x="urn:x" x:val="no"/></w:date>"#;
        assert_eq!(
            with_child_val(&cx(), x, "lid", "en-GB", Some("dateFormat")).expect("reads"),
            r#"<w:date><w:dateFormat w:val="d"/><w:lid w:val="en-GB"/><x:ext xmlns:x="urn:x"><w:lid w:val="fr-FR"/></x:ext><x:lid xmlns:x="urn:x" x:val="no"/></w:date>"#
        );
        let x = r#"<w:date><w:lid x:val="no" w:val='en-US' xmlns:x="urn:x"/></w:date>"#;
        assert_eq!(
            with_child_val(&cx(), x, "lid", "it's", None).expect("reads"),
            r#"<w:date><w:lid x:val="no" w:val='it&apos;s' xmlns:x="urn:x"/></w:date>"#
        );
    }

    #[test]
    fn a_dates_full_date_is_its_own_not_an_extensions() {
        let date = |full: Option<&str>| ControlKind::Date {
            format: "d".into(),
            lid: None,
            calendar: None,
            storage: None,
            full_date: full.map(str::to_string),
        };
        let x = r#"<w:date x:fullDate="1999-01-01T00:00:00Z" w:fullDate="2026-01-01T00:00:00Z" xmlns:x="urn:x"><w:dateFormat w:val="d"/></w:date>"#;
        let props = ControlProps {
            kind: date(Some("2027-02-03T00:00:00Z")),
            kind_xml: Some(KindXml { xml: x.into(), kind: date(Some("2026-01-01T00:00:00Z")) }),
            ..ControlProps::default()
        };
        assert_eq!(
            date_xml(&cx(), &props),
            r#"<w:date w:fullDate="2027-02-03T00:00:00Z" x:fullDate="1999-01-01T00:00:00Z" xmlns:x="urn:x"><w:dateFormat w:val="d"/></w:date>"#
        );
        // Cleared: the main namespace's in any prefix and the one in none go
        let x = r#"<w:date fullDate="2025-01-01T00:00:00Z" x:fullDate="1999-01-01T00:00:00Z" q:fullDate="2026-01-01T00:00:00Z" xmlns:x="urn:x"><w:dateFormat w:val="d"/></w:date>"#;
        let props = ControlProps {
            kind: date(None),
            kind_xml: Some(KindXml { xml: x.into(), kind: date(Some("2026-01-01T00:00:00Z")) }),
            ..ControlProps::default()
        };
        assert_eq!(date_xml(&cx(), &props), r#"<w:date x:fullDate="1999-01-01T00:00:00Z" xmlns:x="urn:x"><w:dateFormat w:val="d"/></w:date>"#);
    }

    #[test]
    fn a_date_read_in_prefixes_bound_above_it_is_set_in_place() {
        let body = format!(
            r#"<w:p><w:sdt xmlns:d="{W}" xmlns:x="urn:x"><w:sdtPr><d:date x:keep="1" d:fullDate="2026-01-01T00:00:00Z"><d:dateFormat d:val="d"/></d:date></w:sdtPr><w:sdtContent><w:r><w:t>1</w:t></w:r></w:sdtContent></w:sdt></w:p>"#
        );
        let doc = crate::docx::read(&crate::layout::tests::shapes::bytes(&body).expect("a package")).expect("reads");
        let mut props = doc.controls.values().next().expect("a control").props.clone();
        let ControlKind::Date { format, .. } = &mut props.kind else { panic!("a date: {:?}", props.kind) };
        *format = "d MMM".into();
        let out = date_xml(&cx(), &props);
        assert!(out.contains(r#"x:keep="1""#) && out.contains(r#"<d:dateFormat d:val="d MMM"/>"#), "{out}");
        assert!(cx().parse(&out, |_, el| el.tag_name().namespace() == Some(W)).unwrap_or(false), "{out}");
    }

    #[test]
    fn a_dates_full_date_is_replaced_whatever_its_quotes() {
        let date = |full: Option<&str>| ControlKind::Date {
            format: "M/d/yyyy".into(),
            lid: None,
            calendar: None,
            storage: None,
            full_date: full.map(str::to_string),
        };
        let props = |x: &str, now: Option<&str>| ControlProps {
            kind: date(now),
            kind_xml: Some(KindXml { xml: x.into(), kind: date(Some("2026-01-01T00:00:00Z")) }),
            ..ControlProps::default()
        };
        for x in [
            r#"<w:date w:fullDate='2026-01-01T00:00:00Z'><w:dateFormat w:val="M/d/yyyy"/></w:date>"#,
            r#"<w:date w:x="a>b" w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val="M/d/yyyy"/></w:date>"#,
        ] {
            let out = date_xml(&cx(), &props(x, Some("2027-02-03T00:00:00Z")));
            let xml = out.replacen("<w:date", "<w:date xmlns:w=\"urn:w\"", 1);
            let doc = roxmltree::Document::parse(&xml).unwrap_or_else(|e| panic!("well formed: {out}: {e}"));
            let dates: Vec<_> = doc.root_element().attributes().filter(|a| a.name() == "fullDate").map(|a| a.value()).collect();
            assert_eq!(dates, ["2027-02-03T00:00:00Z"], "{out}");
        }
        // Spaces around `=`: without a date it goes; kept, the element is as read.
        let spaced = r#"<w:date w:fullDate = "2026-01-01T00:00:00Z"><w:dateFormat w:val="M/d/yyyy"/></w:date>"#;
        let out = date_xml(&cx(), &props(spaced, None));
        assert!(!out.contains("fullDate"), "{out}");
        assert_eq!(date_xml(&cx(), &props(spaced, Some("2026-01-01T00:00:00Z"))), spaced);
    }
}
