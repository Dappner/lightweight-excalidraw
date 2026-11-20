//! Freehand-stroke benchmark: draw one stroke of N pointer samples through the API the app uses
//! (`begin_create` / `update_create` / `finish_create`) and time the edit work.
//!
//! `cargo run --release --example stroke_bench [samples...]` (defaults to 2000 and 8000).
//! "held snapshot" also takes a render snapshot per sample and keeps it until the next one, like
//! the render worker, so every edit has to copy the scene.

use std::time::{Duration, Instant};

use excalidraw_edit::{Document, Modifiers, Point, ShapeTool};

fn stroke(samples: usize, hold_snapshot: bool) -> (Duration, Duration) {
    let mut doc = Document::new();
    let m = Modifiers::default();
    let g = doc.begin_create(ShapeTool::Freedraw, Point::new(0.0, 0.0), 1.0, m);
    let mut held = None;
    let mut last_100 = Duration::ZERO;
    let t = Instant::now();
    for i in 1..=samples {
        let a = i as f64 * 0.05;
        let p = Point::new(a.cos() * (10.0 + a), a.sin() * (10.0 + a));
        let s = Instant::now();
        doc.update_create(&g, p, Some(0.5), 1.0, m);
        if hold_snapshot {
            held = Some(doc.snapshot());
        }
        if i + 100 > samples {
            last_100 += s.elapsed();
        }
    }
    drop(held);
    doc.finish_create(g, 1.0, m).expect("stroke kept");
    (t.elapsed(), last_100 / 100)
}

fn main() {
    let args: Vec<usize> = std::env::args().skip(1).filter_map(|a| a.parse().ok()).collect();
    let sizes = if args.is_empty() { vec![2000, 8000] } else { args };
    for &n in &sizes {
        for hold in [false, true] {
            let (total, tail) = stroke(n, hold);
            let label = if hold { "held snapshot" } else { "no snapshot" };
            println!(
                "{n:>6} samples, {label:<13}: total {:8.1} ms, last 100 samples {:7.1} us/sample",
                total.as_secs_f64() * 1e3,
                tail.as_secs_f64() * 1e6
            );
        }
    }
}
