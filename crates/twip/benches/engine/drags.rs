//! Table border drags through the API session, as a host drives them: a 1000 x 800 CSS px viewport at 1x, the
//! document fully laid out. A drag's cost is what the user waits for: each pointer move with the frame that shows
//! it, and the release with the frame that shows the committed layout.

use std::cell::RefCell;

use divan::Bencher;
use twip::api::command::{Command, MoveSelection, MoveUnit};
use twip::api::engine::{Engine, SessionId, SessionOptions};
use twip::api::input::{Modifiers, Point, PointerButton, PointerKind};
use twip::api::services::FindQuery;
use twip::api::value::{Direction, Order};

const W: u32 = 1000;
const H: u32 = 800;
const DOCS: [&str; 2] = ["editor/FX-TBL-LARGE.docx", "editor/FX-TBL-LARGE-NESTED.docx"];
const NONE: Modifiers = Modifiers { ctrl: false, shift: false, alt: false, meta: false };

/// Which border a drag moves.
#[derive(Clone, Copy)]
enum Border {
    /// The column border left of the third column, dragged sideways.
    Column,
    /// The first body row's bottom border, dragged down.
    Row,
}

/// The session on `name`, laid out with a frame drawn, and the place (client px) of a border: the column border left
/// of the cell `1.3 value` (its text's start less the 5.4 pt cell margin), or the bottom border of that cell's row.
fn session(name: &str, border: Border, pixels: &mut [u8]) -> (Engine, SessionId, Point) {
    let mut engine = Engine::new(crate::library());
    let id = engine.create_session(SessionOptions::default());
    let s = engine.session(id).expect("the session was just created");
    s.open(&super::fixture(name)).expect("the fixture opens");
    s.host().set_size(f64::from(W), f64::from(H), 1.0);
    s.host().set_focus(true);
    while s.host().idle() {}
    s.host().frame_rgba(pixels, W, H).expect("a frame");
    assert!(s.find(&FindQuery { text: "1.3 value".into(), ..FindQuery::default() }, Order::Next).expect("finds").found, "the cell text");
    let back = MoveSelection { by: MoveUnit::Character, direction: Direction::Backward, extend: None };
    s.run(Command::MoveSelection(back)).expect("the caret moves");
    let c = s.host().frame_info();
    let at = match border {
        Border::Column => Point { x: c.caret_x - 5.4 * 4.0 / 3.0, y: c.caret_y + c.caret_height / 2.0 },
        Border::Row => Point { x: c.caret_x + 10.0, y: c.caret_y + c.caret_height + 1.0 },
    };
    (engine, id, at)
}

/// `at` moved `d` px along the drag's direction.
fn along(at: Point, border: Border, d: f64) -> Point {
    match border {
        Border::Column => Point { x: at.x + d, ..at },
        Border::Row => Point { y: at.y + d, ..at },
    }
}

/// The furthest a `fresh` drag goes from its press, px, before it is released, undone and pressed again.
const FRESH_LIMIT: f64 = 40.0;

/// One pointer move of a pressed border with the frame that shows it, live layout on (the default): alternating
/// between 10 and 30 px from where it was pressed, or with `fresh`, a quarter px further each move, so each lays the
/// table out at widths it hasn't had.
fn moving(bencher: Bencher, name: &str, border: Border, fresh: bool) {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    let (mut engine, id, at) = session(name, border, &mut pixels);
    let s = engine.session(id).expect("the session");
    s.pointer(PointerKind::Down, at, PointerButton::Primary, 1, NONE);
    let (s, pixels, mut far, mut moved) = (RefCell::new(s), RefCell::new(pixels), false, 10.0);
    bencher
        .with_inputs(|| {
            far = !far;
            moved += 0.25;
            // Well before a column reaches its neighbour's minimum width or a row its maximum height, the drag is
            // released and undone, then pressed again, so every move still lays out at a width it hasn't had.
            if fresh && moved > FRESH_LIMIT {
                let mut s = s.borrow_mut();
                s.pointer(PointerKind::Up, along(at, border, moved), PointerButton::Primary, 1, NONE);
                s.run(Command::Undo(Default::default())).expect("the drag is undone");
                s.pointer(PointerKind::Down, at, PointerButton::Primary, 1, NONE);
                moved = 10.25;
            }
            along(
                at,
                border,
                if fresh {
                    moved
                } else if far {
                    30.0
                } else {
                    10.0
                },
            )
        })
        .bench_local_values(|to| {
            let mut s = s.borrow_mut();
            s.pointer(PointerKind::Move, to, PointerButton::Primary, 0, NONE);
            s.host().frame_rgba(&mut pixels.borrow_mut(), W, H).expect("a frame")
        });
}

/// Dragging a shape with live layout on a page of 100 shapes (`shapes_doc`): one pointer move of the pressed shape,
/// alternating 10 and 30 px from the press, with the frame that shows it; snapping is on (the default), so each move
/// also snaps against the 99 other shapes' edges and centres, the margins and the grid, and draws the guides and
/// readouts. Budget: 16 ms per frame.
#[divan::bench(ignore = cfg!(codspeed_build), sample_size = 1)]
fn shape_live(bencher: Bencher) {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    let mut engine = Engine::new(crate::library());
    let id = engine.create_session(SessionOptions::default());
    let s = engine.session(id).expect("the session was just created");
    s.open(&super::shapes_doc()).expect("the document opens");
    s.host().set_size(f64::from(W), f64::from(H), 1.0);
    s.host().set_focus(true);
    while s.host().idle() {}
    s.host().frame_rgba(&mut pixels, W, H).expect("a frame");
    // The first shape's middle: the first paragraph's start, plus half of its 90 x 60 pt (at 4/3 px a point).
    let c = s.host().frame_info();
    let at = Point { x: c.caret_x + 45.0 * 4.0 / 3.0, y: c.caret_y + 30.0 * 4.0 / 3.0 };
    s.pointer(PointerKind::Down, at, PointerButton::Primary, 1, NONE);
    let (s, pixels, mut far, prof) = (RefCell::new(s), RefCell::new(pixels), false, RefCell::new(super::Prof::default()));
    bencher
        .with_inputs(|| {
            far = !far;
            super::Prof::skip();
            Point { x: at.x + if far { 30.0 } else { 10.0 }, ..at }
        })
        .bench_local_values(|to| {
            let mut s = s.borrow_mut();
            s.pointer(PointerKind::Move, to, PointerButton::Primary, 0, NONE);
            let frame = s.host().frame_rgba(&mut pixels.borrow_mut(), W, H).expect("a frame");
            prof.borrow_mut().add();
            frame
        });
    prof.borrow_mut().print("shape_live");
}

/// A click in a cell's text: the press and the release, which hit-test the page. Budget: p95 at most 0.5 ms each.
#[divan::bench(ignore = cfg!(codspeed_build), args = DOCS, sample_size = 1)]
fn click(bencher: Bencher, name: &str) {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    let (mut engine, id, at) = session(name, Border::Column, &mut pixels);
    let at = along(at, Border::Column, 20.0);
    let s = RefCell::new(engine.session(id).expect("the session"));
    bencher.bench_local(|| {
        let mut s = s.borrow_mut();
        s.pointer(PointerKind::Down, at, PointerButton::Primary, 1, NONE);
        s.pointer(PointerKind::Up, at, PointerButton::Primary, 1, NONE);
    });
}

/// A column border's pointer move with its frame, between two places.
#[divan::bench(args = DOCS, sample_size = 1)]
fn column_border(bencher: Bencher, name: &str) {
    moving(bencher, name, Border::Column, false);
}

/// A column border's pointer move with its frame, each to a new place.
#[divan::bench(ignore = cfg!(codspeed_build), args = DOCS, sample_size = 1)]
fn column_border_fresh(bencher: Bencher, name: &str) {
    moving(bencher, name, Border::Column, true);
}

/// A row border's pointer move with its frame, between two places.
#[divan::bench(ignore = cfg!(codspeed_build), args = DOCS, sample_size = 1)]
fn row_border(bencher: Bencher, name: &str) {
    moving(bencher, name, Border::Row, false);
}

/// A row border's pointer move with its frame, each to a new place.
#[divan::bench(ignore = cfg!(codspeed_build), args = DOCS, sample_size = 1)]
fn row_border_fresh(bencher: Bencher, name: &str) {
    moving(bencher, name, Border::Row, true);
}

/// A column border dragged 20 px (untimed), then released: the resize committed and laid out through the visible
/// pages, with the frame that shows it. Undone between samples. Budget: p95 at most 8.3 ms, one frame.
#[divan::bench(ignore = cfg!(codspeed_build), args = DOCS, sample_size = 1)]
fn release(bencher: Bencher, name: &str) {
    let mut pixels = vec![0u8; (W * H * 4) as usize];
    let (mut engine, id, at) = session(name, Border::Column, &mut pixels);
    let s = engine.session(id).expect("the session");
    let to = along(at, Border::Column, 20.0);
    // The drag hits the border: one release commits the resize (the revision moves), undone.
    let revision = s.state().revision;
    s.pointer(PointerKind::Down, at, PointerButton::Primary, 1, NONE);
    s.pointer(PointerKind::Move, to, PointerButton::Primary, 0, NONE);
    s.pointer(PointerKind::Up, to, PointerButton::Primary, 1, NONE);
    assert!(s.state().revision > revision, "the release committed the resize");
    s.run(Command::Undo(Default::default())).expect("undoes");
    let (s, pixels, mut dragged, prof) = (RefCell::new(s), RefCell::new(pixels), false, RefCell::new(super::Prof::default()));
    bencher
        .with_inputs(|| {
            let mut s = s.borrow_mut();
            if std::mem::replace(&mut dragged, true) {
                s.run(Command::Undo(Default::default())).expect("undoes");
            }
            while s.host().idle() {}
            s.pointer(PointerKind::Down, at, PointerButton::Primary, 1, NONE);
            s.pointer(PointerKind::Move, to, PointerButton::Primary, 0, NONE);
            super::Prof::skip();
        })
        .bench_local_values(|()| {
            let mut s = s.borrow_mut();
            s.pointer(PointerKind::Up, to, PointerButton::Primary, 1, NONE);
            let frame = s.host().frame_rgba(&mut pixels.borrow_mut(), W, H).expect("a frame");
            prof.borrow_mut().add();
            frame
        });
    prof.borrow_mut().print(&format!("release {name}"));
}
