//! Paragraph shaping

use crate::docx::origin::FloatOrigin;
use crate::docx::origin::ParagraphOrigin;
use crate::docx::origin::PictureOrigin;
use std::collections::HashMap;
use std::rc::Rc;

use crate::docx::fields::{Shown, format_field};
use crate::docx::model::*;
use crate::docx::props::VertAlign;
use crate::docx::review::{MarkupView, run_in};
use crate::font::{Face, Fonts, Glyph};

use super::cache::{CacheKey, cached_refreshed};
use super::env::TextEnv;
use super::ids::{ParaId, Unit};
use super::job::{Memos, Yield};
use super::space::{MetricRules, ShapeSpace};
use super::units::Lu;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Space,
    Tab,
    LineBreak,
    PageBreak,
    ColumnBreak,
    Object,
    Anchor,
    ListNumber,
    Separator,
    ContSeparator,
    FullSeparator,
}

#[derive(Clone, Debug)]
pub struct PieceStyle {
    pub run: Run,
    pub face: Option<Rc<Face>>,
    pub size: f64,
    pub raise: f64,
    pub squeeze_avg: f64,
    /// The document balances its spaces and the run's East Asian font is an East Asian one: a compat ≤ 14 distributed
    /// line's spaces grow first to half an em, not to the font's average width.
    pub half_em_spaces: bool,
}

impl PartialEq for PieceStyle {
    fn eq(&self, o: &Self) -> bool {
        let PieceStyle { run, face, size, raise, squeeze_avg: _, half_em_spaces: _ } = self;
        let face = match (face, &o.face) {
            (Some(a), Some(b)) => Rc::ptr_eq(a, b),
            (None, None) => true,
            _ => false,
        };
        face && (Rc::ptr_eq(run, &o.run) || run.layout_eq(&o.run)) && *size == o.size && *raise == o.raise
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Object {
    Picture(Picture),
    Float(Rc<Float>),
    Note(NoteKind, i64),
    PTab(crate::docx::PTab),
    Expansion(Rc<super::expansion::Expansion>),
    /// The floats a text-wrapping break clears: left, right.
    Clear(bool, bool),
    Ruby(Rc<RubyShape>),
    /// A legacy check box: its box size (points) and whether it is checked.
    CheckBox(f64, bool),
}

/// A ruby's base and annotation, shaped, each piece's x in the object, and the annotation's raise.
#[derive(Debug, PartialEq)]
pub struct RubyShape {
    pub base: ShapedPara,
    pub text: ShapedPara,
    pub base_x: Vec<f64>,
    pub text_x: Vec<f64>,
    pub raise: f64,
    /// An annotation turned a quarter clockwise beside the base: its start (its baseline's x from the object's start,
    /// its first character's y from the line's baseline).
    pub turned: Option<[f64; 2]>,
    /// How much narrower each base character is drawn than its advance (never below no advance).
    pub narrow: f64,
    /// The object's descent in an at-least line: the turned annotation's lower half when that is deeper.
    pub at_least_descent: f64,
}

/// Each piece's x in a ruby object `wo` wide: the narrower part spread by the ruby's alignment.
fn ruby_x(s: &ShapedPara, wo: f64, align: u8) -> Vec<f64> {
    let k = s.pieces.len();
    let e = wo - s.pieces.iter().map(|p| p.width).sum::<f64>();
    let (lead, gap) = match align {
        1 if k > 1 => (0.0, e / (k - 1) as f64),
        2 if k > 0 => (e / k as f64 / 2.0, e / k as f64),
        3 => (0.0, 0.0),
        4 => (e, 0.0),
        _ => (e / 2.0, 0.0),
    };
    let mut x = lead;
    s.pieces
        .iter()
        .map(|p| {
            let at = x;
            x += p.width + gap;
            at
        })
        .collect()
}

#[derive(Clone, Debug, PartialEq)]
pub struct Piece {
    pub kind: Kind,
    pub break_after: bool,
    pub soft_hyphen: bool,
    /// The word may break after this piece (automatic hyphenation).
    pub auto_hyphen: bool,
    /// No line break before this piece (inside a fitted region of text).
    pub glued: bool,
    /// How much wider the piece counts than it is drawn when lines are broken (a fitted region in compat 15).
    pub break_extra: f64,
    pub style: u32,
    pub width: f64,
    pub ascent: f64,
    pub descent: f64,
    pub glyphs: (u32, u32),
    pub text: (u32, u32),
    pub src: Option<Unit>,
    pub object: Option<u32>,
    /// A balanced space: its width before it was widened.
    pub natural: Option<f64>,
}

/// A paragraph joined into another through its vanished mark, as it shows while hidden text does: the unit it starts
/// at, its own style, and the space between it and the one before.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    /// The unit the part starts at.
    pub start: u32,
    /// The part's own paragraph style.
    pub style: Rc<crate::docx::ParaStyle>,
    /// The space between it and the part before, points.
    pub gap: f64,
}

/// The parts of a joined paragraph ([`Part`]), the first starting at 0.
pub type Parts = Rc<[Part]>;

#[derive(Clone, Debug, PartialEq)]
pub struct ShapedPara {
    pub pieces: Box<[Piece]>,
    pub styles: Box<[PieceStyle]>,
    pub glyph_ids: Box<[u32]>,
    pub glyph_advances: Box<[f64]>,
    pub glyph_dx: Box<[f64]>,
    pub text: Box<str>,
    pub objects: Box<[Object]>,
    pub join: Option<Rc<super::join::JoinMap>>,
    /// While hidden text shows, its joined paragraphs' parts (empty otherwise): each starts its own lines.
    pub parts: Option<Parts>,
    pub em1000: bool,
    pub rules: MetricRules,
    /// The patterns, whether capitals are left alone, and the fewest letters after a break.
    pub hyphenate: Option<(super::hyphenate::Hyphenation, bool, usize)>,
    /// The document's default East Asian font is an East Asian font: East Asian paragraph layout.
    pub east_asian_default: bool,
    /// The text after a leading page or column break starts the paragraph again (first-line indent, top border).
    pub opens: bool,
    /// A cell paragraph whose only tab stop is a decimal one.
    pub decimal_lead: bool,
}

impl ShapedPara {
    /// The end of the word whose letters start at `pieces[from]` and the pieces it may break after, hyphenated as a
    /// word from there.
    pub fn points_from(&self, pieces: &[Piece], from: usize) -> (usize, Vec<usize>) {
        let Some((h, caps, right)) = &self.hyphenate else { return (from, Vec::new()) };
        word_points(pieces, &self.text, &self.styles, from, h, *caps, *right)
    }

    pub fn metrics(&self, face: &Face, run: &RunStyle, size: f64) -> (f64, f64, f64) {
        ruled(self.rules, face, size, metrics_at(face, size, self.em1000 && run.east_asia_named))
    }

    pub fn style(&self, i: usize) -> &PieceStyle {
        &self.styles[self.pieces[i].style as usize]
    }

    pub fn face(&self, i: usize) -> Option<&Rc<Face>> {
        self.style(i).face.as_ref()
    }

    pub fn run(&self, i: usize) -> &Run {
        &self.style(i).run
    }

    pub fn text(&self, i: usize) -> &str {
        let (a, b) = self.pieces[i].text;
        &self.text[a as usize..b as usize]
    }

    pub fn glyphs(&self, i: usize) -> impl Iterator<Item = (u32, f64, f64)> + '_ {
        let (a, b) = self.pieces[i].glyphs;
        (a as usize..b as usize).map(|k| (self.glyph_ids[k], self.glyph_advances[k], self.glyph_dx[k]))
    }

    pub fn object(&self, i: usize) -> Option<&Object> {
        self.pieces[i].object.map(|k| &self.objects[k as usize])
    }

    pub fn note(&self, i: usize) -> Option<(NoteKind, i64)> {
        match self.object(i) {
            Some(Object::Note(k, id)) => Some((*k, *id)),
            _ => None,
        }
    }

    pub fn len(&self) -> usize {
        self.pieces.len()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }

    pub fn bytes(&self) -> usize {
        use std::mem::size_of;
        size_of::<ShapedPara>()
            + self.pieces.len() * size_of::<Piece>()
            + self.styles.len() * size_of::<PieceStyle>()
            + self.glyph_ids.len() * (4 + 8 + 8)
            + self.text.len()
            + self.objects.len() * size_of::<Object>()
    }
}

pub fn metrics(face: &Face, size: f64) -> (f64, f64, f64) {
    metrics_at(face, size, false)
}

/// Ascent, descent and gap under the font metric options: `noLeading` drops the gap; `suppressTopSpacingWP` makes a
/// Latin font's line its size plus 2pt (a fixed-pitch font's, its size), the descent kept.
/// Whether a line may end after `c`, whatever follows it: the hyphen-minus, the en and em dashes, the en, em,
/// four-per-em and ideographic spaces and the zero-width space in every mode; `dash_breaks` adds the hyphen, the
/// figure dash, the Armenian and Hebrew hyphens and the small and fullwidth hyphen forms. No other punctuation.
fn breaks_after(c: char, dash_breaks: bool) -> bool {
    matches!(c, '-' | '\u{2013}' | '\u{2014}' | '\u{2002}' | '\u{2003}' | '\u{2005}' | '\u{200B}' | '\u{3000}')
        || dash_breaks && matches!(c, '\u{2010}' | '\u{2012}' | '\u{058A}' | '\u{05BE}' | '\u{FE58}' | '\u{FE63}' | '\u{FF0D}')
}

fn ruled(rules: MetricRules, face: &Face, size: f64, (a, d, e): (f64, f64, f64)) -> (f64, f64, f64) {
    if rules.wp_line_heights && !face.east_asian {
        let h = if face.fixed_pitch { size } else { size + 2.0 };
        return ((h - d).max(0.0), d, 0.0);
    }
    (a, d, if rules.no_leading { 0.0 } else { e })
}

pub fn metrics_at(face: &Face, size: f64, em1000: bool) -> (f64, f64, f64) {
    if em1000 {
        let r = |v: f64| (v * 1000.0 / face.upem).round();
        metrics_from(FontMetrics { ascent: r(face.ascent), descent: r(face.descent), leading: r(face.leading), upem: 1000.0 }, size)
    } else {
        metrics_from(FontMetrics { ascent: face.ascent, descent: face.descent, leading: face.leading, upem: face.upem }, size)
    }
}

/// Vertical metrics in font units.
#[derive(Clone, Copy)]
pub struct FontMetrics {
    pub ascent: f64,
    pub descent: f64,
    pub leading: f64,
    pub upem: f64,
}

/// Ascent, descent and gap in points at `size`.
pub fn metrics_from(m: FontMetrics, size: f64) -> (f64, f64, f64) {
    let FontMetrics { ascent: a, descent: d, leading: g, upem } = m;
    let above = Lu::from_font(a + g, size, upem);
    let gap = Lu::from_font(g, size, upem);
    let below = Lu::from_font(d, size, upem);
    (Lu(above.0 - gap.0).to_pt(), below.to_pt(), gap.to_pt())
}

fn width_at_em1000(advance: f64, upem: f64, size: f64) -> f64 {
    let w = (advance * 1000.0 / upem).round();
    (w * 2.0 * size * 2048.0 / 1000.0).floor() / super::units::LU_PER_PT
}

/// The Mac small-caps size of `hps` half-points: the next smaller size of the Mac size table, or 10pt below the
/// size rounded up to 10pt above 72pt.
fn mac_small_caps(hps: i64) -> i64 {
    const SIZES: [i64; 11] = [14, 18, 20, 24, 28, 36, 48, 72, 96, 120, 144];
    if hps <= 144 {
        let i = SIZES.iter().position(|&s| s >= hps).unwrap_or(SIZES.len());
        SIZES[i.max(1) - 1]
    } else {
        (((hps + 19) / 20 * 20).min(3276) - 20).max(144)
    }
}

/// The text border of piece `k`'s box, if it is in one: a text or space piece of a run with `w:bdr`.
pub fn boxed<'s>(pieces: &[Piece], styles: &'s [PieceStyle], k: usize) -> Option<&'s crate::docx::props::Border> {
    let p = pieces.get(k).filter(|p| matches!(p.kind, Kind::Text | Kind::Space) && p.glyphs.1 > p.glyphs.0)?;
    styles[p.style as usize].run.border.as_ref()
}

/// The text border whose box goes on from piece `k` to the next: a line broken between them closes its part of the
/// box with a side on each line.
pub fn box_continues<'s>(pieces: &[Piece], styles: &'s [PieceStyle], k: usize) -> Option<&'s crate::docx::props::Border> {
    let b = boxed(pieces, styles, k)?;
    (boxed(pieces, styles, k + 1) == Some(b)).then_some(b)
}

/// A text border's side, in points: as laid out (twips) and as drawn (600-dpi device pixels).
pub fn border_side(b: &crate::docx::props::Border) -> (f64, f64) {
    (border_units(b, 1440) as f64 / 20.0, border_units(b, 600) as f64 * super::units::DEVICE_PX / super::units::LU_PER_PT)
}

/// One side of a text border in device units at `dpi`: its space, then its lines and gaps (twice with a shadow), each
/// part truncated to the device and at least one unit.
fn border_units(b: &crate::docx::props::Border, dpi: i64) -> i64 {
    let dev = |tw: i64| (tw * dpi / 1440).max(1);
    let sz = (b.width * 8.0).round() as i64;
    let w = dev(sz * 5 / 2);
    use crate::docx::props::BorderStyle::*;
    let total = match b.style {
        None | Nil => 0,
        Double => 3 * w,
        Triple => 5 * w,
        ThinThickSmallGap | ThickThinSmallGap => w + 2 * dev(15),
        ThinThickThinSmallGap => w + 4 * dev(15),
        ThinThickMediumGap | ThickThinMediumGap => w + 2 * (w / 2).max(1),
        ThinThickThinMediumGap => w + 4 * (w / 2).max(1),
        ThinThickLargeGap | ThickThinLargeGap => dev(30) + dev(15) + w,
        ThinThickThinLargeGap => dev(30) + 2 * (w + dev(15)),
        Wave => dev(if sz == 12 { 75 } else { 60 }),
        DoubleWave => dev(105),
        DashDotStroked => dev(60),
        ThreeDEmboss | ThreeDEngrave => w + 2 * dev(if sz < 24 { 15 } else { 30 }),
        _ => w,
    };
    let space = (b.space * 20.0).round() as i64;
    space * dpi / 1440 + if b.shadow { 2 } else { 1 } * total
}

pub fn hp(x: f64) -> i64 {
    (2.0 * x).round() as i64
}

pub fn symbol_unicode(family: &str, c: char) -> char {
    let cp = c as u32;
    let code = match cp {
        0xF020..=0xF0FF => cp - 0xF000,
        0x20..=0xFF if matches!(family, "Symbol" | "Wingdings") => cp,
        _ => return c,
    };
    let mapped = match family {
        "Symbol" => match code {
            0xB7 => 0x2022,
            0xA7 => 0x2663,
            0xA8 => 0x2666,
            0xA9 => 0x2665,
            0xAA => 0x2660,
            0xB0 => 0xB0,
            0xB1 => 0xB1,
            0xB4 => 0xD7,
            0xB8 => 0xF7,
            0xAE => 0x2192,
            0xAC => 0x2190,
            0xD6 => 0x221A,
            0xE5 => 0x2211,
            _ => 0,
        },
        "Wingdings" => match code {
            0xA7 => 0x25AA,
            0x6C => 0x25CF,
            0x6E => 0x25A0,
            0x6F => 0x25A1,
            0x71 => 0x2751,
            0x75 => 0x25C6,
            0x76 => 0x2756,
            0xA8 => 0x25FB,
            0xD8 => 0x27A2,
            0xE8 => 0x2794,
            0xFC => 0x2713,
            0xFD => 0x2612,
            0xFE => 0x2611,
            0x9F => 0x2022,
            _ => 0,
        },
        _ => 0,
    };
    char::from_u32(mapped).filter(|_| mapped != 0).unwrap_or(c)
}

pub(crate) fn family_for(c: char, run: &RunStyle) -> &str {
    let cp = c as u32;
    if is_east_asian(cp) || (run.hint_east_asia && shared_with_east_asia(cp)) {
        return &run.east_asia;
    }
    if cp < 0x80 { &run.ascii } else { &run.h_ansi }
}

pub(super) fn is_east_asian(cp: u32) -> bool {
    matches!(cp, 0x1100..=0x11FF | 0x2E80..=0x9FFF | 0xA960..=0xA97F | 0xAC00..=0xD7FF | 0xF900..=0xFAFF | 0xFE30..=0xFE4F | 0xFF00..=0xFFEF | 0x20000..=0x2FFFF)
}

/// List suffix space width, in em.
const LIST_SUFFIX_SPACE_EM: f64 = 569.0 / 2048.0;

/// East Asian punctuation family.
const EAST_ASIAN_PUNCTUATION: &str = "MS Mincho";

fn shared_with_east_asia(cp: u32) -> bool {
    match cp {
        0xA1 | 0xA4 | 0xA7 | 0xA8 | 0xAA | 0xAD | 0xAF | 0xD7 | 0xF7 => true,
        0xB0..=0xB4 | 0xB6..=0xBA | 0xBC..=0xBF => true,
        // Greek and Cyrillic.
        0x370..=0x4FF => true,
        0x200B..=0x200F | 0x2028..=0x202E => false,
        0x2000..=0x2BFF => true,
        _ => false,
    }
}

struct Builder<'a> {
    fonts: &'a Fonts,
    pieces: Vec<Piece>,
    styles: Vec<PieceStyle>,
    glyph_ids: Vec<u32>,
    glyph_advances: Vec<f64>,
    glyph_dx: Vec<f64>,
    text: String,
    objects: Vec<Object>,
    em1000: bool,
    rules: MetricRules,
    /// A custom-mark note reference: the note goes with the next piece (its mark).
    pending_note: Option<Object>,
    /// Shaping small capitals: the run's own size, which the line takes its height from.
    small_caps_of: Option<f64>,
}

struct NewPiece {
    kind: Kind,
    style: PieceStyle,
    ascent: f64,
    descent: f64,
    width: f64,
    break_after: bool,
    soft_hyphen: bool,
    object: Option<Object>,
}

impl<'a> Builder<'a> {
    fn new(fonts: &'a Fonts, em1000: bool, rules: MetricRules) -> Builder<'a> {
        Builder {
            fonts,
            pieces: Vec::new(),
            styles: Vec::new(),
            glyph_ids: Vec::new(),
            glyph_advances: Vec::new(),
            glyph_dx: Vec::new(),
            text: String::new(),
            objects: Vec::new(),
            em1000,
            rules,
            pending_note: None,
            small_caps_of: None,
        }
    }

    /// Runs of text shaped on their own (a ruby's base or annotation).
    fn sub(&self, parts: &[(String, Run)], view: crate::docx::review::MarkupView) -> Result<ShapedPara, Yield> {
        let mut b = Builder::new(self.fonts, self.em1000, self.rules);
        for (t, r) in parts {
            b.text(t, run_in(r, view))?;
        }
        Ok(b.finish())
    }

    fn face(&self, family: &str, run: &RunStyle) -> Option<Rc<Face>> {
        self.fonts.face(family, run.category(family), run.bold, run.italic)
    }

    fn style_index(&mut self, s: PieceStyle) -> u32 {
        match self.styles.iter().rev().take(8).position(|x| *x == s) {
            Some(back) => (self.styles.len() - 1 - back) as u32,
            None => {
                self.styles.push(s);
                (self.styles.len() - 1) as u32
            }
        }
    }

    fn push(&mut self, p: NewPiece, text: &str, glyphs: &[Glyph]) {
        let g0 = self.glyph_ids.len() as u32;
        for g in glyphs {
            self.glyph_ids.push(g.id);
            self.glyph_advances.push(g.advance);
            self.glyph_dx.push(g.dx);
        }
        let t0 = self.text.len() as u32;
        self.text.push_str(text);
        let object = p.object.or_else(|| self.pending_note.take()).map(|o| {
            self.objects.push(o);
            (self.objects.len() - 1) as u32
        });
        let style = self.style_index(p.style);
        self.pieces.push(Piece {
            kind: p.kind,
            break_after: p.break_after,
            soft_hyphen: p.soft_hyphen,
            auto_hyphen: false,
            glued: false,
            break_extra: 0.0,
            style,
            width: p.width,
            ascent: p.ascent,
            descent: p.descent,
            glyphs: (g0, self.glyph_ids.len() as u32),
            text: (t0, self.text.len() as u32),
            src: None,
            object,
            natural: None,
        });
    }

    /// The size a raised or lowered run is drawn at, and how far it is raised. The limits come from the output
    /// device's pixel metrics at 600 dpi, in half-points; small capitals are raised as their full size.
    fn vertical(&self, run: &RunStyle, face: &Face) -> (f64, f64) {
        let base = run.size;
        let full = self.small_caps_of.unwrap_or(base);
        let device = |half_points: i64| face.device_metrics((half_points as f64 * 600.0 / 144.0).round() as i64);
        let to_hp = |px: i64| (px as f64 * 144.0 / 600.0).round() as i64;
        let (size, mut raise) = match run.vert_align {
            VertAlign::Baseline => (base, 0.0),
            VertAlign::Superscript => {
                let size = hp(base * face.sup_size / face.upem).max(2) as f64 / 2.0;
                let (a, _, e) = device(hp(full));
                let (asup, _, _) = device(hp(full * face.sup_size / face.upem).max(2));
                // `noLeading` leaves the external leading out of the ascent too.
                let (a, asup) = (to_hp(a + if self.rules.no_leading { 0 } else { e }), to_hp(asup));
                let limit = (a / 3).max(a - asup);
                let r = hp(full * face.sup_offset / face.upem).min(limit);
                (size, r as f64 / 2.0)
            }
            VertAlign::Subscript => {
                let size = hp(base * face.sub_size / face.upem).max(2) as f64 / 2.0;
                let (_, d, _) = device(hp(full));
                let (_, dsub, _) = device(hp(full * face.sub_size / face.upem).max(2));
                let off = hp(full * face.sub_offset / face.upem);
                let drop = off.min(to_hp(d) - to_hp(dsub));
                (size, -(drop as f64) / 2.0)
            }
        };
        raise += run.position;
        (size, raise)
    }

    fn new_piece(&self, kind: Kind, run: &Run, face: Option<Rc<Face>>, size: f64, raise: f64) -> NewPiece {
        // Small capitals are as tall in the line as their run's own size, like raised and lowered text.
        let (metric_size, mut shift) = match (run.vert_align, self.small_caps_of) {
            (VertAlign::Baseline, own) => (own.unwrap_or(size), raise),
            (_, own) => (own.unwrap_or(run.size), run.position),
        };
        if self.rules.no_raise_lower {
            shift -= run.position;
        }
        let (mut ascent, mut descent) = match &face {
            Some(f) => {
                let (a, d, e) = ruled(self.rules, f, metric_size, metrics_at(f, metric_size, self.em1000 && run.east_asia_named));
                (a + e, d)
            }
            None => (0.0, 0.0),
        };
        ascent = (ascent + shift).max(0.0);
        descent = (descent - shift).max(0.0);
        NewPiece {
            kind,
            style: PieceStyle { run: run.clone(), face, size, raise, squeeze_avg: 0.0, half_em_spaces: false },
            ascent,
            descent,
            width: 0.0,
            break_after: false,
            soft_hyphen: false,
            object: None,
        }
    }

    fn flush_text(&mut self, pend: &mut String, runs: &mut Vec<(usize, Run)>, units: &mut Vec<u32>) -> Result<(), Yield> {
        let Some(r) = runs.first().map(|(_, r)| r.clone()) else { return Ok(()) };
        let first = self.pieces.len();
        self.text(pend, &r)?;
        let mut restyled: Vec<(u32, usize, u32)> = Vec::new();
        let (mut c, mut seg) = (0usize, 0usize);
        for i in first..self.pieces.len() {
            let u = units.get(c).or(units.last()).copied().unwrap_or(0);
            self.pieces[i].src = Some(Unit(u));
            while runs.get(seg + 1).is_some_and(|(at, _)| *at <= c) {
                seg += 1;
            }
            if seg > 0 {
                let old = self.pieces[i].style;
                let style = match restyled.iter().find(|(s, k, _)| *s == old && *k == seg) {
                    Some(&(_, _, new)) => new,
                    None => {
                        let mut st = self.styles[old as usize].clone();
                        let own = &runs[seg].1;
                        st.run = if Rc::ptr_eq(&st.run, &r) { own.clone() } else { Rc::new(RunStyle { rev: own.rev.clone(), ..(*st.run).clone() }) };
                        let new = self.style_index(st);
                        restyled.push((old, seg, new));
                        new
                    }
                };
                self.pieces[i].style = style;
            }
            let (a, b) = self.pieces[i].text;
            c += self.text[a as usize..b as usize].chars().count();
        }
        pend.clear();
        runs.clear();
        units.clear();
        Ok(())
    }

    fn small_caps_text(&mut self, seg: &str, small: bool, reduced: &Run, plain: &Run, own: f64) -> Result<(), Yield> {
        if !small {
            return self.text(seg, plain);
        }
        let outer = self.small_caps_of.replace(own);
        let r = self.text(seg, reduced);
        self.small_caps_of = outer;
        r
    }

    fn text(&mut self, text: &str, run: &Run) -> Result<(), Yield> {
        if self.rules.whole_point_spacing && run.spacing.fract() != 0.0 {
            let mut whole = (**run).clone();
            whole.spacing = run.spacing.trunc();
            return self.text(text, &Rc::new(whole));
        }
        if run.small_caps && !run.caps {
            let mut small = (**run).clone();
            small.small_caps = false;
            small.caps = true;
            small.size =
                if self.rules.mac_small_caps { mac_small_caps(hp(run.size)) } else { ((hp(run.size) * 4 + 2) / 5).clamp(2, 3276) } as f64 / 2.0;
            let small = Rc::new(small);
            let mut plain = (**run).clone();
            plain.small_caps = false;
            let plain = Rc::new(plain);
            let mut seg = String::new();
            let mut seg_small = false;
            for c in text.chars() {
                let is_small =
                    c.is_lowercase() || matches!(c, ' ' | '\u{3000}' | '\u{2005}' | '\u{300}' | '\u{301}' | '\u{303}' | '\u{309}' | '\u{323}');
                if is_small != seg_small && !seg.is_empty() {
                    self.small_caps_text(&seg, seg_small, &small, &plain, run.size)?;
                    seg.clear();
                }
                seg_small = is_small;
                seg.push(c);
            }
            if !seg.is_empty() {
                self.small_caps_text(&seg, seg_small, &small, &plain, run.size)?;
            }
            return Ok(());
        }
        let mut shown: String = if run.caps { text.to_uppercase() } else { text.to_string() };
        if shown.chars().any(|c| symbol_unicode(family_for(c, run), c) != c) {
            shown = shown
                .chars()
                .map(|c| {
                    let fam = family_for(c, run);
                    let m = symbol_unicode(fam, c);
                    let installed = self.face(fam, run).is_some_and(|f| f.family.eq_ignore_ascii_case(fam));
                    if installed { c } else { m }
                })
                .collect();
        }
        let mut stretch_start = 0;
        let mut stretch_face: Option<Rc<Face>> = None;
        let mut idx = Vec::new();
        let mut faces: Vec<(*const str, Option<Rc<Face>>)> = Vec::new();
        for (i, c) in shown.char_indices() {
            let mut fam = family_for(c, run);
            let mut face = None;
            for _ in 0..2 {
                face = match faces.iter().find(|(f, _)| std::ptr::eq(*f, fam)) {
                    Some((_, f)) => f.clone(),
                    None => {
                        let f = self.face(fam, run);
                        faces.push((fam as *const str, f.clone()));
                        f
                    }
                };
                let cp = c as u32;
                if run.hint_east_asia
                    && !is_east_asian(cp)
                    && shared_with_east_asia(cp)
                    && std::ptr::eq(fam, run.east_asia.as_str())
                    && face.as_ref().is_some_and(|f| !f.east_asian)
                {
                    fam = if run.east_asia == "Times New Roman" {
                        &run.h_ansi
                    } else if self.fonts.resolves(EAST_ASIAN_PUNCTUATION, run.bold, run.italic) {
                        EAST_ASIAN_PUNCTUATION
                    } else {
                        if let Some(f) = self.fonts.east_asian_punctuation(run.bold, run.italic).filter(|f| f.has_glyph(c)) {
                            face = Some(f);
                        }
                        break;
                    };
                    continue;
                }
                break;
            }
            if let Some(f) = &face
                && !f.has_glyph(c)
                && !c.is_whitespace()
                && c != '\u{AD}'
                && c != '\u{2011}'
                && let Some(fb) = self.fonts.fallback(c, run.bold, run.italic)
            {
                face = Some(fb);
            }
            let same = match (&face, &stretch_face) {
                (Some(a), Some(b)) => Rc::ptr_eq(a, b),
                (None, None) => true,
                _ => false,
            };
            // The half-width voiced marks are characters of their own, not part of the one before.
            if i > 0 && (!same || matches!(c, '\u{FF9E}' | '\u{FF9F}')) {
                idx.push((stretch_start, i, stretch_face.take()));
                stretch_start = i;
            }
            stretch_face = face;
        }
        if stretch_start < shown.len() {
            idx.push((stretch_start, shown.len(), stretch_face));
        }
        for (a, b, face) in idx {
            crate::prof::time("stretch", || self.shape_stretch(&shown[a..b], run, face));
        }
        Ok(())
    }

    fn shape_stretch(&mut self, s: &str, run: &Run, face: Option<Rc<Face>>) {
        let Some(face) = face else { return };
        let (size, raise) = self.vertical(run, &face);
        let kern = run.kern > 0.0 && size >= run.kern - 1e-9;
        let shown_hyphens = self.rules.show_optional_hyphens;
        let shaped_text: String = s
            .chars()
            .map(|c| match c {
                '\u{2011}' => '-',
                '\u{AD}' if shown_hyphens => '\u{AC}',
                c => c,
            })
            .collect();
        let ligatures = if run.spacing != 0.0 { run.ligatures & 16 } else { run.ligatures };
        let mut glyphs = face.shape(&shaped_text, kern, ligatures, run.figures);
        // Synthesized bold: each glyph one font unit wider than the regular face's.
        // ponytail: Word's extra is glyph-dependent (0.0002-0.0007 em); one unit is its mean.
        if face.sim_bold {
            for g in &mut glyphs {
                g.advance += 1.0;
            }
        }
        let scale = face.scale(size) * run.scale / 100.0;
        let mut starts: Vec<u32> = glyphs.iter().map(|g| g.cluster).collect();
        starts.sort_unstable();
        starts.dedup();
        let src_chars: Vec<char> = s.chars().collect();
        let shaped_map: Vec<u32> = shaped_text.char_indices().map(|(i, _)| i as u32).collect();
        // Compat ≤ 14 fits a kerned run with the legacy kern table's pairs on the unkerned advances.
        let kern_table: Option<Vec<f64>> = (kern && self.rules.kern_table_fit && !(self.em1000 && run.east_asia_named)).then(|| {
            let bold = if face.sim_bold { 1.0 } else { 0.0 };
            (0..glyphs.len())
                .map(|i| face.advance(glyphs[i].id) + bold + glyphs.get(i + 1).map_or(0.0, |n| face.kern_pair(glyphs[i].id, n.id)))
                .collect()
        });
        let mut by_cluster: Vec<usize> = (0..glyphs.len()).collect();
        by_cluster.sort_by_key(|&i| glyphs[i].cluster);
        let mut gi = 0;
        let mut cluster_glyphs: Vec<Glyph> = Vec::new();
        let mut chars = String::new();
        for (k, &cs) in starts.iter().enumerate() {
            let ce = starts.get(k + 1).copied().unwrap_or(shaped_text.len() as u32);
            let (c0, c1) = (shaped_map.partition_point(|&b| b < cs), shaped_map.partition_point(|&b| b < ce));
            chars.clear();
            chars.extend(&src_chars[c0..c1]);
            let g0 = gi;
            while gi < by_cluster.len() && glyphs[by_cluster[gi]].cluster == cs {
                gi += 1;
            }
            cluster_glyphs.clear();
            cluster_glyphs.extend(by_cluster[g0..gi].iter().map(|&i| glyphs[i]));
            let first = chars.chars().next().unwrap_or(' ');
            // The en, em and four-per-em spaces and the zero-width space hang at a line end like spaces.
            let kind = if matches!(first, ' ' | '\u{3000}' | '\u{2002}' | '\u{2003}' | '\u{2005}' | '\u{200B}') { Kind::Space } else { Kind::Text };
            let n_chars = c1 - c0;
            let mut p = self.new_piece(kind, run, Some(face.clone()), size, raise);
            p.width = if self.em1000 && run.east_asia_named {
                let at = |g: &Glyph| width_at_em1000(face.advance(g.id), face.upem, size) + (g.advance - face.advance(g.id)) * face.scale(size);
                cluster_glyphs.iter().map(at).sum::<f64>() * run.scale / 100.0
            } else {
                cluster_glyphs.iter().map(|g| g.advance).sum::<f64>() * scale
            } + run.spacing * n_chars as f64;
            // Condensed spacing never takes a character below no width.
            p.width = p.width.max(0.0);
            let fit = kern_table
                .as_ref()
                .map(|kt| (by_cluster[g0..gi].iter().map(|&i| kt[i]).sum::<f64>() * scale + run.spacing * n_chars as f64).max(0.0));
            p.break_after = kind == Kind::Space || breaks_after(first, self.rules.dash_breaks);
            if first == '\u{AD}' && self.rules.show_optional_hyphens {
                p.break_after = true;
            } else if first == '\u{AD}' {
                p.soft_hyphen = true;
                p.break_after = true;
                p.width = 0.0;
            }
            if chars.contains('\u{2011}') {
                let shown = chars.replace('\u{2011}', "-");
                self.push(p, &shown, &cluster_glyphs);
            } else {
                let text = std::mem::take(&mut chars);
                self.push(p, &text, &cluster_glyphs);
                chars = text;
            }
            if let (Some(fit), Some(q)) = (fit, self.pieces.last_mut())
                && !q.soft_hyphen
            {
                q.break_extra = fit - q.width;
            }
        }
    }

    fn atom(&mut self, p: NewPiece, text: &str) {
        self.push(p, text, &[]);
    }

    /// An inline picture or shape: on the baseline, breakable on both sides.
    fn picture(&mut self, pic: crate::docx::Picture, run: &Run) {
        let mut p = self.new_piece(Kind::Object, run, None, run.size, 0.0);
        let [l, t, r, b] = pic.effect;
        p.width = pic.w + l + r;
        p.ascent = (pic.h + t + b + run.position).max(0.0);
        p.descent = (-run.position).max(0.0);
        p.object = Some(Object::Picture(pic));
        p.break_after = true;
        if let Some(q) = self.pieces.last_mut().filter(|q| q.kind != Kind::ListNumber) {
            q.break_after = true;
        }
        self.atom(p, "\u{FFFC}");
    }

    fn paragraph(&mut self, para: &Paragraph, space: &ShapeSpace) -> Result<(), Yield> {
        self.list_label(para, space)?;
        let list_end = self.pieces.len();
        let (mut field, mut note) = (0usize, 0usize);
        let mut at: u32 = 0;
        let shown = crate::docx::fields::layout_shown(&para.inlines);
        let mut result_of: Vec<Option<u32>> = vec![None; para.inlines.len()];
        {
            let starts: Vec<u32> = para.inlines.iter().scan(0u32, |at, i| Some(std::mem::replace(at, *at + i.units() as u32))).collect();
            for s in crate::docx::fields::spans(&para.inlines) {
                if let (Inline::FieldBegin { view: crate::docx::FieldView::Result, .. }, Some(sep)) = (&para.inlines[s.begin], s.sep) {
                    for k in sep + 1..s.end {
                        result_of[k].get_or_insert(starts[s.begin]);
                    }
                }
            }
        }
        let mut pend = String::new();
        let mut pend_runs: Vec<(usize, Run)> = Vec::new();
        let mut pend_units: Vec<u32> = Vec::new();
        let view = space.view;
        let mut stand_in = None;
        if let Some(f) = space.float.clone().filter(|f| !para.inlines.iter().any(|i| matches!(i, Inline::Float(g, _) if g.id == f.id))) {
            let run = para.mark_in(view);
            let mut p = self.new_piece(Kind::Anchor, run, None, run.size, 0.0);
            p.object = Some(Object::Float(f));
            self.atom(p, "");
        }
        let expanded = space.expansion.as_ref().and_then(|e| {
            crate::docx::fields::spans(&para.inlines)
                .into_iter()
                .find(|s| matches!(para.inlines[s.begin], Inline::FieldBegin { id, .. } if id == e.field))
                .map(|s| (s.begin..=s.end, e.clone()))
        });
        let in_frame = !space.frame_breaks && para.para_style_in(view).in_frame;
        for (k, inl) in para.inlines.iter().enumerate() {
            let evaluated = matches!(inl, Inline::FieldBegin { kind: Some(_), .. });
            if let Some((span, e)) = expanded.as_ref().filter(|(s, _)| s.contains(&k)) {
                if evaluated {
                    field += 1;
                }
                if k == *span.start()
                    && let Some(run) = inl.run()
                {
                    self.flush_text(&mut pend, &mut pend_runs, &mut pend_units)?;
                    let mut p = self.new_piece(Kind::Object, run_in(run, view), None, run.size, 0.0);
                    (p.width, p.ascent, p.descent) = (e.size.0, e.size.1, 0.0);
                    p.object = Some(Object::Expansion(e.clone()));
                    p.break_after = true;
                    if let Some(q) = self.pieces.last_mut().filter(|q| q.kind != Kind::ListNumber) {
                        q.break_after = true;
                    }
                    self.atom(p, "\u{FFFC}");
                    if let Some(last) = self.pieces.last_mut() {
                        last.src = Some(Unit(at));
                    }
                }
                at += inl.units() as u32;
                continue;
            }
            if inl.run().is_some_and(|r| (r.hidden && !space.show_hidden) || space.markup.hides(view, &r.rev)) || shown[k] == Shown::Not {
                // A deletion drawn as a stand-in character: one for each deletion, at its start.
                if let Some((c, r)) =
                    inl.run().filter(|r| !r.hidden || space.show_hidden).and_then(|r| Some((space.markup.stand_in(view, &r.rev)?, r)))
                    && shown[k] != Shown::Not
                    && inl.units() > 0
                {
                    let id = r.rev.del.as_ref().map(|d| d.id);
                    if stand_in != id {
                        let run = run_in(r, view);
                        if pend_runs.first().is_some_and(|(_, p)| !shapes_alike(p, run)) {
                            self.flush_text(&mut pend, &mut pend_runs, &mut pend_units)?;
                        }
                        if !pend_runs.last().is_some_and(|(_, p)| Rc::ptr_eq(p, run) || p.layout_eq(run)) {
                            pend_runs.push((pend_units.len(), run.clone()));
                        }
                        pend.push(c);
                        pend_units.push(at);
                        stand_in = id;
                    }
                }
                // Counted though not drawn, a deleted reference or field among them.
                match inl {
                    _ if evaluated => field += 1,
                    Inline::NoteRef { .. } | Inline::NoteMark(..) => note += 1,
                    _ => {}
                }
                at += inl.units() as u32;
                continue;
            }
            if inl.units() > 0 {
                stand_in = None;
            }
            if let (Inline::Text(t, run), Shown::Itself) = (inl, &shown[k]) {
                let marked = marked_run(run_in(run, view), view, &space.markup);
                let run = &marked;
                if pend_runs.first().is_some_and(|(_, p)| !shapes_alike(p, run)) {
                    self.flush_text(&mut pend, &mut pend_runs, &mut pend_units)?;
                }
                if !pend_runs.last().is_some_and(|(_, p)| Rc::ptr_eq(p, run) || p.layout_eq(run)) {
                    pend_runs.push((pend_units.len(), run.clone()));
                }
                pend.push_str(t);
                match result_of[k] {
                    Some(b) => pend_units.extend((0..t.chars().count()).map(|_| b)),
                    None => pend_units.extend((0..t.chars().count() as u32).map(|c| at + c)),
                }
                at += inl.units() as u32;
                continue;
            }
            // A code's brace of a field across paragraphs showing its code: in its edge's run.
            if let (Inline::FieldEdge { run: r, .. }, Shown::Value(v)) = (inl, &shown[k])
                && !((r.hidden && !space.show_hidden) || space.markup.hides(view, &r.rev))
            {
                self.flush_text(&mut pend, &mut pend_runs, &mut pend_units)?;
                let first = self.pieces.len();
                let run = marked_run(run_in(r, view), view, &space.markup);
                self.text(v, &run)?;
                for i in first..self.pieces.len() {
                    self.pieces[i].src = Some(Unit(at));
                }
                at += inl.units() as u32;
                continue;
            }
            if matches!(
                inl,
                Inline::Foreign(_)
                    | Inline::FieldEdge { .. }
                    | Inline::Range(_)
                    | Inline::CommentRef { .. }
                    | Inline::ControlStart(_)
                    | Inline::ControlEnd(_)
            ) {
                at += inl.units() as u32;
                continue;
            }
            self.flush_text(&mut pend, &mut pend_runs, &mut pend_units)?;
            let first = self.pieces.len();
            if let Shown::Value(v) = &shown[k] {
                let text = if evaluated {
                    field += 1;
                    space.fields.get(field - 1).cloned().flatten().unwrap_or_else(|| v.clone())
                } else {
                    v.clone()
                };
                if let (false, Some(run)) = (text.is_empty(), inl.run()) {
                    match crate::docx::fields::span_at(&para.inlines, k).filter(|_| evaluated) {
                        Some(s) => {
                            for (t, r) in crate::docx::fields::value_runs(&para.inlines, s, &text, run) {
                                self.text(&t, &marked_run(run_in(&r, view), view, &space.markup))?;
                            }
                        }
                        None => self.text(&text, &marked_run(run_in(run, view), view, &space.markup))?,
                    }
                }
            }
            let run = inl.run().map(|r| run_in(r, view));
            match (inl, run) {
                (Inline::Text(t, _), Some(run)) => self.text(t, run)?,
                (Inline::Tab(_), Some(run)) => {
                    let f = self.face(&run.ascii, run);
                    let p = self.new_piece(Kind::Tab, run, f, run.size, run.position);
                    self.atom(p, "\t");
                }
                (Inline::PTab(t, _), Some(run)) => {
                    let f = self.face(&run.ascii, run);
                    let mut p = self.new_piece(Kind::Tab, run, f, run.size, run.position);
                    p.object = Some(Object::PTab(*t));
                    self.atom(p, "\t");
                }
                (Inline::Break(BreakKind::Page | BreakKind::Column, _), Some(_)) if space.in_cell || in_frame => {}
                (Inline::Break(k, _), Some(run)) => {
                    let kind = match k {
                        BreakKind::Page => Kind::PageBreak,
                        BreakKind::Column => Kind::ColumnBreak,
                        _ => Kind::LineBreak,
                    };
                    let f = self.face(&run.ascii, run);
                    let mut p = self.new_piece(kind, run, f, run.size, 0.0);
                    p.object = match k {
                        BreakKind::ClearLeft => Some(Object::Clear(true, false)),
                        BreakKind::ClearRight => Some(Object::Clear(false, true)),
                        BreakKind::ClearAll => Some(Object::Clear(true, true)),
                        _ => None,
                    };
                    self.atom(p, "");
                }
                (Inline::Sym { ch, font, control, .. }, Some(run)) => {
                    let mut r = (*marked_run(run, view, &space.markup)).clone();
                    r.ascii = font.clone();
                    r.h_ansi = font.clone();
                    if control.is_some() && run.hint_east_asia {
                        r.east_asia = font.clone();
                    }
                    self.text(&ch.to_string(), &Rc::new(r))?;
                }
                // A legacy check box: one character of its code run's font at the box size, as wide as that font's
                // single line height there in whole device pixels; a break opportunity on both sides.
                (Inline::FieldBegin { kind: Some(FieldKind::CheckBox { size, checked }), .. }, Some(run)) => self.check_box(size, checked, run),
                // A legacy drop-down without entries: a blank as wide as five of its font's digit zeros, as tall as
                // its run's text.
                // ponytail: one unbreakable piece; whether Word breaks inside the blank is unknown.
                (Inline::FieldBegin { kind: Some(FieldKind::DropDown), value: None, .. }, Some(run)) => {
                    let face = self.face(&run.ascii, run);
                    let zero = face.as_ref().and_then(|f| Some(f.advance(f.glyph('0')?) * f.scale(run.size)));
                    let mut blank = self.new_piece(Kind::Text, run, face, run.size, 0.0);
                    blank.width = 5.0 * zero.unwrap_or(run.size / 2.0);
                    // No face: it draws nothing.
                    blank.style.face = None;
                    self.atom(blank, "\u{FFFC}");
                }
                (Inline::Picture(pic, _), Some(run)) => {
                    let mut pic = pic.clone();
                    if let Some(&(_, h)) = pic.text.as_ref().and_then(|t| space.fitted.iter().find(|(id, _)| *id == t.id)) {
                        pic.h = h;
                    }
                    self.picture(pic, run)
                }
                // A ruby: one object as wide as the wider of its base and annotation, as tall as the base or the
                // annotation raised over it, as deep as the base.
                (Inline::Ruby(r, _), Some(run)) if r.align != 5 || space.vertical => self.ruby_piece(r, run, view)?,
                // `rightVertical` in horizontal text: the annotation turned a quarter clockwise after the base, centred
                // on the base text's middle. Each base character is the ruby run's size in half-points (in layout
                // units) narrower, down to no advance, its own character spacing ignored; the object adds the
                // annotation's height as a centred vertical line and the ruby run's character spacing; the line is as
                // tall as the annotation is long, about its middle. The annotation is one font at one size: every run
                // at `w:hps`, in the first run's ascii font, not bold, in its own colour.
                (Inline::Ruby(r, _), Some(run)) => self.turned_ruby_piece(r, run, view)?,
                (Inline::DateBlock(_, text, _), Some(run)) => self.text(text, &marked_run(run, view, &space.markup))?,
                (Inline::Float(f, _), Some(_)) if space.hide == Some(f.id) || f.hidden() => {}
                // A note's anchor: an inline object where it stands.
                (Inline::Float(f, _), Some(run)) if f.in_note => self.picture(
                    crate::docx::Picture {
                        w: f.w,
                        h: f.h,
                        image: f.image,
                        alt: f.alt.clone(),
                        lock_aspect: f.lock_aspect,
                        effect: f.effect,
                        shape: f.shape.clone(),
                        text: f.text_box.clone().map(|text_box| Box::new(crate::docx::model::InlineText { id: f.id, text_box })),
                        markup: None,
                        origin: crate::docx::Origin::NONE,
                    },
                    run,
                ),
                (Inline::Float(f, _), Some(run)) => {
                    let mut p = self.new_piece(Kind::Anchor, run, None, run.size, 0.0);
                    let previewed = space.float.clone().filter(|p| p.id == f.id);
                    p.object = Some(Object::Float(previewed.unwrap_or_else(|| Rc::new((**f).clone()))));
                    self.atom(p, "");
                }
                (Inline::NoteRef { kind, id, custom, .. }, Some(run)) => {
                    let number = space.notes.get(note).cloned().unwrap_or_default();
                    note += 1;
                    if *custom {
                        self.pending_note = Some(Object::Note(*kind, *id));
                    } else {
                        let start = self.pieces.len();
                        self.text(&number, &marked_run(run, view, &space.markup))?;
                        if start < self.pieces.len() {
                            self.objects.push(Object::Note(*kind, *id));
                            self.pieces[start].object = Some((self.objects.len() - 1) as u32);
                        }
                    }
                }
                (Inline::NoteMark(_, _, _), Some(run)) => {
                    let number = space.notes.get(note).cloned().unwrap_or_default();
                    note += 1;
                    self.text(&number, &marked_run(run, view, &space.markup))?;
                }
                (Inline::Separator { continuation, full, .. }, Some(run)) => {
                    let f = self.face(&run.ascii, run);
                    let kind = match (*continuation, *full) {
                        (_, true) => Kind::FullSeparator,
                        (true, false) => Kind::ContSeparator,
                        (false, false) => Kind::Separator,
                    };
                    let p = self.new_piece(kind, run, f, run.size, 0.0);
                    self.atom(p, "");
                }
                _ => {}
            }
            let units = inl.units() as u32;
            for i in first..self.pieces.len() {
                self.pieces[i].src = Some(Unit(at));
            }
            at += units;
        }
        self.flush_text(&mut pend, &mut pend_runs, &mut pend_units)?;
        self.restart_after_break(para, space, list_end);
        // Compat 15: table-cell paragraphs, and paragraphs of 4000 characters or more with the mark, fit their regions
        // as compat 12.
        let long = para.inlines.iter().map(|i| i.units()).sum::<usize>() + 1 >= 4000;
        self.fit_text(space.stale_fit && !space.in_cell && !long, space.first_line, space.unfitted);
        self.space_rules(space);
        Ok(())
    }

    // List label
    fn list_label(&mut self, para: &Paragraph, space: &ShapeSpace) -> Result<(), Yield> {
        if let Some(l) = &para.list {
            let start = self.pieces.len();
            let mut unkerned = (*l.run).clone();
            unkerned.kern = 0.0;
            match l.picture {
                // A picture bullet: its image, as tall as the text.
                Some(image) => {
                    let size = l.run.size;
                    let mut p = self.new_piece(Kind::Object, &l.run, None, size, 0.0);
                    (p.width, p.ascent, p.descent) = (size, size * 0.8, 0.0);
                    p.object = Some(Object::Picture(crate::docx::Picture {
                        w: size,
                        h: size * 0.8,
                        image: Some(image),
                        alt: Rc::from(""),
                        lock_aspect: true,
                        effect: [0.0; 4],
                        shape: None,
                        text: None,
                        markup: None,
                        origin: crate::docx::Origin::NONE,
                    }));
                    self.atom(p, "\u{FFFC}");
                }
                None => self.text(&l.text, &Rc::new(unkerned))?,
            }
            for p in &mut self.pieces[start..] {
                p.kind = Kind::ListNumber;
                p.break_after = false;
            }
            // A legacy level: the number moved in by its alignment, then a fixed gap to the text (no tab stop, any
            // suffix).
            if let Some((legacy_space, indent)) = l.legacy {
                let lu = |pt: f64| Lu::round_half_up(pt).0 as i64;
                let num_w = lu(self.pieces[start..].iter().map(|p| p.width).sum());
                let width = lu((-para.para_style_in(space.view).ind_first).max(indent));
                let (w, gap) = ((width - num_w).max(0), lu(legacy_space));
                let r = (w - gap).max(0);
                let (shift, gap) = match l.jc {
                    ListJc::Center if w >> 1 >= gap => (w >> 1, w >> 1),
                    ListJc::Center | ListJc::Right => (r, gap),
                    _ => (0, gap.max(w)),
                };
                let at = |b: &Self, w: i64| {
                    let mut p = b.new_piece(Kind::ListNumber, &l.run, None, l.run.size, 0.0);
                    p.width = Lu(w as i32).to_pt();
                    p
                };
                let lead = at(self, shift);
                self.atom(lead, "");
                let lead = self.pieces.pop().expect("just pushed");
                self.pieces.insert(start, lead);
                let gap = at(self, gap);
                self.atom(gap, "");
            }
            match l.suff {
                _ if l.legacy.is_some() => {}
                ListSuffix::Space => {
                    let s = self.pieces.len();
                    self.text(" ", &l.run)?;
                    for i in s..self.pieces.len() {
                        let size = self.styles[self.pieces[i].style as usize].size;
                        let p = &mut self.pieces[i];
                        p.break_after = false;
                        p.width = LIST_SUFFIX_SPACE_EM * size * l.run.scale / 100.0 + l.run.spacing;
                    }
                }
                ListSuffix::Nothing => {}
                ListSuffix::Tab => {
                    let f = self.face(&l.run.ascii, &l.run);
                    let mut t = self.new_piece(Kind::Tab, &l.run, f, l.run.size, 0.0);
                    t.ascent = 0.0;
                    t.descent = 0.0;
                    self.atom(t, "\t");
                }
            }
        }
        Ok(())
    }

    // A legacy check box
    fn check_box(&mut self, size: &Option<f64>, checked: &bool, run: &Run) {
        let e = size.unwrap_or(run.size);
        let face = self.face(&run.ascii, run);
        let height = face
            .as_ref()
            .map_or(Lu::round_half_up(1.14 * e), |f| Lu(Lu::from_font(f.ascent + f.leading, e, f.upem).0 + Lu::from_font(f.descent, e, f.upem).0));
        let mut p = self.new_piece(Kind::Text, run, face, e, 0.0);
        p.width = height.device_px() as f64 * super::units::DEVICE_PX / super::units::LU_PER_PT;
        p.object = Some(Object::CheckBox(e, *checked));
        p.break_after = true;
        if let Some(q) = self.pieces.last_mut().filter(|q| q.kind != Kind::ListNumber) {
            q.break_after = true;
        }
        self.atom(p, "\u{FFFC}");
    }

    // A ruby
    fn ruby_piece(&mut self, r: &Ruby, run: &Run, view: MarkupView) -> Result<(), Yield> {
        let (base, text) = (self.sub(&r.base, view)?, self.sub(&r.text, view)?);
        let wo = [&base, &text].map(|s| s.pieces.iter().map(|q| q.width).sum::<f64>()).into_iter().fold(0.0, f64::max);
        let face = self.face(&run.ascii, run);
        let mut p = self.new_piece(Kind::Text, run, face, run.size, 0.0);
        p.width = wo;
        let top = |s: &ShapedPara, f: fn(&Piece) -> f64| s.pieces.iter().map(f).fold(0.0, f64::max);
        p.ascent = top(&base, |q| q.ascent).max(r.raise + top(&text, |q| q.ascent));
        p.descent = top(&base, |q| q.descent);
        let (base_x, text_x) = (ruby_x(&base, wo, r.align), ruby_x(&text, wo, r.align));
        let shape = RubyShape { base, text, base_x, text_x, raise: r.raise, turned: None, narrow: 0.0, at_least_descent: p.descent };
        p.object = Some(Object::Ruby(Rc::new(shape)));
        self.atom(p, "\u{FFFC}");
        Ok(())
    }

    // A `rightVertical` ruby in horizontal text
    fn turned_ruby_piece(&mut self, r: &Ruby, run: &Run, view: MarkupView) -> Result<(), Yield> {
        let first = r.text.first().map(|(_, f)| f.clone());
        let parts: Vec<(String, Run)> = r
            .text
            .iter()
            .map(|(t, own)| {
                let Some(f) = &first else { return (t.clone(), own.clone()) };
                let mut s = (**own).clone();
                (s.ascii, s.h_ansi, s.bold) = (f.ascii.clone(), f.ascii.clone(), false);
                s.categories[..2].fill(f.categories[0]);
                s.size = r.size.unwrap_or(s.size);
                // ponytail: East Asian characters the first run's font lacks keep their run's East Asian
                // font (Word falls back to a font of its own); a fallback font if it matters.
                let face = self.face(&f.ascii, f);
                if face.is_some_and(|face| t.chars().filter(|&c| is_east_asian(c as u32)).all(|c| face.has_glyph(c))) {
                    (s.east_asia, s.categories[2]) = (f.ascii.clone(), f.categories[0]);
                }
                (t.clone(), Rc::new(s))
            })
            .collect();
        let (base, text) = (self.sub(&r.base, view)?, self.sub(&parts, view)?);
        let face = self.face(&run.ascii, run);
        let mut p = self.new_piece(Kind::Text, run, face, run.size, 0.0);
        let top = |s: &ShapedPara, f: fn(&Piece) -> f64| s.pieces.iter().map(f).fold(0.0, f64::max);
        let narrow = super::units::Lu((run.size * 2.0 * 204.8).round() as i32).to_pt();
        let mut base_x = Vec::with_capacity(base.pieces.len());
        let mut x = 0.0;
        for (i, q) in base.pieces.iter().enumerate() {
            base_x.push(x);
            let st = &base.styles[q.style as usize];
            let scale = st.face.as_ref().map_or(0.0, |f| f.scale(st.size) * st.run.scale / 100.0);
            x += base.glyphs(i).map(|(_, a, _)| (a * scale - narrow).max(0.0)).sum::<f64>();
        }
        let len = text.pieces.iter().map(|q| q.width).sum::<f64>();
        // The annotation's centred ascent and descent, and its glyphs' drop below its reference baseline.
        let (mut up, mut down, mut drop) = (0.0f64, 0.0f64, None);
        for q in text.pieces.iter().filter(|q| q.kind == Kind::Text) {
            let st = &text.styles[q.style as usize];
            let Some(f) = &st.face else { continue };
            let (e, c) = (super::vertical::extra(Some(f), st.size), super::line::align_drop(f, st.size, super::line::Align::Center, true));
            (up, down) = (up.max(q.ascent + e - c), down.max(q.descent + e + c));
            // ponytail: one drop for the whole annotation (its first run's), per-run drops if mixed fonts matter.
            drop.get_or_insert(c);
        }
        p.width = x + up + down + run.spacing;
        p.ascent = top(&base, |q| q.ascent).max(len / 2.0);
        p.descent = top(&base, |q| q.descent).max(len - p.ascent);
        let at_least_descent = top(&base, |q| q.descent).max(len / 2.0);
        let delta = top(&base, |q| q.ascent) - top(&base, |q| q.descent);
        let start = [x + down - drop.unwrap_or(0.0), -(delta + len) / 2.0];
        let text_x = ruby_x(&text, len, 3);
        let shape = RubyShape { base, text, base_x, text_x, raise: 0.0, turned: Some(start), narrow, at_least_descent };
        p.object = Some(Object::Ruby(Rc::new(shape)));
        self.atom(p, "\u{FFFC}");
        Ok(())
    }

    fn restart_after_break(&mut self, para: &Paragraph, space: &ShapeSpace, list_end: usize) {
        // A paragraph whose first content is a page or column break starts again after it: the list number goes
        // with the text that follows.
        if list_end > 0 && continues_after_break(para, space) {
            self.pieces.drain(..list_end);
        } else if list_end > 0
            && let Some(k) = (list_end..self.pieces.len()).find(|&k| self.pieces[k].kind != Kind::Anchor)
            && matches!(self.pieces[k].kind, Kind::PageBreak | Kind::ColumnBreak)
        {
            let mut b = self.pieces.remove(k);
            (b.text, b.glyphs) = ((self.pieces[0].text.0, self.pieces[0].text.0), (self.pieces[0].glyphs.0, self.pieces[0].glyphs.0));
            self.pieces.insert(0, b);
        }
    }

    // Space balancing and compression
    fn space_rules(&mut self, space: &ShapeSpace) {
        let balanced =
            space.balance.as_ref().is_some_and(|dd| dd.is_empty() || self.fonts.face(dd, None, false, false).is_some_and(|f| f.east_asian));
        if balanced {
            self.balance_spaces();
            for s in 0..self.styles.len() {
                let st = &self.styles[s];
                self.styles[s].half_em_spaces = self.face(&st.run.east_asia, &st.run).is_some_and(|f| f.east_asian);
            }
        }
        if space.compress {
            // Compat 15 with the spaces balanced: hyphens and dashes break after as anywhere else.
            // ponytail: keyed on the balancing pass, not on whether the spaces before each hyphen were widened.
            for k in (0..self.pieces.len()).filter(|_| !(balanced && space.balanced_dashes)) {
                let p = &self.pieces[k];
                if p.break_after
                    && matches!(self.text[p.text.0 as usize..].chars().next(), Some('-' | '\u{2013}'))
                    && self.east_asia_face(p.style).is_some()
                {
                    self.pieces[k].break_after = false;
                }
            }
            for s in 0..self.styles.len() {
                // The space shrinks against its own font's average width, not the East Asian font's.
                let own = self.east_asia_face(s as u32).and(self.styles[s].face.clone());
                self.styles[s].squeeze_avg = own.map_or(0.0, |f| f.avg_width);
            }
        }
    }

    /// Each fitted region (consecutive text whose runs have `w:fitText` with one id) made as wide as its first run's
    /// `w:fitText`: wider with character spacing, narrower with a horizontal scale; never broken. `stale`: lines are
    /// broken with the region's first adjustment (compat 15), except on the document's first line, which holds the
    /// first `first_line` pieces; a squeezed region there is treated like any other line. `unfitted`: the regions keep
    /// their natural widths.
    fn fit_text(&mut self, stale: bool, first_line: Option<usize>, unfitted: bool) {
        let fit = |b: &Self, k: usize| {
            let p = &b.pieces[k];
            b.styles[p.style as usize].run.fit_text.filter(|_| matches!(p.kind, Kind::Text | Kind::Space))
        };
        let mut a = 0;
        while a < self.pieces.len() {
            let Some((target, id)) = fit(self, a) else {
                a += 1;
                continue;
            };
            let mut e = a + 1;
            while e < self.pieces.len() && fit(self, e).is_some_and(|(_, i)| i == id) {
                e += 1;
            }
            self.fit_region(a, e, target, stale, first_line.is_some_and(|n| e <= n), unfitted);
            a = e;
        }
    }

    /// Fits pieces `a..e` to `target` points. `stale`: compat 15; `first`: the region is on the document's first line.
    fn fit_region(&mut self, a: usize, e: usize, target: f64, stale: bool, first: bool, unfitted: bool) {
        for k in a..e {
            let p = &mut self.pieces[k];
            p.glued = k > a;
            p.auto_hyphen = false;
            if k + 1 < e {
                p.break_after = false;
            }
        }
        if unfitted {
            return;
        }
        let chars = |b: &Self, k: usize| b.text[b.pieces[k].text.0 as usize..b.pieces[k].text.1 as usize].chars().count();
        // Each piece's natural width: the runs' own character spacing is replaced.
        let natural: Vec<f64> = (a..e)
            .map(|k| (self.pieces[k].width - self.styles[self.pieces[k].style as usize].run.spacing * chars(self, k) as f64) * 4096.0)
            .collect();
        let counts: Vec<usize> = (a..e).map(|k| chars(self, k)).collect();
        let n: usize = counts.iter().sum();
        if n == 0 {
            return;
        }
        // Per character: a piece's advance is its first character's.
        let advances = |scale: f64| -> Vec<f64> {
            (a..e)
                .zip(&natural)
                .zip(&counts)
                .flat_map(|((k, &w), &c)| {
                    let w = if scale == 100.0 { w } else { self.scaled(k, scale).unwrap_or(w * scale / 100.0) };
                    (0..c).map(move |i| if i == 0 { w } else { 0.0 })
                })
                .collect()
        };
        let region = FitRegion { n, advances: &advances, target: ((target * 20.0).round() * 1024.0 / 5.0).trunc() };
        let natural_w: f64 = natural.iter().sum();
        // An expanding region on the document's first line takes that line's state; a squeezed one breaks as on any
        // other line.
        let on_first = region.target > natural_w && first;
        let unadjusted = (100.0, 0.0, 0.0);
        let (printed, broken) = if !stale {
            let s = region.fit(unadjusted);
            (s, s)
        } else {
            let first_step = region.step(unadjusted);
            if on_first {
                let s = region.fit(first_step);
                (s, s)
            } else {
                (region.fit(region.step(first_step)), first_step)
            }
        };
        let pieces = |s: FitState| -> Vec<f64> {
            let mut w = region.parts(s).into_iter();
            counts.iter().map(|&c| w.by_ref().take(c).sum()).collect()
        };
        let (printed, broken) = (pieces(printed), pieces(broken));
        for ((k, w), bw) in (a..e).zip(printed).zip(broken) {
            self.pieces[k].width = w / 4096.0;
            self.pieces[k].break_extra = (bw - w) / 4096.0;
        }
    }

    /// A piece's width in lu at a horizontal scale: each glyph's advance at `round(fu × floor(avg × scale / 100) / avg)`
    /// font units, `avg` the font's average character width.
    fn scaled(&self, k: usize, scale: f64) -> Option<f64> {
        let st = &self.styles[self.pieces[k].style as usize];
        let face = st.face.as_ref()?;
        let avg = (face.avg_width * face.upem).round();
        if avg <= 0.0 {
            return None;
        }
        let q = (avg * scale / 100.0).floor();
        let (g0, g1) = self.pieces[k].glyphs;
        let fu: f64 = (g0 as usize..g1 as usize).map(|g| (self.glyph_advances[g] * q / avg).round()).sum();
        Some(fu * face.scale(st.size) * 4096.0)
    }

    fn east_asia_face(&self, style: u32) -> Option<Rc<Face>> {
        let st = &self.styles[style as usize];
        let named = || self.face(&st.run.east_asia, &st.run).filter(|f| f.east_asian);
        named().or_else(|| if st.run.east_asia_unset { st.face.clone() } else { None })
    }

    fn balance_spaces(&mut self) {
        fn text<'b>(b: &'b Builder, k: usize) -> &'b str {
            &b.text[b.pieces[k].text.0 as usize..b.pieces[k].text.1 as usize]
        }
        let space = |b: &Self, k: usize| matches!(text(b, k), " " | "\u{a0}");
        let east = |b: &Self, k: Option<usize>, before: bool| {
            let Some(k) = k else { return true };
            let t = text(b, k);
            let c = if before { t.chars().last() } else { t.chars().next() };
            let run = &b.styles[b.pieces[k].style as usize].run;
            space(b, k)
                || b.pieces[k].kind == Kind::Text
                    && c.is_some_and(|c| is_east_asian(c as u32) || run.hint_east_asia && shared_with_east_asia(c as u32))
        };
        let n = self.pieces.len();
        for k in 0..n {
            if !space(self, k) || !(east(self, k.checked_sub(1), true) || east(self, (k + 1 < n).then_some(k + 1), false)) {
                continue;
            }
            let st = &self.styles[self.pieces[k].style as usize];
            let named = self.face(&st.run.east_asia, &st.run).is_some_and(|f| f.east_asian);
            let em = if named {
                Some(0.5)
            } else if st.run.east_asia_unset {
                st.face.as_ref().map(|f| f.avg_width)
            } else {
                None
            };
            if let Some(em) = em {
                let p = &mut self.pieces[k];
                p.natural = Some(p.width);
                p.width = em * st.size * st.run.scale / 100.0 + st.run.spacing;
            }
        }
    }

    // Automatic hyphenation
    fn hyphenate(&mut self, h: &super::hyphenate::Hyphenation, caps: bool, right: usize) {
        let mut k = 0;
        while k < self.pieces.len() {
            let (e, at) = word_points(&self.pieces, &self.text, &self.styles, k, h, caps, right);
            for j in at {
                self.pieces[j].auto_hyphen = true;
            }
            k = e.max(k + 1);
        }
    }

    /// Text borders: consecutive runs with equal `w:bdr` share one box ([`boxed`]). Each of its two outer sides
    /// ([`border_side`]) widens its outer piece; the box's runs are as much taller above and below as a side is wide.
    fn border_sides(&mut self) {
        let mut k = 0;
        while k < self.pieces.len() {
            let Some(b) = boxed(&self.pieces, &self.styles, k) else {
                k += 1;
                continue;
            };
            let mut end = k + 1;
            while boxed(&self.pieces, &self.styles, end) == Some(b) {
                end += 1;
            }
            let (t, drawn) = border_side(b);
            for p in &mut self.pieces[k..end] {
                p.ascent += t;
                p.descent += t;
            }
            for i in [k, end - 1] {
                self.pieces[i].width += drawn;
                self.pieces[i].break_extra += t - drawn;
            }
            k = end;
        }
    }

    fn finish(mut self) -> ShapedPara {
        if let Some(o) = self.pending_note.take()
            && let Some(p) = self.pieces.iter_mut().rev().find(|p| p.object.is_none())
        {
            self.objects.push(o);
            p.object = Some((self.objects.len() - 1) as u32);
        }
        let text = |p: &Piece| &self.text[p.text.0 as usize..p.text.1 as usize];
        let n = self.pieces.len();
        let mut a = 0;
        while a < n {
            if text(&self.pieces[a]) != " " {
                a += 1;
                continue;
            }
            let mut b = a;
            while b < n && text(&self.pieces[b]) == " " {
                b += 1;
            }
            let nbsp = |k: usize| self.pieces.get(k).is_some_and(|p| text(p) == "\u{a0}");
            if (a > 0 && nbsp(a - 1)) || nbsp(b) {
                for p in &mut self.pieces[a..b] {
                    p.break_after = false;
                }
            }
            a = b;
        }
        self.border_sides();
        ShapedPara {
            pieces: self.pieces.into_boxed_slice(),
            styles: self.styles.into_boxed_slice(),
            glyph_ids: self.glyph_ids.into_boxed_slice(),
            glyph_advances: self.glyph_advances.into_boxed_slice(),
            glyph_dx: self.glyph_dx.into_boxed_slice(),
            text: self.text.into_boxed_str(),
            objects: self.objects.into_boxed_slice(),
            join: None,
            parts: None,
            em1000: self.em1000,
            rules: self.rules,
            hyphenate: None,
            east_asian_default: false,
            opens: true,
            decimal_lead: false,
        }
    }
}

/// The end of the word whose letters start at `pieces[k]` and the pieces it may break after. A word is letters and
/// apostrophes in one language; optional hyphens and zero-width joiners inside it are skipped.
fn word_points(
    pieces: &[Piece],
    text: &str,
    styles: &[PieceStyle],
    k: usize,
    h: &super::hyphenate::Hyphenation,
    caps: bool,
    right: usize,
) -> (usize, Vec<usize>) {
    const MAX_LETTERS: usize = 65;
    let n = pieces.len();
    let text = |k: usize| {
        let p = &pieces[k];
        if p.kind == Kind::Text { &text[p.text.0 as usize..p.text.1 as usize] } else { "" }
    };
    let letters = |k: usize| {
        let t = text(k);
        !t.is_empty() && t.chars().all(|c| c.is_alphabetic() || c == '\'')
    };
    let skipped = |k: usize| {
        let t = text(k);
        !t.is_empty() && t.chars().all(|c| matches!(c, '\u{ad}' | '\u{200c}' | '\u{200d}'))
    };
    if k >= n || !letters(k) {
        return (k, Vec::new());
    }
    let lang = &styles[pieces[k].style as usize].run.lang;
    let mut e = k;
    let mut word = String::new();
    let mut ends = Vec::new();
    while e < n && (letters(e) || skipped(e)) && styles[pieces[e].style as usize].run.lang == *lang {
        if letters(e) {
            word.push_str(text(e));
            ends.push((word.chars().count(), e));
        }
        e += 1;
    }
    let shouting = caps && !word.chars().any(char::is_lowercase);
    let head: String = word.chars().take(MAX_LETTERS).collect();
    let mut at = Vec::new();
    // A run with no language anywhere takes the default editing language of an en-US installation.
    if let Some(patterns) = h.for_language(if lang.is_empty() { "en-US" } else { lang }).filter(|_| !shouting) {
        for x in patterns.points(&head, right) {
            if let Some(j) = ends.iter().position(|&(c, _)| c == x).filter(|&j| j + 1 < ends.len()) {
                at.push(ends[j].1);
            }
        }
    }
    (e, at)
}

/// A run as its revisions' marks show it in `view`: bold or italic where a shown revision's mark is.
fn marked_run(run: &Run, view: MarkupView, markup: &crate::docx::review::Markup) -> Run {
    use crate::docx::review::TextMark;
    if view != MarkupView::All || run.rev.is_empty() {
        return run.clone();
    }
    let (mut bold, mut italic) = (false, false);
    let marks = [run.rev.ins.as_deref(), run.rev.del.as_deref(), run.rev.fmt.as_deref().map(|f| &*f.mark)];
    for m in marks.into_iter().flatten().filter(|m| markup.show.shows(m)) {
        match markup.style.look(m.kind).mark {
            TextMark::Bold => bold = true,
            TextMark::Italic => italic = true,
            _ => {}
        }
    }
    if (!bold || run.bold) && (!italic || run.italic) {
        return run.clone();
    }
    let mut s = (**run).clone();
    s.bold |= bold;
    s.italic |= italic;
    Rc::new(s)
}

fn shapes_alike(a: &Run, b: &Run) -> bool {
    let RunStyle {
        ascii,
        h_ansi,
        east_asia,
        cs,
        east_asia_unset,
        east_asia_named,
        hint_east_asia,
        size,
        bold,
        italic,
        caps,
        small_caps,
        strike,
        dstrike,
        hidden,
        no_proof,
        underline,
        underline_color,
        underline_color_theme: _,
        emboss,
        imprint,
        outline,
        shadow,
        typography: _,
        effects,
        color,
        color_theme: _,
        font_theme: _,
        highlight,
        shading,
        shd,
        border,
        vert_align,
        position,
        spacing,
        scale,
        kern,
        ligatures,
        figures,
        fit_text,
        em,
        toc,
        lang,
        lang_east_asia,
        style_id,
        direct: _,
        rev: _,
        categories,
    } = &**a;
    Rc::ptr_eq(a, b)
        || (*ascii == b.ascii
            && *h_ansi == b.h_ansi
            && *east_asia == b.east_asia
            && *cs == b.cs
            && *east_asia_unset == b.east_asia_unset
            && *east_asia_named == b.east_asia_named
            && *hint_east_asia == b.hint_east_asia
            && *size == b.size
            && *bold == b.bold
            && *italic == b.italic
            && *caps == b.caps
            && *small_caps == b.small_caps
            && *strike == b.strike
            && *dstrike == b.dstrike
            && *hidden == b.hidden
            && *no_proof == b.no_proof
            && *underline == b.underline
            && *underline_color == b.underline_color
            && *emboss == b.emboss
            && *imprint == b.imprint
            && *outline == b.outline
            && *shadow == b.shadow
            && *effects == b.effects
            && *color == b.color
            && *highlight == b.highlight
            && *shading == b.shading
            && shd.as_ref().and_then(crate::docx::props::Shd::hatch) == b.shd.as_ref().and_then(crate::docx::props::Shd::hatch)
            && *border == b.border
            && *vert_align == b.vert_align
            && *position == b.position
            && *spacing == b.spacing
            && *scale == b.scale
            && *kern == b.kern
            && *ligatures == b.ligatures
            && *figures == b.figures
            && *fit_text == b.fit_text
            && *em == b.em
            && *toc == b.toc
            && *lang == b.lang
            && *lang_east_asia == b.lang_east_asia
            && *style_id == b.style_id
            && *categories == b.categories)
}

// Shape cache
#[derive(Debug)]
pub struct ShapeKey {
    para: Paragraph,
    space: ShapeSpace,
    fonts: u64,
}

pub struct ShapeProbe<'a> {
    pub para: &'a Paragraph,
    pub space: &'a ShapeSpace,
    pub fonts: u64,
}

impl CacheKey for ShapeKey {
    type Probe<'a> = ShapeProbe<'a>;

    fn bucket(p: &ShapeProbe) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = super::cache::KeyHasher::default();
        p.para.id.hash(&mut h);
        p.para.inlines.len().hash(&mut h);
        for i in &p.para.inlines {
            if let Inline::Text(t, _) = i {
                t.hash(&mut h);
            }
        }
        // A header's paragraph is shaped again on each page its field values change on.
        p.space.fields.hash(&mut h);
        p.space.notes.hash(&mut h);
        h.finish()
    }

    /// Text box stories aren't compared: shaping only carries them, and a hit gets the paragraph's
    /// ([`with_stories_of`]).
    fn matches(&self, p: &ShapeProbe) -> bool {
        self.fonts == p.fonts && self.space == *p.space && same_shaping(&self.para, p.para)
    }

    fn from_probe(p: &ShapeProbe) -> ShapeKey {
        ShapeKey { para: p.para.clone(), space: p.space.clone(), fonts: p.fonts }
    }
}

/// [`same_para`] but for the stories of floats and inline shapes.
fn same_shaping(a: &Paragraph, b: &Paragraph) -> bool {
    let inline = |x: &Inline, y: &Inline| match (x, y) {
        (Inline::Float(f, r), Inline::Float(g, s)) => r.layout_eq(s) && f.same_but_story(g),
        (Inline::Picture(f, r), Inline::Picture(g, s)) => r.layout_eq(s) && f.same_but_story(g),
        _ => x == y,
    };
    a.inlines.len() == b.inlines.len() && same_props(a, b) && a.inlines.iter().zip(&b.inlines).all(|(x, y)| inline(x, y))
}

pub fn same_para(a: &Paragraph, b: &Paragraph) -> bool {
    same_props(a, b) && a.inlines == b.inlines
}

/// The identity, style, mark and list label shaping reads.
fn same_props(a: &Paragraph, b: &Paragraph) -> bool {
    let run = |x: &Run, y: &Run| Rc::ptr_eq(x, y) || x.layout_eq(y);
    a.id == b.id
        && (Rc::ptr_eq(&a.style, &b.style) || a.style.layout_eq(&b.style))
        && run(&a.mark, &b.mark)
        && match (&a.list, &b.list) {
            (None, None) => true,
            (Some(x), Some(y)) => {
                x.text == y.text && x.jc == y.jc && x.suff == y.suff && x.picture == y.picture && x.legacy == y.legacy && run(&x.run, &y.run)
            }
            _ => false,
        }
}

pub fn shape(para: &Paragraph, space: &ShapeSpace, fonts: &Fonts, memos: &mut Memos) -> Result<Rc<ShapedPara>, Yield> {
    let probe = ShapeProbe { para, space, fonts: fonts.revision() };
    let bytes = |s: &ShapedPara| s.bytes() + key_bytes(&para.inlines);
    let refresh = |s: &ShapedPara| with_stories_of(s, para, space);
    cached_refreshed(memos, |c| &mut c.shaped, probe, bytes, refresh, |m| shape_uncached(para, space, fonts, m))
}

/// About what a key's copy of `inlines` holds, text box stories included.
fn key_bytes(inlines: &[Inline]) -> usize {
    fn blocks(b: &[Block]) -> usize {
        b.iter()
            .map(|b| match b {
                Block::Para(p) => key_bytes(&p.inlines),
                Block::Table(t) => t.rows.iter().flat_map(|r| &r.cells).map(|c| blocks(&c.blocks)).sum(),
            })
            .sum()
    }
    inlines
        .iter()
        .map(|i| {
            let own = match i {
                Inline::Text(t, _) => t.len(),
                _ => 0,
            };
            std::mem::size_of::<Inline>() + own + i.story().map_or(0, |(_, tb)| blocks(&tb.blocks))
        })
        .sum()
}

/// `shaped` with the text box stories its objects carry as `para` has them; `None` when they are.
fn with_stories_of(shaped: &ShapedPara, para: &Paragraph, space: &ShapeSpace) -> Option<ShapedPara> {
    let stories: Vec<(u64, &TextBox, &Inline)> = para.inlines.iter().filter_map(|i| i.story().map(|(id, tb)| (id, tb, i))).collect();
    let mut next = 0;
    let mut find = |id: u64| {
        let k = stories[next..].iter().position(|s| s.0 == id)? + next;
        next = k + 1;
        Some(stories[k])
    };
    let mut objects: Option<Vec<Object>> = None;
    for (k, o) in shaped.objects.iter().enumerate() {
        let fresh = match o {
            Object::Float(f) if f.text_box.is_some() && !space.float.as_ref().is_some_and(|p| p.id == f.id) => match find(f.id) {
                Some((_, tb, Inline::Float(g, _))) if f.text_box.as_ref() != Some(tb) => Some(Object::Float(Rc::new((**g).clone()))),
                _ => None,
            },
            Object::Picture(pic) => pic.text.as_ref().and_then(|t| match find(t.id) {
                Some((id, tb, _)) if t.text_box != *tb => {
                    Some(Object::Picture(Picture { text: Some(Box::new(InlineText { id, text_box: tb.clone() })), ..pic.clone() }))
                }
                _ => None,
            }),
            _ => None,
        };
        if let Some(fresh) = fresh {
            objects.get_or_insert_with(|| shaped.objects.to_vec())[k] = fresh;
        }
    }
    Some(ShapedPara { objects: objects?.into(), ..shaped.clone() })
}

pub fn shape_uncached(para: &Paragraph, space: &ShapeSpace, fonts: &Fonts, memos: &mut Memos) -> Result<ShapedPara, Yield> {
    let mut b = Builder::new(fonts, space.em1000, space.metric_rules);
    super::job::unit("shaping call", || crate::prof::time("itemize", || b.paragraph(para, space)))?;
    if let Some((h, caps, right)) = &space.hyphenate {
        b.hyphenate(h, *caps, *right);
    }
    memos.meter.unit_done();
    let east_asian_default =
        space.default_east_asia.as_deref().is_some_and(|f| !f.is_empty() && fonts.face(f, None, false, false).is_some_and(|f| f.east_asian));
    let opens = !continues_after_break(para, space);
    let mut stops = para.para_style_in(space.view).tabs.iter().filter(|t| t.kind != crate::docx::props::TabKind::Clear);
    let decimal_lead = space.in_cell && stops.next().is_some_and(|t| t.kind == crate::docx::props::TabKind::Decimal) && stops.next().is_none();
    Ok(ShapedPara {
        join: space.join.clone(),
        parts: space.parts.clone(),
        hyphenate: space.hyphenate.clone(),
        east_asian_default,
        opens,
        decimal_lead,
        ..b.finish()
    })
}

/// Compat 15: the paragraph's first content is a page or column break (empty runs and bookmarks before it don't
/// count) and it ends a section or is in a frame or a cell: the text after the break goes on as continuation lines,
/// with no list number.
fn continues_after_break(para: &Paragraph, space: &ShapeSpace) -> bool {
    let in_frame = !space.frame_breaks && para.para_style_in(space.view).in_frame;
    space.breaks_continue
        && (space.ends_section || space.in_cell || in_frame)
        && para
            .inlines
            .iter()
            .find(|i| {
                !matches!(i, Inline::Foreign(_) | Inline::FieldEdge { .. } | Inline::Range(_)) && !matches!(i, Inline::Text(t, _) if t.is_empty())
            })
            .is_some_and(|i| matches!(i, Inline::Break(BreakKind::Page | BreakKind::Column, _)))
}

/// While hidden text shows, the paragraphs vanished marks joined into `para` ([`crate::docx::ParaStyle::parts`]), with
/// where each starts (as editing keeps them, [`Paragraph::joined_parts`]) and the space between each and the next.
fn shown_parts(para: &Paragraph, text: &TextEnv) -> Option<Parts> {
    use super::paragraph::{gap, space_after, space_before};
    let styles = &para.para_style_in(text.review.view).parts;
    let ends = para.joined_parts();
    if !text.review.show_hidden || styles.len() < 2 || ends.len() + 1 != styles.len() {
        return None;
    }
    let starts = std::iter::once(0).chain(ends.iter().map(|j| j.end));
    let mut prev: Option<&Rc<crate::docx::ParaStyle>> = None;
    let parts = styles.iter().zip(starts).map(|(s, start)| {
        let g = prev.map_or(0.0, |p| gap(text, p, space_after(text, p), s, space_before(text, s)));
        prev = Some(s);
        Part { start, style: s.clone(), gap: g }
    });
    Some(parts.collect())
}

pub fn shape_space(
    para: &Paragraph,
    fields: &FieldValues,
    notes: &HashMap<(NoteKind, i64), String>,
    text: &TextEnv,
    preview: Option<&super::Preview>,
) -> ShapeSpace {
    let mut space = ShapeSpace {
        balance: text.default_east_asia.clone().filter(|_| text.balance_spaces),
        default_east_asia: text.default_east_asia.clone(),
        compress: text.compress_punctuation,
        balanced_dashes: text.compat == crate::docx::Compat::Generic,
        em1000: text.compat == crate::docx::Compat::Legacy && text.word97_line_breaks,
        frame_breaks: text.show_breaks_in_frames,
        stale_fit: text.compat == crate::docx::Compat::Generic,
        breaks_continue: text.compat == crate::docx::Compat::Generic,
        vertical: text.vertical.is_some(),
        metric_rules: MetricRules {
            no_leading: text.no_leading,
            no_raise_lower: text.no_raise_lower,
            whole_point_spacing: text.whole_point_spacing,
            mac_small_caps: text.mac_small_caps,
            wp_line_heights: text.wp_line_heights,
            dash_breaks: text.dash_breaks,
            kern_table_fit: text.compat == crate::docx::Compat::Legacy,
            show_optional_hyphens: text.review.show_optional_hyphens,
        },
        view: text.review.view,
        markup: text.review.markup.clone(),
        show_hidden: text.review.show_hidden,
        parts: shown_parts(para, text),
        hyphenate: text
            .hyphenation
            .as_ref()
            .filter(|_| !para.para_style_in(text.review.view).suppress_auto_hyphens)
            .map(|h| (h.patterns.clone(), h.caps, if text.compat == crate::docx::Compat::Generic { 3 } else { 2 })),
        ..ShapeSpace::default()
    };
    let spans = crate::docx::fields::spans(&para.inlines);
    // The value here of the field at `k` (`kind`): `\p`, where its bookmark is from it.
    let value_at = |k: usize, kind: &FieldKind| {
        let span = crate::docx::fields::span_in(&spans, k);
        let value = match kind {
            // A NOTEREF: its note's number, as the reference shows it.
            FieldKind::NoteRef(_, Some(n)) => notes.get(n).cloned(),
            _ => fields.value(kind, span.map(|s| crate::docx::fields::code_text(&para.inlines, s)).unwrap_or_default().trim()),
        };
        match kind {
            FieldKind::PageRef(name) | FieldKind::NoteRef(name, _)
                if span.is_some_and(|s| crate::docx::fields::has_word(&para.inlines, s, "\\p")) =>
            {
                match (value, fields.page_refs.as_ref().and_then(|m| m.get(name))) {
                    (Some(v), Some(r)) => {
                        let above = r.above(name, para, k, fields.here, fields.para_at.as_deref());
                        Some(r.relative(&v, matches!(kind, FieldKind::PageRef(_)), above, fields.here))
                    }
                    (v, _) => v,
                }
            }
            _ => value,
        }
    };
    for (k, inl) in para.inlines.iter().enumerate() {
        match inl {
            Inline::FieldBegin { kind: Some(kind), .. } => {
                let chapter =
                    fields.chapters.as_ref().and_then(|c| c.get(&ParaId(para.id))).filter(|_| matches!(kind, FieldKind::Page | FieldKind::PgNum));
                let value = match (kind, crate::docx::fields::span_in(&spans, k)) {
                    // An `IF` on the values its nested fields have here (else its cached result).
                    (FieldKind::If, Some(s)) => crate::docx::fields::code_with(&para.inlines, s, &|b| {
                        let (Inline::FieldBegin { kind, value, .. }, Some(s)) = (&para.inlines[b], crate::docx::fields::span_in(&spans, b)) else {
                            return None;
                        };
                        // A field that isn't computed: its cached result.
                        let Some(kind) = kind else { return Some(crate::docx::fields::result_text(&para.inlines, s)) };
                        value_at(b, kind).or_else(|| value.clone())
                    })
                    .and_then(|c| crate::docx::fields::if_field(&crate::docx::fields::words(&c))),
                    _ => value_at(k, kind),
                };
                space.fields.push(value.map(|v| chapter.cloned().unwrap_or_default() + &v))
            }
            Inline::NoteRef { kind, id, .. } => space.notes.push(notes.get(&(*kind, *id)).cloned().unwrap_or_default()),
            Inline::NoteMark(kind, id, _) => {
                let mark = notes.get(&super::node::mark_key(*kind, *id));
                space.notes.push(mark.or_else(|| notes.get(&(*kind, *id))).cloned().unwrap_or_default())
            }
            _ => {}
        }
    }
    if let Some(v) = preview {
        if v.anchor == ParaId(para.id) {
            space.float = Some(Rc::new(v.float.clone()));
        } else if para.inlines.iter().any(|i| matches!(i, Inline::Float(f, _) if f.id == v.float.id)) {
            space.hide = Some(v.float.id);
        }
    }
    space
}

/// A bookmark's page as `PAGEREF` shows it: the page's number in its section's format, after the chapter number in
/// force where the bookmark starts.
#[derive(Clone, Debug, PartialEq)]
pub struct PageRef {
    /// The page's number.
    pub number: i64,
    /// Its section's page number format.
    pub fmt: Option<String>,
    /// The chapter number and separator before it.
    pub chapter: Option<String>,
    /// The page's place in the document (0 the first).
    pub page: usize,
    /// The paragraph the bookmark starts in.
    pub para: ParaId,
}

impl PageRef {
    /// What a `PAGEREF` with code `code` shows for `page`: Word's error when the bookmark isn't laid out.
    pub fn shown(page: Option<&PageRef>, code: &str) -> String {
        let Some(p) = page else { return "Error! Bookmark not defined.".to_string() };
        let n = format_field(&p.number.to_string(), code, p.fmt.as_deref());
        match &p.chapter {
            Some(c) => format!("{c}{n}"),
            None => n,
        }
    }

    /// Whether bookmark `name` (this one) is before a field at inline `k` of paragraph `para`, which is on page `here`
    /// (`order`: paragraphs' pages and places on them, for the pages holding such fields).
    pub fn above(&self, name: &str, para: &Paragraph, k: usize, here: Option<usize>, order: Option<&HashMap<ParaId, (usize, usize)>>) -> bool {
        if self.para == ParaId(para.id) {
            return para.inlines[..k.min(para.inlines.len())]
                .iter()
                .any(|i| i.bookmark().is_some_and(|(b, start)| start && b.eq_ignore_ascii_case(name)));
        }
        match here {
            Some(h) if h != self.page => self.page < h,
            _ => order.and_then(|o| Some(o.get(&self.para)? < o.get(&ParaId(para.id))?)).unwrap_or(false),
        }
    }

    /// What a reference field with `\p` shows: a `PAGEREF` "on page N" when it is on another page than the bookmark,
    /// else "above" or "below"; a `NOTEREF` its note's number then "above" or "below".
    pub fn relative(&self, shown: &str, page_ref: bool, above: bool, here: Option<usize>) -> String {
        let side = if above { "above" } else { "below" };
        match (page_ref, here == Some(self.page)) {
            (true, true) => side.to_string(),
            (true, false) => format!("on page {shown}"),
            (false, _) => format!("{shown} {side}"),
        }
    }
}

// Field values
#[derive(Clone, Default, Debug, PartialEq)]
pub struct FieldValues {
    pub page: Option<String>,
    pub num_pages: Option<String>,
    pub section: Option<String>,
    pub section_pages: Option<String>,
    pub page_refs: Option<Rc<HashMap<String, PageRef>>>,
    pub style_refs: Vec<(String, String)>,
    pub page_fmt: Option<String>,
    /// The chapter number and separator page numbers lead with: the page's (headers and footers), or each
    /// paragraph's (the body).
    pub chapter: Option<String>,
    /// A header's or footer's `w:pgNum` chapter number: its section's.
    pub section_chapter: Option<String>,
    pub chapters: Option<Rc<HashMap<ParaId, String>>>,
    /// The page's place in the document (0 the first).
    pub here: Option<usize>,
    /// The page and place on it of each paragraph on the pages holding reference fields with `\p`.
    pub para_at: Option<Rc<HashMap<ParaId, (usize, usize)>>>,
}

impl FieldValues {
    pub fn value(&self, kind: &FieldKind, code: &str) -> Option<String> {
        match kind {
            FieldKind::Page | FieldKind::PgNum => {
                let chapter = if *kind == FieldKind::PgNum { &self.section_chapter } else { &self.chapter };
                self.page.clone().map(|p| chapter.clone().unwrap_or_default() + &format_field(&p, code, self.page_fmt.as_deref()))
            }
            FieldKind::NumPages => self.num_pages.clone().map(|p| format_field(&p, code, None)),
            FieldKind::SectionPages => self.section_pages.clone().map(|p| format_field(&p, code, None)),
            FieldKind::Section => self.section.clone().map(|p| format_field(&p, code, None)),
            FieldKind::PageRef(name) => self.page_refs.as_ref().map(|m| PageRef::shown(m.get(name), code)),
            FieldKind::StyleRef(_) => self.style_refs.iter().find(|(k, _)| k == code).map(|(_, t)| t.clone()),
            _ => None,
        }
    }
}

pub fn para_id(p: &Paragraph) -> ParaId {
    ParaId(p.id)
}

pub fn shape_run(text: &str, run: &Run, fonts: &Fonts) -> ShapedPara {
    let mut b = Builder::new(fonts, false, MetricRules::default());
    let _ = b.text(text, run);
    b.finish()
}

/// Scale (percent), spacing on every character but the last, the last's spacing (twips).
type FitState = (f64, f64, f64);

fn fit_lu(tw: f64) -> f64 {
    (tw * 1024.0 / 5.0).round()
}

fn fit_tw(lu: f64) -> f64 {
    (lu * 5.0 / 1024.0).trunc()
}

/// `n` characters, their advances (lu) at a scale, and the target (lu).
struct FitRegion<'a> {
    n: usize,
    advances: &'a dyn Fn(f64) -> Vec<f64>,
    target: f64,
}

impl FitRegion<'_> {
    const CLOSE: f64 = 2048.0;

    /// Each character's width (lu), never below zero.
    fn parts(&self, (scale, sp, last): FitState) -> Vec<f64> {
        let (sp, last) = (fit_lu(sp), fit_lu(last));
        let end = self.n - 1;
        (self.advances)(scale).iter().enumerate().map(|(j, w)| (w + if j == end { last } else { sp }).max(0.0)).collect()
    }

    fn width(&self, s: FitState) -> f64 {
        self.parts(s).iter().sum()
    }

    /// Compat 15's single adjustment.
    fn step(&self, x: FitState) -> FitState {
        let (n, t, w) = (self.n as f64, self.target, self.width(x));
        if (t - w).abs() <= Self::CLOSE {
            x
        } else if n == 1.0 || t == 0.0 || w == 0.0 {
            (if t < w { 100.0 } else { x.0 }, 0.0, -fit_tw(w - t))
        } else if t < w {
            ((100.0 * t / w).trunc().max(15.0), 0.0, 0.0)
        } else {
            let a = fit_tw(((t - w) / (n - 1.0)).trunc());
            (x.0, a, a)
        }
    }

    /// The new state and the spread (lu).
    fn spread(&self, x: FitState, base: f64, prev: f64, w: f64, k: f64) -> (FitState, f64) {
        let (n, t) = (self.n as f64, self.target);
        if n < 2.0 || t == 0.0 || base == 0.0 || base == t {
            return (x, 0.0);
        }
        if t < base {
            return (((100.0 * t / base).trunc().max(15.0), 0.0, 0.0), 0.0);
        }
        let s =
            if prev == 0.0 || w == base + k * prev { ((t - base) / (n - 1.0)).trunc() } else { (prev * (t - base) / (w - k * prev - base)).trunc() };
        let a = fit_tw(s);
        ((x.0, a, a), s)
    }

    /// The compat 12 fit procedure from `x`.
    fn fit(&self, x: FitState) -> FitState {
        let t = self.target;
        let w = self.width(x);
        if (t - w).abs() <= Self::CLOSE {
            return x;
        }
        let reset = (if t < w { 100.0 } else { x.0 }, 0.0, 0.0);
        let n0 = self.width(reset);
        let base = |w: f64| if n0 == 0.0 { w } else { n0 };
        let (mut x, mut s) = self.spread(reset, base(n0), 0.0, n0, 1.0);
        let mut w = self.width(x);
        let mut again = 0;
        let corr = loop {
            let corr = fit_tw(s) - fit_tw(w - t);
            if corr.abs() <= 40.0 || again == 2 {
                break corr;
            }
            (x, s) = self.spread(x, base(w), s, w, 1.0);
            w = self.width(x);
            again += 1;
        };
        let before = w;
        x.2 = corr;
        let w = self.width(x);
        if corr == 0.0 && (t - w).abs() > Self::CLOSE || corr != 0.0 && w == before {
            x = self.spread(x, base(w), s, w, 0.0).0;
        }
        x
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::docx::review::{AuthorId, MarkKind, RevisionId, RevisionMark, RunRevisions};
    use crate::layout::cache::LayoutCache;
    use crate::layout::job::Meter;
    use crate::layout::tests::{fonts, plain_doc};

    #[test]
    fn a_rubys_narrower_part_is_spread_by_its_alignment() {
        let Some(doc) = plain_doc(&["one".into()]) else { return };
        let Some(Block::Para(p)) = doc.sections[0].blocks.first() else { unreachable!() };
        let run = p.inlines.iter().find_map(Inline::run).expect("a run").clone();
        let s = shape_run("MWM", &run, &fonts());
        let w: Vec<f64> = s.pieces.iter().map(|p| p.width).collect();
        let e = 10.0;
        let wo = w.iter().sum::<f64>() + e;
        let near = |a: Vec<f64>, b: [f64; 3]| a.iter().zip(b).all(|(x, y)| (x - y).abs() < 1e-9);
        assert!(near(ruby_x(&s, wo, 0), [e / 2.0, e / 2.0 + w[0], e / 2.0 + w[0] + w[1]]));
        assert!(near(ruby_x(&s, wo, 1), [0.0, w[0] + e / 2.0, w[0] + w[1] + e]));
        assert!(near(ruby_x(&s, wo, 2), [e / 6.0, w[0] + e / 2.0, w[0] + w[1] + e * 5.0 / 6.0]));
        assert!(near(ruby_x(&s, wo, 3), [0.0, w[0], w[0] + w[1]]));
        assert!(near(ruby_x(&s, wo, 4), [e, e + w[0], e + w[0] + w[1]]));
    }

    #[test]
    fn an_east_asian_hinted_runs_greek_and_cyrillic_take_its_east_asian_font() {
        let Some(doc) = plain_doc(&["one".into()]) else { return };
        let Some(Block::Para(p)) = doc.sections[0].blocks.first() else { unreachable!() };
        let base = p.inlines.iter().find_map(Inline::run).expect("a run");
        let run = RunStyle { ascii: "A".into(), h_ansi: "H".into(), east_asia: "E".into(), ..(**base).clone() };
        let hinted = RunStyle { hint_east_asia: true, ..run.clone() };
        assert_eq!(['α', 'Б', 'é', 'Ā'].map(|c| family_for(c, &hinted)), ["E", "E", "H", "H"]);
        assert_eq!(family_for('α', &run), "H");
    }

    #[test]
    fn revisions_dont_split_a_stretch() {
        let Some(doc) = plain_doc(&["one".into()]) else { return };
        let Some(Block::Para(p)) = doc.sections[0].blocks.first() else { unreachable!() };
        let mut p = p.clone();
        let base = p.inlines.iter().find_map(Inline::run).expect("a run").clone();
        let mark = Rc::new(RevisionMark { id: RevisionId(1), author: AuthorId(0), date: None, kind: MarkKind::Insert, move_name: None });
        let inserted = Rc::new(RunStyle { rev: RunRevisions { ins: Some(mark), ..Default::default() }, ..(*base).clone() });
        p.inlines = vec![Inline::Text("ab".into(), base.clone()), Inline::Text("cd".into(), inserted), Inline::Text("ef".into(), base)];
        let (fonts, mut cache, mut meter) = (fonts(), LayoutCache::new(), Meter::unlimited());
        let mut memos = Memos { cache: &mut cache, meter: &mut meter };
        crate::prof::take();
        let shaped = shape_uncached(&p, &ShapeSpace::default(), &fonts, &mut memos).expect("unlimited");
        let stretches = crate::prof::take().iter().find(|t| t.0 == "stretch").map_or(0, |t| t.2);
        assert_eq!(stretches, 1);
        let inserted: Vec<bool> = (0..shaped.len()).map(|i| shaped.run(i).rev.ins.is_some()).collect();
        assert_eq!(inserted, [false, false, true, true, false, false]);
    }

    #[test]
    fn a_fitted_region_spreads_then_corrects_its_last_character() {
        // `abcdef` Arial 11 to 2880 tw.
        let advances = |scale: f64| -> Vec<f64> {
            let fu: [i64; 6] = [1139, 1139, 1024, 1139, 1139, 569];
            let q = 904 * scale as i64 / 100;
            fu.iter().map(|&f| ((2 * f * q + 904) / (2 * 904) * 22) as f64).collect()
        };
        let region = FitRegion { n: 6, advances: &advances, target: 589824.0 };
        let first = region.step((100.0, 0.0, 0.0));
        assert_eq!(first, (100.0, 443.0, 443.0));
        assert_eq!(region.step(first), (86.0, 0.0, 0.0));
        assert_eq!(region.fit((86.0, 0.0, 0.0)), (86.0, 462.0, 3.0));
        assert_eq!(region.fit((100.0, 0.0, 0.0)), (100.0, 443.0, 5.0));
    }

    #[test]
    fn a_negative_spacing_wider_than_a_character_clamps_that_character() {
        let advances = |_: f64| vec![20480.0, 1024.0, 20480.0];
        let region = FitRegion { n: 3, advances: &advances, target: 0.0 };
        assert_eq!(region.parts((100.0, -10.0, 0.0)), [18432.0, 0.0, 20480.0]);
        assert_eq!(region.parts((100.0, 0.0, -101.0)), [20480.0, 1024.0, 0.0]);
    }
}
