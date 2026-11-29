//! Content control kind elements

use std::ops::Range;

use super::super::binding::{tag_attrs, tag_end, unescape};
use super::super::model::{ControlAppearance, ControlBinding, ControlKind, ControlProps, DateStorage, KindXml, Lock};
use super::props::esc;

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

/// A date control's `w:date`: as read while its settings are; else the element as read with the settings that changed
/// set in it, or (for one not read) one from its settings.
pub(super) fn date_xml(w: &str, p: &ControlProps) -> String {
    let ControlKind::Date { format, lid, calendar, storage, full_date } = &p.kind else { return String::new() };
    let x = match &p.kind_xml {
        Some(k) if k.kind == p.kind => return k.xml.clone(),
        Some(KindXml { xml, kind: ControlKind::Date { format: f0, lid: l0, calendar: c0, storage: s0, full_date: d0 } }) => {
            let mut x = xml.clone();
            if format != f0 {
                x = with_child_val(&x, "dateFormat", format, w, None);
            }
            // A locale is set, never cleared: no edit takes one away.
            if let Some(l) = lid.as_deref().filter(|_| lid != l0) {
                x = with_child_val(&x, "lid", l, w, Some("dateFormat"));
            }
            let calendar = calendar.as_deref().filter(|_| calendar != c0);
            let x = date_storage_xml(Some(&x), format, lid.as_deref(), calendar, storage.filter(|_| storage != s0), w);
            if full_date == d0 {
                return x;
            }
            x
        }
        _ if calendar.is_none() && storage.is_none() => format!(
            "<{w}date><{w}dateFormat {w}val=\"{}\"/>{}<{w}storeMappedDataAs {w}val=\"dateTime\"/><{w}calendar {w}val=\"gregorian\"/></{w}date>",
            esc(format),
            lid.as_ref().map_or(String::new(), |l| format!("<{w}lid {w}val=\"{}\"/>", esc(l)))
        ),
        _ => date_storage_xml(None, format, lid.as_deref(), calendar.as_deref(), *storage, w),
    };
    with_full_date(&x, full_date.as_deref()).unwrap_or(x)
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

/// A `w:date` (`xml` as kept, or one of `format`) with its calendar and storage set where given.
fn date_storage_xml(xml: Option<&str>, format: &str, lid: Option<&str>, calendar: Option<&str>, storage: Option<DateStorage>, w: &str) -> String {
    let mut x = xml.map_or_else(
        || {
            let lid = lid.map(|l| format!("<{w}lid {w}val=\"{}\"/>", esc(l))).unwrap_or_default();
            format!("<{w}date><{w}dateFormat {w}val=\"{}\"/>{lid}</{w}date>", esc(format))
        },
        str::to_string,
    );
    let after_lid = if own_child(&x, "lid").is_some() { "lid" } else { "dateFormat" };
    if let Some(s) = storage {
        x = with_child_val(&x, "storeMappedDataAs", storage_val(s), w, Some(after_lid));
    }
    if let Some(cal) = calendar {
        let after = if own_child(&x, "storeMappedDataAs").is_some() { "storeMappedDataAs" } else { after_lid };
        x = with_child_val(&x, "calendar", cal, w, Some(after));
    }
    x
}

/// A `w:date` with the full date `want` (`w:fullDate` in the element's own prefix, else in none, either quote,
/// replaced), or without one, in the element's own prefix. `None` when it already is so.
fn with_full_date(xml: &str, want: Option<&str>) -> Option<String> {
    let end = tag_end(xml)?;
    let mut head = xml[..end].to_string();
    let name_end = head.find(|c: char| c.is_whitespace() || c == '/').unwrap_or(head.len());
    let prefix = head.get(1..name_end).and_then(|n| n.split_once(':')).map_or(String::new(), |(p, _)| format!("{p}:"));
    let have = own_attr(&head, &prefix, "fullDate").map(|(v, r)| (unescape(v), r));
    if have.as_ref().map(|(v, _)| v.as_str()) == want {
        return None;
    }
    if let Some((_, r)) = have {
        head.replace_range(head[..r.start].trim_end().len()..r.end, "");
    }
    if let Some(f) = want {
        head.insert_str(name_end, &format!(" {prefix}fullDate=\"{}\"", esc(f)));
    }
    Some(head + &xml[end..])
}

/// Element `xml` with its child `local`'s `val` set to `val`: a child it doesn't have is added (after child `after`,
/// else first), written with prefix `w`.
fn with_child_val(xml: &str, local: &str, val: &str, w: &str, after: Option<&str>) -> String {
    if let Some((start, head, _)) = own_child(xml, local) {
        let tag = &xml[start..head];
        let prefix = tag.get(1..name_end(tag)).and_then(|n| n.split_once(':')).map_or(String::new(), |(p, _)| format!("{p}:"));
        let new = match own_attr(tag, &prefix, "val") {
            Some((v, r)) => {
                let to = r.end - 1;
                let from = to - v.len();
                // Its own quotes kept
                let v = if tag[..from].ends_with('\'') { esc(val).replace('\'', "&apos;") } else { esc(val) };
                format!("{}{v}{}", &tag[..from], &tag[to..])
            }
            None => {
                let at = name_end(tag);
                format!("{} {w}val=\"{}\"{}", &tag[..at], esc(val), &tag[at..])
            }
        };
        return format!("{}{new}{}", &xml[..start], &xml[head..]);
    }
    let child = format!("<{w}{local} {w}val=\"{}\"/>", esc(val));
    if let Some((_, _, at)) = after.and_then(|a| own_child(xml, a)) {
        return format!("{}{child}{}", &xml[..at], &xml[at..]);
    }
    let Some(at) = tag_end(xml).map(|e| e + 1) else { return format!("{xml}{child}") };
    // A root without children opens for the child
    match xml[..at].strip_suffix("/>") {
        Some(head) => {
            let name = &xml[1..name_end(xml)];
            format!("{}>{child}</{name}>{}", head.trim_end(), &xml[at..])
        }
        None => format!("{}{child}{}", &xml[..at], &xml[at..]),
    }
}

fn name_end(tag: &str) -> usize {
    tag.find(|c: char| c.is_whitespace() || c == '/' || c == '>').unwrap_or(tag.len())
}

/// Attribute `local` of start tag `head` in the element's own `prefix` (with its colon), else in none: its value as
/// written and its range.
fn own_attr<'a>(head: &'a str, prefix: &str, local: &str) -> Option<(&'a str, Range<usize>)> {
    let named = |p: &str| tag_attrs(head).find(|(n, ..)| n.strip_prefix(p) == Some(local)).map(|(_, v, r)| (v, r));
    named(prefix).or_else(|| named(""))
}

/// Element `xml`'s first child `local` in the element's own prefix: where it starts, where its start tag ends and
/// where it ends.
fn own_child(xml: &str, local: &str) -> Option<(usize, usize, usize)> {
    let root = tag_end(xml)?;
    if xml[..root].ends_with('/') {
        return None;
    }
    let prefix = xml.get(1..name_end(xml))?.split_once(':').map_or("", |(p, _)| p);
    let (mut k, mut depth, mut open) = (root + 1, 0usize, None);
    while let Some(lt) = xml[k..].find('<').map(|i| k + i) {
        let rest = &xml[lt..];
        if let Some((_, close)) = [("<!--", "-->"), ("<![CDATA[", "]]>"), ("<?", "?>")].into_iter().find(|(o, _)| rest.starts_with(o)) {
            k = lt + rest.find(close)? + close.len();
            continue;
        }
        let end = lt + tag_end(rest)? + 1;
        if rest.starts_with("</") {
            // The root's end
            depth = depth.checked_sub(1)?;
            if let Some((start, head)) = open.filter(|_| depth == 0) {
                return Some((start, head, end));
            }
        } else {
            let name = rest.get(1..name_end(rest))?;
            let ours = depth == 0 && name.split_once(':').map_or(("", name), |(p, l)| (p, l)) == (prefix, local);
            let empty = xml[..end].ends_with("/>");
            match (ours, empty) {
                (true, true) => return Some((lt, end, end)),
                (true, false) => open = Some((lt, end)),
                _ => {}
            }
            depth += usize::from(!empty);
        }
        k = end;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::{date_xml, with_child_val};
    use crate::docx::model::{ControlKind, ControlProps, KindXml};

    #[test]
    fn a_child_value_is_set_where_its_attribute_is() {
        let x = r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val = "M/d/yyyy"/></w:date>"#;
        assert_eq!(
            with_child_val(x, "dateFormat", "d MMM", "w:", None),
            r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val = "d MMM"/></w:date>"#
        );
        let x = r#"<w:date><w:dateFormat w:x="1"/></w:date>"#;
        assert_eq!(with_child_val(x, "dateFormat", "d", "w:", None), r#"<w:date><w:dateFormat w:val="d" w:x="1"/></w:date>"#);
    }

    #[test]
    fn a_child_goes_inside_a_root_without_children() {
        let x = r#"<w:date w:fullDate="2026-01-01T00:00:00Z"/>"#;
        let with = with_child_val(x, "dateFormat", "d", "w:", None);
        assert_eq!(with, r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val="d"/></w:date>"#);
        assert_eq!(
            with_child_val(&with, "lid", "en-GB", "w:", Some("dateFormat")),
            r#"<w:date w:fullDate="2026-01-01T00:00:00Z"><w:dateFormat w:val="d"/><w:lid w:val="en-GB"/></w:date>"#
        );
        assert_eq!(with_child_val("<w:date/>", "lid", "en-GB", "w:", Some("dateFormat")), r#"<w:date><w:lid w:val="en-GB"/></w:date>"#);
    }

    #[test]
    fn a_child_goes_after_a_siblings_end_tag() {
        let x = r#"<w:date><w:lid w:val="en-US"></w:lid></w:date>"#;
        assert_eq!(
            with_child_val(x, "storeMappedDataAs", "date", "w:", Some("lid")),
            r#"<w:date><w:lid w:val="en-US"></w:lid><w:storeMappedDataAs w:val="date"/></w:date>"#
        );
        let x = r#"<w:date><w:lid w:val="en-US"><x:y xmlns:x="urn:x"><w:lid/></x:y></w:lid ></w:date>"#;
        assert_eq!(
            with_child_val(x, "storeMappedDataAs", "date", "w:", Some("lid")),
            r#"<w:date><w:lid w:val="en-US"><x:y xmlns:x="urn:x"><w:lid/></x:y></w:lid ><w:storeMappedDataAs w:val="date"/></w:date>"#
        );
    }

    #[test]
    fn a_child_is_one_of_the_elements_own_children() {
        let x =
            r#"<w:date><w:dateFormat w:val="d"/><x:ext xmlns:x="urn:x"><w:lid w:val="fr-FR"/></x:ext><x:lid xmlns:x="urn:x" x:val="no"/></w:date>"#;
        assert_eq!(
            with_child_val(x, "lid", "en-GB", "w:", Some("dateFormat")),
            r#"<w:date><w:dateFormat w:val="d"/><w:lid w:val="en-GB"/><x:ext xmlns:x="urn:x"><w:lid w:val="fr-FR"/></x:ext><x:lid xmlns:x="urn:x" x:val="no"/></w:date>"#
        );
        let x = r#"<w:date><w:lid x:val="no" w:val='en-US' xmlns:x="urn:x"/></w:date>"#;
        assert_eq!(with_child_val(x, "lid", "it's", "w:", None), r#"<w:date><w:lid x:val="no" w:val='it&apos;s' xmlns:x="urn:x"/></w:date>"#);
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
            date_xml("w:", &props),
            r#"<w:date w:fullDate="2027-02-03T00:00:00Z" x:fullDate="1999-01-01T00:00:00Z" xmlns:x="urn:x"><w:dateFormat w:val="d"/></w:date>"#
        );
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
            let out = date_xml("w:", &props(x, Some("2027-02-03T00:00:00Z")));
            let xml = out.replacen("<w:date", "<w:date xmlns:w=\"urn:w\"", 1);
            let doc = roxmltree::Document::parse(&xml).unwrap_or_else(|e| panic!("well formed: {out}: {e}"));
            let dates: Vec<_> = doc.root_element().attributes().filter(|a| a.name() == "fullDate").map(|a| a.value()).collect();
            assert_eq!(dates, ["2027-02-03T00:00:00Z"], "{out}");
        }
        // Spaces around `=`: without a date it goes; kept, the element is as read.
        let spaced = r#"<w:date w:fullDate = "2026-01-01T00:00:00Z"><w:dateFormat w:val="M/d/yyyy"/></w:date>"#;
        let out = date_xml("w:", &props(spaced, None));
        assert!(!out.contains("fullDate"), "{out}");
        assert_eq!(date_xml("w:", &props(spaced, Some("2026-01-01T00:00:00Z"))), spaced);
    }
}
