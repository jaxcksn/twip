//! DrawingML and VML reading: shapes, their paint and text bodies, themes, and where each shape's parts are in its
//! source

pub mod colour;
pub mod geom;
pub mod paint;
pub mod read;
pub mod text;
pub mod theme;
pub mod vml;

use std::ops::Range;

use crate::document::graphic;
use crate::document::origin::Origin;

/// Where a shape's parts are in its source part, as byte ranges: what saving an edited shape replaces. A shape read
/// holds them in its origin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Spans {
    pub shape: Option<Range<usize>>,
    pub sp_pr: Option<Range<usize>>,
    pub xfrm: Option<Range<usize>>,
    pub geom: Option<Range<usize>>,
    pub fill: Option<Range<usize>>,
    /// A picture's `pic:blipFill`, beside its properties.
    pub blip: Option<Range<usize>>,
    pub line: Option<Range<usize>>,
    pub effects: Option<Range<usize>>,
    pub body: Option<Range<usize>>,
    pub style: Option<Range<usize>>,
}

/// No spans: a shape made rather than read.
static NONE: Spans =
    Spans { shape: None, sp_pr: None, xfrm: None, geom: None, fill: None, blip: None, line: None, effects: None, body: None, style: None };

impl Spans {
    /// The spans shape `s` was read with; none for a shape made rather than read.
    pub fn of(s: &Shape) -> &Spans {
        s.spans.get().unwrap_or(&NONE)
    }
}

/// A shape, its parts' [`Spans`] in its origin when read. The spans are no part of its `==`, as a float's own origin
/// isn't: [`same_shape`] and [`same_kind`] compare them where saving and layout reuse decide.
pub type Shape = graphic::Shape<Origin>;
/// What a shape is.
pub type ShapeKind = graphic::ShapeKind<Origin>;
/// A group, its children with their parts' [`Spans`] in their origins.
pub type GroupShape = graphic::GroupShape<Origin>;

/// Whether shapes `a` and `b` are equal, their parts and a group's children's read from the same places.
pub fn same_shape(a: Option<&Shape>, b: Option<&Shape>) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => a == b && same_spans(a, b),
        (a, b) => a.is_none() && b.is_none(),
    }
}

/// Whether what shapes are, `a` and `b`, is equal, a group's children's parts read from the same places.
pub fn same_kind(a: &ShapeKind, b: &ShapeKind) -> bool {
    a == b && same_child_spans(a, b)
}

fn same_spans(a: &Shape, b: &Shape) -> bool {
    Spans::of(a) == Spans::of(b) && same_child_spans(&a.kind, &b.kind)
}

fn same_child_spans(a: &ShapeKind, b: &ShapeKind) -> bool {
    match (a, b) {
        (ShapeKind::Group(x), ShapeKind::Group(y)) => x.children.iter().zip(&y.children).all(|(c, d)| same_spans(c, d)),
        _ => true,
    }
}

/// What `s`'s tree keeps as read (its shapes' and pictures' properties, text bodies and effects not drawn, a graphic's
/// data) that names something in its package (a relationship, a package-scoped id) taken out, as it means nothing in
/// another: each element's name.
pub(crate) fn unbound(s: &mut Shape) -> Vec<String> {
    use std::rc::Rc;
    fn take(kept: &mut Rc<[crate::document::foreign::Foreign]>, out: &mut Vec<String>) {
        if kept.iter().any(|k| k.package_bound) {
            out.extend(kept.iter().filter(|k| k.package_bound).map(|k| element_name(&k.payload).to_string()));
            *kept = kept.iter().filter(|k| !k.package_bound).cloned().collect();
        }
    }
    let mut out = Vec::new();
    // A group's children in turn: no recursion over a tree an edit may have nested deep
    let mut stack = vec![s];
    while let Some(s) = stack.pop() {
        match &mut s.kind {
            ShapeKind::Sp(sp) => {
                take(&mut sp.kept, &mut out);
                take(&mut sp.body.kept, &mut out);
                if let Some(e) = &mut sp.effects {
                    take(&mut e.kept, &mut out);
                }
            }
            ShapeKind::Pic(p) => {
                take(&mut p.kept, &mut out);
                if let Some(e) = &mut p.effects {
                    take(&mut e.kept, &mut out);
                }
            }
            ShapeKind::Group(g) => stack.extend(g.children.iter_mut().rev()),
            ShapeKind::Raw(r) => {
                if let Some(d) = &mut r.data {
                    take(&mut d.content, &mut out);
                }
            }
        }
    }
    out
}

/// The qualified name of the element `xml` starts with.
pub(crate) fn element_name(xml: &str) -> &str {
    xml.get(1..).unwrap_or("").split(|c: char| c.is_whitespace() || c == '/' || c == '>').next().unwrap_or("")
}
