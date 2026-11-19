//! A port of the parts of Rough.js 4.6.4 (and its helper packages `points-on-curve`,
//! `points-on-path`, `path-data-parser` and `hachure-fill`) that Excalidraw uses.
//!
//! The goal is bit-for-bit identical operation sequences for the same `seed` and options, so the
//! hand-drawn wobble matches excalidraw.com. Everything is `f64` and the arithmetic keeps the
//! JavaScript evaluation order. The seeded PRNG is Rough.js' (`Math.imul(48271, seed)`), which is
//! why the `roughr` crate (a `rand::StdRng` based port) is not used: it cannot reproduce Excalidraw's
//! wobble.

mod fill;
mod generator;
mod hachure;
mod path;
mod points;
mod renderer;

pub use generator::{Drawable, Generator, Shape};
pub use path::PathSeg;
pub use points::{points_on_bezier_curves, simplify};

use std::sync::{
    Arc,
    atomic::{AtomicI32, Ordering},
};

pub type Point = [f64; 2];

/// One drawing operation, in Rough.js terms (`move`, `lineTo`, `bcurveTo`).
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Move(f64, f64),
    LineTo(f64, f64),
    BCurveTo(f64, f64, f64, f64, f64, f64),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SetKind {
    /// Stroked outline.
    Path,
    /// Filled shape (solid fill).
    FillPath,
    /// Stroked with the fill colour and `fillWeight` (hachure, cross-hatch, zigzag).
    FillSketch,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OpSet {
    pub kind: SetKind,
    pub ops: Vec<Op>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FillStyle {
    Hachure,
    Solid,
    Zigzag,
    CrossHatch,
}

/// The subset of Rough.js' `Options` that matters here. Colours are not part of it: the shape layer
/// attaches them.
#[derive(Debug, Clone)]
pub struct Options {
    pub max_randomness_offset: f64,
    pub roughness: f64,
    pub bowing: f64,
    pub curve_tightness: f64,
    pub curve_fitting: f64,
    pub curve_step_count: f64,
    pub fill_style: FillStyle,
    /// Negative means "derive from `stroke_width`" like Rough.js.
    pub fill_weight: f64,
    pub hachure_angle: f64,
    /// Negative means "derive from `stroke_width`".
    pub hachure_gap: f64,
    pub seed: f64,
    pub disable_multi_stroke: bool,
    pub disable_multi_stroke_fill: bool,
    pub preserve_vertices: bool,
    pub fill_shape_roughness_gain: f64,
    pub stroke_width: f64,
    pub stroke_line_dash: Option<Vec<f64>>,
    /// `options.fill` is set (and not transparent / "none").
    pub has_fill: bool,
    /// `options.stroke !== 'none'`.
    pub has_stroke: bool,
    /// Rough.js' inward-curling ellipse ends; `false` ends the outline on the ellipse (not in
    /// Rough.js; see [`crate::set_ellipse_hooks`]).
    pub ellipse_hooks: bool,
    /// Lazily created PRNG state, shared between clones made after it was created (exactly as the
    /// JavaScript `randomizer` object reference is shared by `Object.assign` copies).
    randomizer: Option<Arc<AtomicI32>>,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            max_randomness_offset: 2.0,
            roughness: 1.0,
            bowing: 1.0,
            curve_tightness: 0.0,
            curve_fitting: 0.95,
            curve_step_count: 9.0,
            fill_style: FillStyle::Hachure,
            fill_weight: -1.0,
            hachure_angle: -41.0,
            hachure_gap: -1.0,
            seed: 0.0,
            disable_multi_stroke: false,
            disable_multi_stroke_fill: false,
            preserve_vertices: false,
            fill_shape_roughness_gain: 0.8,
            stroke_width: 1.0,
            stroke_line_dash: None,
            has_fill: false,
            has_stroke: true,
            ellipse_hooks: true,
            randomizer: None,
        }
    }
}

impl Options {
    /// Next number of the seeded sequence, like Rough.js' `random(ops)`.
    pub(crate) fn random(&mut self) -> f64 {
        let state = self.randomizer.get_or_insert_with(|| Arc::new(AtomicI32::new(to_int32(self.seed))));
        let seed = state.load(Ordering::Relaxed);
        if seed == 0 {
            // `Math.random()` in Rough.js; seed 0 is not deterministic there. Use a fixed fallback
            // sequence so renders are at least stable.
            return fallback_random();
        }
        let next = seed.wrapping_mul(48271);
        state.store(next, Ordering::Relaxed);
        f64::from(next & 0x7fff_ffff) / 2_147_483_648.0
    }

    /// `o.randomizer?.next()`: only draws a number when the PRNG already exists.
    pub(crate) fn random_if_started(&mut self) -> Option<f64> {
        self.randomizer.is_some().then(|| self.random())
    }

    pub(crate) fn drop_randomizer(&mut self) {
        self.randomizer = None;
    }

    /// `cloneOptionsAlterSeed`: a copy with `seed + 1` and a fresh PRNG.
    pub(crate) fn clone_alter_seed(&self) -> Options {
        let mut o = self.clone();
        o.randomizer = None;
        if self.seed != 0.0 {
            o.seed = self.seed + 1.0;
        }
        o
    }

    /// `fillWeight`, derived from the stroke width when unset.
    pub(crate) fn effective_fill_weight(&self) -> f64 {
        if self.fill_weight < 0.0 { self.stroke_width / 2.0 } else { self.fill_weight }
    }
}

/// ECMAScript `ToInt32` for the seeds found in files.
fn to_int32(v: f64) -> i32 {
    if !v.is_finite() {
        return 0;
    }
    (v.trunc() as i64) as i32
}

fn fallback_random() -> f64 {
    use std::sync::atomic::AtomicU64;
    static STATE: AtomicU64 = AtomicU64::new(0x9E37_79B9_7F4A_7C15);
    let mut x = STATE.load(Ordering::Relaxed);
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    STATE.store(x, Ordering::Relaxed);
    (x >> 11) as f64 / (1u64 << 53) as f64
}

#[cfg(test)]
mod tests;
