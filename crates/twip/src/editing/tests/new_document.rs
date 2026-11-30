//! A new document: built from built-in defaults, as the blank package reads

use super::super::Editor;
use super::super::inspect::inspect;
use super::fonts;

/// The editor's document dump, then every laid-out page.
fn dump(e: &mut Editor) -> String {
    let v = inspect(e, "dump", true);
    let pages = crate::layout::dump::page_text(&crate::layout::tests::layout(e.document(), fonts()), e.document());
    format!("{}\n{pages}", serde_json::to_string_pretty(&v["dump"]).expect("a dump"))
}

#[test]
fn a_new_document_dumps_and_lays_out_as_the_blank_package_reads() {
    let (doc, session) = crate::docx::read_editable(&crate::docx::blank::blank_docx()).expect("reads");
    let mut read = Editor::with_session(doc, session, fonts());
    let mut new = Editor::with_document(crate::docx::Document::new(), fonts());
    let (a, b) = (dump(&mut read), dump(&mut new));
    if let Some(at) = a.lines().zip(b.lines()).position(|(x, y)| x != y) {
        let line = |s: &str| s.lines().nth(at).unwrap_or_default().to_string();
        panic!("differs at line {at}: {} -> {}", line(&a), line(&b));
    }
    assert_eq!(a.lines().count(), b.lines().count());
}

#[test]
fn a_new_document_resolves_as_the_blank_package_reads() {
    let (read, _) = crate::docx::read_editable(&crate::docx::blank::blank_docx()).expect("reads");
    let new = crate::docx::Document::new();
    let (r, n) = (read.definitions.as_deref().expect("styles").typed(), new.definitions.as_deref().expect("styles").typed());
    let sheet = |c: &crate::format::cascade::Cascade| {
        let rest = crate::format::StyleSheet { styles: Default::default(), ..(*c.styles).clone() };
        format!("{:?} {rest:?}", c.styles.in_order())
    };
    assert_eq!(sheet(&r.cascade), sheet(&n.cascade), "the styles");
    assert_eq!((r.cascade.rules, &r.cascade.theme, r.cascade.colours), (n.cascade.rules, &n.cascade.theme, n.cascade.colours));
    let ids = |s: &crate::docx::Section| {
        s.blocks
            .iter()
            .map(|b| match b {
                crate::docx::Block::Para(p) => (p.style.clone(), p.mark.clone(), p.inlines.len()),
                crate::docx::Block::Table(_) => panic!("a table"),
            })
            .collect::<Vec<_>>()
    };
    assert_eq!(ids(&read.sections[0]), ids(&new.sections[0]), "the body");
    assert_eq!(read.sections[0].page(), new.sections[0].page(), "the page");
    assert_eq!(format!("{:?}", read.settings), format!("{:?}", new.settings), "the settings");
    assert_eq!(format!("{:?}", read.theme), format!("{:?}", new.theme), "the theme");
    assert_eq!(read.line_number_run, new.line_number_run, "line numbers");
}
