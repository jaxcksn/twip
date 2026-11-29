//! Work that once grew faster than its input: each at two sizes, the second four or eight times the first, so a step
//! past linear shows as the gap between them. The tests keep what each must do; these keep how fast it is.

use std::cell::RefCell;
use std::io::{Cursor, Read};

use divan::Bencher;
use twip::api::command::ReplaceInElements;
use twip::internal::docx::review::{AuthorId, Comment, CommentId, Comments};
use twip::internal::docx::{Block, Inline, NoteKind, read_editable};
use twip::internal::editing::Editor;
use twip::internal::editing::commands::Command;
use twip::internal::editing::index::{Container, DocIndex};
use twip::internal::editing::position::{Position, StoryId};
use twip::internal::editing::selection::{CellRef, CellShape, Granularity, Selection};
use twip::internal::editing::step::{Edges, Step};
use twip::internal::editing::text::UnitText;
use twip::internal::font::Fonts;
use twip::internal::layout::{ParaId, TableId, Unit};
use twip::internal::services::find::{FindSpec, Search, replace_with};
use twip::internal::services::spelling::{Speller, Spellers};

/// A part of a package: its name in `word/`, its relationship's and content type's last words, and its XML.
type Part<'a> = (&'a str, &'a str, &'a str, String);

/// The blank document with `body` for its paragraph and `parts` added, or put in place of the blank's.
fn blank(body: &str, parts: &[Part]) -> Vec<u8> {
    let src = twip::internal::docx::blank::blank_docx();
    let read = |name: &str| {
        let mut s = String::new();
        zip::ZipArchive::new(Cursor::new(&src)).expect("a package").by_name(name).expect("a part").read_to_string(&mut s).expect("text");
        s
    };
    let (mut rels, mut types) = (read("word/_rels/document.xml.rels"), read("[Content_Types].xml"));
    let mut out = vec![("word/document.xml".to_string(), read("word/document.xml").replacen("<w:p/>", body, 1).into_bytes())];
    for (k, (name, rel, kind, xml)) in parts.iter().enumerate() {
        if !rels.contains(&format!("Target=\"{name}\"")) {
            let r = format!(
                r#"<Relationship Id="rIdGrowth{k}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/{rel}" Target="{name}"/></Relationships>"#
            );
            let t = format!(
                r#"<Override PartName="/word/{name}" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.{kind}+xml"/></Types>"#
            );
            (rels, types) = (rels.replace("</Relationships>", &r), types.replace("</Types>", &t));
        }
        out.push((format!("word/{name}"), xml.clone().into_bytes()));
    }
    out.push(("word/_rels/document.xml.rels".into(), rels.into_bytes()));
    out.push(("[Content_Types].xml".into(), types.into_bytes()));
    twip::internal::docx::write::repackage(&src, &out, zip::CompressionMethod::Deflated).expect("repackages")
}

const W: &str = r#"xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main""#;

/// An editor on `bytes`, opened with its whole layout.
fn opened(bytes: &[u8], fonts: &Fonts) -> Editor {
    let mut e = Editor::open(bytes, fonts).expect("opens");
    e.complete(fonts);
    e
}

/// The `n`th body paragraph, tables' included, in document order.
fn para(e: &Editor, n: usize) -> ParaId {
    let mut paras = Vec::new();
    e.document().sections.iter().for_each(|s| super::paragraphs(&s.blocks, 0, &mut paras));
    paras[n].0
}

fn at(e: &Editor, para_n: usize, unit: u32) -> Position {
    Position::text(StoryId::Body, para(e, para_n), Unit(unit))
}

fn run(text: &str) -> String {
    format!(r#"<w:r><w:t xml:space="preserve">{text}</w:t></w:r>"#)
}

fn para_of(text: &str) -> String {
    format!("<w:p>{}</w:p>", run(text))
}

fn field(code: &str) -> String {
    format!(
        r#"<w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve"> {code} </w:instrText></w:r><w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r>"#
    )
}

/// `n` comments of `text`, each anchored on a paragraph of its own: the body and the comments part.
fn commented(n: usize, text: &str) -> (String, Part<'static>) {
    let body = (0..n)
        .map(|i| {
            format!(
                r#"<w:p><w:commentRangeStart w:id="{i}"/>{}<w:commentRangeEnd w:id="{i}"/><w:r><w:commentReference w:id="{i}"/></w:r></w:p>"#,
                run("word")
            )
        })
        .collect();
    let comments: String = (0..n).map(|i| format!(r#"<w:comment w:id="{i}" w:author="A" w:initials="A">{}</w:comment>"#, para_of(text))).collect();
    (body, ("comments.xml", "comments", "comments", format!("<w:comments {W}>{comments}</w:comments>")))
}

fn dictionary(name: &str) -> Vec<u8> {
    let path = format!("{}/tests/fixtures/dictionaries/{name}", env!("CARGO_MANIFEST_DIR"));
    std::fs::read(&path).unwrap_or_else(|e| panic!("{path}: {e}"))
}

/// Whether a run of rows cuts a row control's region, over a table of `n` rows, half of them in one control.
#[divan::bench(args = [4_000, 16_000])]
fn control_regions(bencher: Bencher, n: usize) {
    let tc = r#"<w:tc><w:tcPr><w:tcW w:w="1440" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc>"#;
    let rows = format!("<w:tr><w:trPr/>{tc}</w:tr>").repeat(n / 2);
    let tbl = format!(
        r#"<w:tbl><w:tblPr><w:tblW w:w="1440" w:type="dxa"/><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid><w:gridCol w:w="1440"/></w:tblGrid><w:sdt><w:sdtPr><w:id w:val="1"/></w:sdtPr><w:sdtContent>{rows}</w:sdtContent></w:sdt>{rows}</w:tbl><w:p/>"#
    );
    let (doc, _) = read_editable(&blank(&tbl, &[])).expect("reads");
    let Some(Block::Table(t)) = doc.sections[0].blocks.first() else { panic!("a table") };
    bencher.bench_local(|| {
        (twip::internal::editing::tables::cuts_region(t, 0, n / 2 - 1, true), twip::internal::editing::tables::cuts_region(t, 0, n - 1, true))
    });
}

/// A document read with `n` bookmarks in one paragraph and a reference to the last.
#[divan::bench(args = [1_000, 8_000], sample_count = 10)]
fn bookmarks_in_a_paragraph(bencher: Bencher, n: usize) {
    let starts: String = (0..n).map(|i| format!(r#"<w:bookmarkStart w:id="{i}" w:name="b{i}"/>"#)).collect();
    let ends: String = (0..n).map(|i| format!(r#"<w:bookmarkEnd w:id="{i}"/>"#)).collect();
    let bytes = blank(&format!("<w:p>{starts}{}{ends}</w:p><w:p>{}</w:p>", run("x"), field(&format!("REF b{}", n - 1))), &[]);
    bencher.bench_local(|| read_editable(&bytes).expect("reads"));
}

/// A document read with `n` bookmarks, bookmark `i` from run `i` to the end of the paragraph, each referenced from a
/// paragraph of its own.
#[divan::bench(args = [500, 4_000], sample_count = 10)]
fn long_bookmarks(bencher: Bencher, n: usize) {
    let marked: String = (0..n).map(|i| format!(r#"<w:bookmarkStart w:id="{i}" w:name="b{i}"/>{}"#, run(&(i % 10).to_string()))).collect();
    let ends: String = (0..n).map(|i| format!(r#"<w:bookmarkEnd w:id="{i}"/>"#)).collect();
    let refs: String = (0..n).map(|i| format!("<w:p>{}</w:p>", field(&format!("REF b{i}")))).collect();
    let bytes = blank(&format!("<w:p>{marked}{ends}</w:p>{refs}"), &[]);
    bencher.bench_local(|| read_editable(&bytes).expect("reads"));
}

/// The element list of a document of `n` inline text controls in one paragraph.
#[divan::bench(args = [1_000, 4_000])]
fn inline_controls(bencher: Bencher, n: usize) {
    let control = format!("<w:sdt><w:sdtPr><w:text/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>", run("x"));
    let e = Editor::open(&blank(&format!("<w:p>{}</w:p>", control.repeat(n)), &[]), &crate::fonts()).expect("opens");
    let filter = twip::internal::editing::elements::Filter::default();
    bencher.bench_local(|| twip::internal::editing::elements::enumerate(e.document(), e.index(), &filter));
}

/// The element list of a document of one block control around `n` empty paragraphs.
#[divan::bench(args = [10_000, 40_000])]
fn block_control(bencher: Bencher, n: usize) {
    let body = format!("<w:sdt><w:sdtPr><w:richText/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>", "<w:p/>".repeat(n));
    let e = Editor::open(&blank(&body, &[]), &crate::fonts()).expect("opens");
    let filter = twip::internal::editing::elements::Filter::default();
    bencher.bench_local(|| twip::internal::editing::elements::enumerate(e.document(), e.index(), &filter));
}

/// The elements of one paragraph of `n` fields and `n` text controls.
#[divan::bench(args = [500, 2_000])]
fn paragraph_elements(bencher: Bencher, n: usize) {
    let field = format!(r#"<w:fldSimple w:instr=" PAGEREF x ">{}</w:fldSimple>"#, run("5 "));
    let control = format!("<w:sdt><w:sdtPr><w:text/></w:sdtPr><w:sdtContent>{}</w:sdtContent></w:sdt>", run("x "));
    let e = Editor::open(&blank(&format!("<w:p>{}{}</w:p>", field.repeat(n), control.repeat(n)), &[]), &crate::fonts()).expect("opens");
    let para = para(&e, 0);
    bencher.bench_local(|| twip::internal::editing::elements::in_para(e.document(), e.index(), para));
}

/// A thousand tables taken out of the index, beside a paragraph of `fields` fields whose places it keeps.
#[divan::bench(args = [0, 5_000], sample_count = 20)]
fn removing_tables(bencher: Bencher, fields: usize) {
    let tbl = r#"<w:tbl><w:tblPr/><w:tblGrid><w:gridCol w:w="2000"/></w:tblGrid><w:tr><w:tc><w:p/></w:tc></w:tr></w:tbl><w:p/>"#;
    let link = format!(r#"<w:fldSimple w:instr=" PAGEREF x ">{}</w:fldSimple>"#, run("5"));
    let (doc, _) = read_editable(&blank(&format!("{}<w:p>{}</w:p>", tbl.repeat(1000), link.repeat(fields)), &[])).expect("reads");
    let removed: Vec<Block> = doc.sections[0].blocks.iter().filter(|b| matches!(b, Block::Table(_))).cloned().collect();
    bencher.with_inputs(|| DocIndex::build(&doc)).bench_local_values(|mut idx| {
        idx.replaced_blocks(&doc, Container::Section(0), &removed);
        idx
    });
}

/// A keystroke's step in a paragraph of 1500 tabs, or of 1500 text boxes: their stories aren't copied or indexed
/// again.
#[divan::bench(args = ["tabs", "boxes"])]
fn typing_beside_text_boxes(bencher: Bencher, beside: &str) {
    const PT: i64 = 12_700;
    let ns = r#"xmlns:wp="http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:wps="http://schemas.microsoft.com/office/word/2010/wordprocessingShape""#;
    let boxed = |k: usize| {
        format!(
            concat!(
                r#"<w:r><w:drawing {ns}><wp:anchor distT="0" distB="0" distL="0" distR="0" simplePos="0" relativeHeight="{k}" behindDoc="0" locked="0" layoutInCell="1" allowOverlap="1"><wp:simplePos x="0" y="0"/>"#,
                r#"<wp:positionH relativeFrom="page"><wp:posOffset>{x}</wp:posOffset></wp:positionH><wp:positionV relativeFrom="page"><wp:posOffset>{x}</wp:posOffset></wp:positionV><wp:extent cx="{w}" cy="{h}"/><wp:effectExtent l="0" t="0" r="0" b="0"/><wp:wrapNone/><wp:docPr id="{k}" name="S{k}"/>"#,
                r#"<a:graphic><a:graphicData uri="http://schemas.microsoft.com/office/word/2010/wordprocessingShape"><wps:wsp><wps:cNvSpPr/><wps:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="{w}" cy="{h}"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom></wps:spPr>"#,
                r#"<wps:txbx><w:txbxContent><w:p><w:r><w:t>Inside</w:t></w:r></w:p></w:txbxContent></wps:txbx><wps:bodyPr/></wps:wsp></a:graphicData></a:graphic></wp:anchor></w:drawing></w:r>"#
            ),
            ns = ns,
            k = k,
            x = 72 * PT,
            w = 40 * PT,
            h = 20 * PT
        )
    };
    let inlines: String = match beside {
        "tabs" => "<w:r><w:tab/></w:r>".repeat(1500),
        _ => (1..=1500).map(boxed).collect(),
    };
    let (doc, docx) = read_editable(&blank(&format!("<w:p>{}{inlines}</w:p>", run("words")), &[])).expect("reads");
    let Some(Block::Para(p)) = doc.sections[0].blocks.first() else { panic!("a paragraph") };
    assert_eq!(p.inlines.iter().filter(|i| i.story().is_some()).count(), if beside == "tabs" { 0 } else { 1500 }, "the text boxes are read");
    let (para, run) = (ParaId(p.id), p.inlines.iter().find_map(|i| i.run().cloned()).expect("a run"));
    let idx = DocIndex::build(&doc);
    let state = RefCell::new((doc, docx, idx));
    bencher.bench_local(|| {
        let (doc, docx, idx) = &mut *state.borrow_mut();
        let s = Step::Text { para, range: Unit(0)..Unit(0), with: vec![Inline::Text("a".into(), run.clone())], edges: Edges::default() };
        s.apply(doc, docx, idx).expect("applies")
    });
}

/// A keystroke through `api::Session` in three paragraphs beside `n` comments, none anchored, of 520 characters
/// each: the review state doesn't compare every comment.
#[divan::bench(args = [0, 5_000], sample_size = 1)]
fn typing_beside_comments(bencher: Bencher, n: usize) {
    use twip::api::engine::{Engine, SessionOptions};
    let (_, part) = commented(n, &"comment body ".repeat(40));
    let bytes = blank(&para_of("first").repeat(3), &[part]);
    assert_eq!(Editor::open(&bytes, &crate::fonts()).expect("opens").document().comments.by_id.len(), n, "the comments are read");
    let mut engine = Engine::new(crate::library());
    let id = engine.create_session(SessionOptions::default());
    let s = engine.session(id).expect("the session was just created");
    s.open(&bytes).expect("opens");
    s.run(Command::InsertText("a".into())).expect("types");
    let s = RefCell::new(s);
    bencher.bench_local(|| s.borrow_mut().run(Command::InsertText("a".into())).expect("types"));
}

/// The first find of the editable ranges in a document of `n` ranges, each over two paragraphs.
#[divan::bench(args = [1_000, 4_000], sample_count = 10, sample_size = 1)]
fn editable_ranges(bencher: Bencher, n: usize) {
    let fonts = crate::fonts();
    let starts: String = (0..n).map(|i| format!(r#"<w:p><w:permStart w:id="{i}" w:edGrp="everyone"/>{}</w:p>"#, run("x"))).collect();
    let ends: String = (0..n).map(|i| format!(r#"<w:p><w:permEnd w:id="{i}"/>{}</w:p>"#, run("y"))).collect();
    let bytes = blank(&format!("{starts}{ends}"), &[]);
    bencher.with_inputs(|| Editor::open(&bytes, &fonts).expect("opens")).bench_local_values(|e| {
        e.in_editable_range("someone");
        e
    });
}

/// Typing over the first half of `n` commented paragraphs: one scan of the document, not one a comment.
#[divan::bench(args = [300, 1_500], sample_count = 10, sample_size = 1)]
fn typing_over_comments(bencher: Bencher, n: usize) {
    let fonts = crate::fonts();
    let (body, part) = commented(n, "c");
    let bytes = blank(&body, &[part]);
    bencher
        .with_inputs(|| {
            let mut e = Editor::open(&bytes, &fonts).expect("opens");
            let s = Selection::range(at(&e, 0, 0), at(&e, n / 2 - 1, 4), Granularity::Char);
            e.set_caret_for_benchmark(s);
            e
        })
        .bench_local_values(|mut e| {
            e.execute(Command::InsertText("x".into()), &fonts);
            e
        });
}

/// The threads of a chain of `n` replies, each to the one before.
#[divan::bench(args = [5_000, 20_000], sample_count = 20)]
fn reply_chain(bencher: Bencher, n: i64) {
    let mut c = Comments::default();
    for i in 1..=n {
        let reply = Comment {
            id: CommentId(i),
            author: AuthorId(0),
            initials: None,
            date: None,
            date_utc: None,
            body: Vec::new(),
            para_id: 0,
            durable_id: None,
            parent: (i > 1).then(|| CommentId(i - 1)),
            done: false,
            extensible: Default::default(),
        };
        c.by_id.insert(reply.id, reply);
    }
    bencher.bench_local(|| c.threads());
}

/// A `side` x `side` block of cells, each with a footnote, pasted from another document over a table its size.
#[divan::bench(args = [16, 32], sample_count = 10, sample_size = 1)]
fn cell_paste(bencher: Bencher, side: usize) {
    let fonts = crate::fonts();
    let table = |first: &str| {
        let grid: String = (0..side).map(|_| r#"<w:gridCol w:w="144"/>"#).collect();
        let cell = |inner: &str| format!(r#"<w:tc><w:tcPr><w:tcW w:w="144" w:type="dxa"/></w:tcPr><w:p>{inner}</w:p></w:tc>"#);
        let rows: String = (0..side)
            .map(|r| {
                format!("<w:tr>{}</w:tr>", (0..side).map(|c| cell(if r + c == 0 { first } else { "<w:r><w:t>x</w:t></w:r>" })).collect::<String>())
            })
            .collect();
        blank(&format!(r#"<w:tbl><w:tblPr><w:tblW w:w="0" w:type="auto"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid>{rows}</w:tbl><w:p/>"#), &[])
    };
    let whole = |e: &mut Editor| {
        let Some(Block::Table(t)) = e.document().sections[0].blocks.first() else { panic!("a table") };
        let table = TableId(t.id);
        let focus = CellRef { row: side - 1, col: side - 1 };
        e.set_caret_for_benchmark(Selection::Cells { table, anchor: CellRef { row: 0, col: 0 }, focus, shape: CellShape::Rect });
    };
    let mut a = Editor::open(&table(&run("x")), &fonts).expect("opens");
    whole(&mut a);
    let mut f = a.copy().expect("copies");
    let Some(Block::Table(src)) = f.blocks.first_mut() else { panic!("a table") };
    let mut id = 0;
    for cell in src.rows.iter_mut().flat_map(|r| r.cells.iter_mut()) {
        let Some(Block::Para(p)) = cell.blocks.first_mut() else { panic!("a paragraph") };
        id += 1;
        let run = p.mark.clone();
        p.inlines.push(Inline::NoteRef { kind: NoteKind::Foot, id, custom: false, run });
        let body = vec![Block::Para(p.clone())];
        f.refs.notes.push((NoteKind::Foot, id, body));
    }
    let bytes = table(&run("y"));
    bencher
        .with_inputs(|| {
            let mut b = Editor::open(&bytes, &fonts).expect("opens");
            whole(&mut b);
            b
        })
        .bench_local_values(|mut b| {
            b.paste_fragment(&f, &fonts);
            b
        });
}

/// The caret window near the start of one paragraph of `chars` characters.
#[divan::bench(args = [10_000, 80_000], sample_size = 1)]
fn caret_window(bencher: Bencher, chars: usize) {
    let fonts = crate::fonts();
    let word = "lorem ipsum dolor sit amet ";
    let mut e = opened(&blank(&para_of(&word.repeat(chars / word.len() + 1)), &[]), &fonts);
    let para = para(&e, 0);
    e.select_range(para, Unit(5), Unit(5), &fonts);
    let (e, spellers) = (RefCell::new(e), Spellers::default());
    bencher.bench_local(|| twip::internal::services::a11y::window(&mut e.borrow_mut(), &spellers, "en-US", false));
}

/// Spelling one token of `words` words joined by full stops.
#[divan::bench(args = [5_000, 20_000], sample_count = 10)]
fn long_token(bencher: Bencher, words: usize) {
    let sp = Speller::new("en-US", &dictionary("en_US.aff"), &dictionary("en_US.dic")).expect("loads");
    let text: Vec<char> = "a.".repeat(words).chars().collect();
    bencher.bench_local(|| sp.errors(&text));
}

/// A word step from the start of a paragraph of `fields` fields among three times as many words.
#[divan::bench(args = [2_000, 8_000])]
fn word_step_past_fields(bencher: Bencher, fields: usize) {
    let field = format!(r#"<w:fldSimple w:instr=" PAGEREF x ">{}</w:fldSimple>{}"#, run("5"), run(" a b "));
    let (doc, _) = read_editable(&blank(&format!("<w:p>{}</w:p>", field.repeat(fields)), &[])).expect("reads");
    let Some(Block::Para(p)) = doc.sections[0].blocks.first() else { panic!("a paragraph") };
    let t = UnitText::of(p);
    bencher.bench_local(|| t.next_word(Unit(0)));
}

/// The last two cells of a row of `n` merged.
#[divan::bench(args = [1_500, 6_000], sample_count = 10, sample_size = 1)]
fn merge_on_a_long_row(bencher: Bencher, n: usize) {
    let fonts = crate::fonts();
    let cell = r#"<w:tc><w:tcPr><w:tcW w:w="1440" w:type="dxa"/></w:tcPr><w:p><w:r><w:t>x</w:t></w:r></w:p></w:tc>"#;
    let grid = r#"<w:gridCol w:w="1440"/>"#.repeat(n);
    let bytes = blank(
        &format!(
            r#"<w:tbl><w:tblPr><w:tblW w:w="{}" w:type="dxa"/><w:tblLayout w:type="fixed"/></w:tblPr><w:tblGrid>{grid}</w:tblGrid><w:tr>{}</w:tr></w:tbl>{}"#,
            1440 * n,
            cell.repeat(n),
            para_of("end")
        ),
        &[],
    );
    bencher
        .with_inputs(|| {
            let mut e = Editor::open(&bytes, &fonts).expect("opens");
            let Some(Block::Table(t)) = e.document().sections[0].blocks.first() else { panic!("a table") };
            let table = TableId(t.id);
            let (anchor, focus) = (CellRef { row: 0, col: n - 2 }, CellRef { row: 0, col: n - 1 });
            e.set_caret_for_benchmark(Selection::Cells { table, anchor, focus, shape: CellShape::Rect });
            e
        })
        .bench_local_values(|mut e| {
            e.execute(Command::MergeCells, &fonts);
            e
        });
}

/// Extend mode (F8) and a character typed at the start of a paragraph of `chars` characters: the selection extends
/// to the character's next place.
#[divan::bench(args = [5_000, 20_000], sample_count = 10, sample_size = 1)]
fn extend_to_a_character(bencher: Bencher, chars: usize) {
    let fonts = crate::fonts();
    let bytes = blank(&para_of(&"a".repeat(chars)), &[]);
    bencher
        .with_inputs(|| {
            let mut e = Editor::open(&bytes, &fonts).expect("opens");
            e.set_caret_for_benchmark(Selection::Caret(at(&e, 0, 0)));
            e.execute(Command::SetSelectionMode(twip::api::command::SelectionMode::Extend), &fonts);
            e
        })
        .bench_local_values(|mut e| {
            e.execute(Command::InsertText("#".into()), &fonts);
            e
        });
}

/// A replace in a field code of `runs` runs, each matching once, alternately bold.
#[divan::bench(args = [5_000, 20_000], sample_count = 10, sample_size = 1)]
fn replace_in_a_code(bencher: Bencher, runs: usize) {
    let fonts = crate::fonts();
    let code: String =
        (0..runs).map(|k| format!("<w:r>{}<w:instrText>x</w:instrText></w:r>", if k % 2 == 0 { "<w:rPr><w:b/></w:rPr>" } else { "" })).collect();
    let bytes = blank(
        &format!(
            r#"<w:p><w:r><w:fldChar w:fldCharType="begin"/></w:r><w:r><w:instrText xml:space="preserve">SET </w:instrText></w:r>{code}<w:r><w:fldChar w:fldCharType="separate"/></w:r><w:r><w:t>v</w:t></w:r><w:r><w:fldChar w:fldCharType="end"/></w:r></w:p>"#
        ),
        &[],
    );
    let replace: ReplaceInElements = serde_json::from_value(serde_json::json!({"find": "x", "replace": "y", "in": "code"})).expect("a replace");
    bencher.with_inputs(|| Editor::open(&bytes, &fonts).expect("opens")).bench_local_values(|mut e| {
        e.execute(Command::ReplaceInElements(replace.clone()), &fonts);
        e
    });
}

/// Every match of a character in a selection of `paras` paragraphs of 25: each match is checked against its own
/// paragraph's ranges.
#[divan::bench(args = [2_500, 10_000], sample_count = 10)]
fn search_in_a_selection(bencher: Bencher, paras: usize) {
    let fonts = crate::fonts();
    let e = Editor::open(&blank(&para_of(&"a".repeat(25)).repeat(paras), &[]), &fonts).expect("opens");
    let mut within = Vec::new();
    e.document().sections.iter().for_each(|s| super::paragraphs(&s.blocks, 0, &mut within));
    let within: Vec<(ParaId, Unit, Unit)> = within.into_iter().map(|(p, len, _)| (p, Unit(0), Unit(len))).collect();
    assert_eq!(within.len(), paras, "a range a paragraph");
    bencher
        .bench_local(|| Search::new(FindSpec { text: "a".into(), within: Some(within.clone()), ..FindSpec::default() }).expect("a search").all(&e));
}

/// Every comment mark of `n` commented paragraphs replaced, in one pass and one transaction.
#[divan::bench(args = [5_000, 20_000], sample_count = 10, sample_size = 1)]
fn replace_comment_marks(bencher: Bencher, n: usize) {
    let fonts = crate::fonts();
    let (body, part) = commented(n, "c");
    let bytes = blank(&body, &[part]);
    let search = Search::new(FindSpec { text: "^a".into(), ..FindSpec::default() }).expect("a search");
    bencher
        .with_inputs(|| {
            let e = Editor::open(&bytes, &fonts).expect("opens");
            let hits = search.all(&e);
            (e, hits)
        })
        .bench_local_values(|(mut e, hits)| {
            replace_with(&mut e, &search, &hits, "!", None, true, &fonts).expect("replaces");
            e
        });
}
