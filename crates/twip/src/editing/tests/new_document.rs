//! A new document: built from built-in defaults, as the blank package reads

use super::super::Editor;
use super::super::commands::{Command, Outcome};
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
    let (a, b) = (&read.sections[0].blocks, &new.sections[0].blocks);
    assert!(same_paragraphs(a, b, true, |x, y| x.inlines.len() == y.inlines.len()), "the body");
    assert_eq!(read.sections[0].page(), new.sections[0].page(), "the page");
    assert_eq!(format!("{:?}", read.settings), format!("{:?}", new.settings), "the settings");
    assert_eq!(format!("{:?}", read.theme), format!("{:?}", new.theme), "the theme");
    let lines = match (&read.line_number_run, &new.line_number_run) {
        (Some(a), Some(b)) => a.same_run(b),
        (a, b) => a.is_none() && b.is_none(),
    };
    assert!(lines, "line numbers");
}

#[test]
fn a_new_document_edited_saves_and_reads_back_as_it_was() {
    let mut e = Editor::with_document(crate::docx::Document::new(), fonts());
    e.complete(fonts());
    assert!(matches!(e.execute(Command::InsertText("Typed.".into()), fonts()), Outcome::Changed(_)));
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    let mut back = Editor::open(&saved, fonts()).expect("reads back");
    assert_eq!(dump(&mut back), dump(&mut e));
}

/// A package's parts, by name.
fn parts(pkg: &[u8]) -> std::collections::BTreeMap<String, Vec<u8>> {
    let mut z = zip::ZipArchive::new(std::io::Cursor::new(pkg)).expect("a package");
    (0..z.len())
        .map(|i| {
            let mut f = z.by_index(i).expect("a part");
            let mut bytes = Vec::new();
            std::io::Read::read_to_end(&mut f, &mut bytes).expect("reads");
            (f.name().expect("a name").to_string(), bytes)
        })
        .collect()
}

#[test]
fn a_new_document_saves_as_the_blank_package() {
    let e = Editor::with_document(crate::docx::Document::new(), fonts());
    let saved = crate::docx::write::save(e.document(), e.docx()).expect("saves");
    assert_eq!(parts(&saved), parts(&crate::docx::blank::blank_docx()));
}

#[test]
fn a_document_with_no_source_writes_its_parts_as_generating_does() {
    let mut e = Editor::with_document(crate::docx::Document::new(), fonts());
    e.complete(fonts());
    assert!(matches!(e.execute(Command::InsertText("Typed.".into()), fonts()), Outcome::Changed(_)));
    let generated = parts(&crate::docx::write::generate(e.document()).expect("generates"));
    let edited = crate::docx::write::edited_parts(e.document(), e.docx()).expect("writes");
    assert_eq!(edited.into_iter().collect::<std::collections::BTreeMap<_, _>>(), generated);
    let main = crate::docx::write::main_xml(e.document(), e.docx()).expect("writes").expect("a main part");
    assert_eq!(main.as_bytes(), &generated[crate::docx::write::GENERATED_MAIN][..]);
    let (_, blank) = crate::docx::read_editable(&crate::docx::blank::blank_docx()).expect("reads");
    assert_eq!(blank.source.expect("a source").main, crate::docx::write::GENERATED_MAIN, "the blank package's main part");
}

#[test]
fn built_in_note_separators_are_those_the_reader_makes() {
    use crate::docx::{NoteKind, NoteSeparator};
    let mut paths = Vec::new();
    crate::layout::tests::output::fixtures(&crate::layout::tests::output::root().join("fixtures"), &mut paths);
    for path in paths {
        let Ok((doc, session)) = crate::docx::read_editable(&std::fs::read(&path).expect("reads")) else { continue };
        let source = session.source.expect("a source");
        for kind in [NoteKind::Foot, NoteKind::End] {
            for part in [NoteSeparator::Separator, NoteSeparator::Continuation] {
                let read = source.separator_defaults.get(&part.key(kind)).expect("read");
                let made = doc.built_in_separator(kind, part).expect("made");
                let inlines = |x: &crate::docx::Paragraph, y: &crate::docx::Paragraph| {
                    x.inlines.len() == y.inlines.len() && x.inlines.iter().zip(&y.inlines).all(|(i, j)| same_inline(i, j))
                };
                assert!(same_paragraphs(read, &made, false, inlines), "{}: {}", path.display(), part.key(kind));
            }
        }
    }
}

#[test]
fn saving_a_document_with_no_source_reports_what_it_leaves_out() {
    let mut doc = crate::docx::Document::new();
    let printer = crate::docx::Foreign {
        format: crate::docx::foreign::DOCX,
        payload: "<w:printerSettings r:id=\"rId9\"/>".into(),
        bindings: std::rc::Rc::from(vec![("r".into(), crate::docx::xml::R.into())]),
        package_bound: true,
        equation: false,
    };
    doc.sections[0].kept = std::rc::Rc::from(vec![printer]);
    let (bytes, left_out) = crate::docx::write::save_reporting(&doc, &crate::docx::Session::default()).expect("saves");
    assert!(
        matches!(&left_out[..], [(crate::docx::diagnostics::WarningCode::UnsupportedElement, m)] if m.contains("printerSettings")),
        "{left_out:?}"
    );
    let back = Editor::open(&bytes, fonts()).expect("reads back");
    assert!(back.document().sections[0].kept.is_empty(), "left out");
}

/// Whether `a` and `b` are the same paragraphs, their styles and marks alike for layout (and as authored when
/// `authored`) and their content alike as `content` says; no tables.
fn same_paragraphs(
    a: &[crate::docx::Block],
    b: &[crate::docx::Block],
    authored: bool,
    content: impl Fn(&crate::docx::Paragraph, &crate::docx::Paragraph) -> bool,
) -> bool {
    use crate::docx::Block;
    a.len() == b.len()
        && a.iter().zip(b).all(|pair| match pair {
            (Block::Para(x), Block::Para(y)) => {
                let marks = if authored { x.mark.same_run(&y.mark) } else { x.mark.layout_eq(&y.mark) };
                x.style.layout_eq(&y.style) && (!authored || x.style.authored_eq(&y.style)) && marks && content(x, y)
            }
            _ => panic!("a table"),
        })
}

/// Whether two inlines are drawn the same: their kind, length and run alike for layout, a separator's kind too.
fn same_inline(a: &crate::docx::Inline, b: &crate::docx::Inline) -> bool {
    use crate::docx::Inline;
    let kind = match (a, b) {
        (Inline::Separator { continuation: c, full: f, .. }, Inline::Separator { continuation: d, full: g, .. }) => c == d && f == g,
        _ => std::mem::discriminant(a) == std::mem::discriminant(b),
    };
    let run = match (a.run(), b.run()) {
        (Some(x), Some(y)) => x.layout_eq(y),
        (x, y) => x.is_none() && y.is_none(),
    };
    kind && run && a.units() == b.units()
}

/// Headers made in a package holding a part whose name differs from one of theirs in case alone are named apart from
/// it: part names match whatever their case.
#[test]
fn headers_made_are_named_apart_from_parts_differing_in_case_alone() {
    let src = crate::docx::write::repackage(
        &super::blank_body("<w:p/>"),
        &[("word/HEADER01.xml".to_string(), b"<x/>".to_vec())],
        zip::CompressionMethod::Deflated,
    )
    .expect("repackages");
    let (mut doc, session) = crate::docx::read_editable(&src).expect("reads");
    let ids: Vec<crate::docx::HeaderFooterId> = (0..10).map(|_| crate::docx::HeaderFooterId::next()).collect();
    let mut sections = Vec::new();
    for three in ids.chunks(3) {
        let mut s = doc.sections[0].clone();
        s.headers = [three.first().copied(), three.get(1).copied(), three.get(2).copied()];
        sections.push(s);
    }
    doc.sections = sections;
    for id in &ids {
        doc.stories.insert(*id, Vec::new());
    }
    let names = crate::docx::write::story_parts(&doc, &session);
    let made: Vec<String> = ids.iter().map(|id| names[id].to_ascii_lowercase()).collect();
    assert!(made.iter().all(|n| n != "word/header01.xml"), "{made:?}");
    assert_eq!(made.iter().collect::<std::collections::HashSet<_>>().len(), made.len(), "each its own: {made:?}");
}

#[test]
fn headers_and_footers_made_together_are_named_in_id_order() {
    let mut doc = crate::docx::Document::new();
    let ids: Vec<crate::docx::HeaderFooterId> = (0..24).map(|_| crate::docx::HeaderFooterId::next()).collect();
    let mut sections = Vec::new();
    for six in ids.chunks(6) {
        let mut s = doc.sections[0].clone();
        s.headers = [Some(six[0]), Some(six[1]), Some(six[2])];
        s.footers = [Some(six[3]), Some(six[4]), Some(six[5])];
        sections.push(s);
    }
    doc.sections = sections;
    for id in &ids {
        doc.stories.insert(*id, Vec::new());
    }
    let names = crate::docx::write::story_parts(&doc, &crate::docx::Session::default());
    for footer in [false, true] {
        let mut kind: Vec<(&String, crate::docx::HeaderFooterId)> =
            names.iter().filter(|(id, _)| doc.sections.iter().any(|s| s.footers.contains(&Some(**id))) == footer).map(|(id, n)| (n, *id)).collect();
        assert_eq!(kind.len(), 12);
        kind.sort();
        assert!(kind.windows(2).all(|w| w[0].1 < w[1].1), "by name in id order: {kind:?}");
    }
}
