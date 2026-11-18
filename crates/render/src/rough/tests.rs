//! Compares the port against operation sequences captured from the real Rough.js 4.6.4
//! (`tools/rough-reference`, `pnpm run generate`).

use serde_json::Value;

use super::*;

const REFERENCE: &str = include_str!("../../tests/data/rough_reference.json");

fn num(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

fn options_from(v: &Value) -> Options {
    let mut o = Options::default();
    let get = |k: &str| v.get(k).filter(|x| !x.is_null());
    o.seed = get("seed").map_or(0.0, num);
    o.stroke_width = get("strokeWidth").map_or(1.0, num);
    o.roughness = get("roughness").map_or(1.0, num);
    if let Some(x) = get("fillWeight") {
        o.fill_weight = num(x);
    }
    if let Some(x) = get("hachureGap") {
        o.hachure_gap = num(x);
    }
    if let Some(x) = get("curveFitting") {
        o.curve_fitting = num(x);
    }
    o.preserve_vertices = get("preserveVertices").and_then(Value::as_bool).unwrap_or(false);
    o.disable_multi_stroke = get("disableMultiStroke").and_then(Value::as_bool).unwrap_or(false);
    o.has_fill = get("fill").is_some();
    o.fill_style = match get("fillStyle").and_then(Value::as_str) {
        Some("solid") => FillStyle::Solid,
        Some("zigzag") => FillStyle::Zigzag,
        Some("cross-hatch") => FillStyle::CrossHatch,
        _ => FillStyle::Hachure,
    };
    o
}

fn points_from(v: &Value) -> Vec<Point> {
    v.as_array().unwrap().iter().map(|p| [num(&p[0]), num(&p[1])]).collect()
}

/// Minimal parser for the absolute `M L Q C` path strings used by the cases.
fn parse_path(d: &str) -> Vec<PathSeg> {
    let cleaned = d.replace(',', " ");
    let mut toks = cleaned.split_whitespace().peekable();
    let mut segs = Vec::new();
    while let Some(t) = toks.next() {
        let mut n = |k: usize| -> Vec<f64> { (0..k).map(|_| toks.next().unwrap().parse().unwrap()).collect() };
        match t {
            "M" => {
                let a = n(2);
                segs.push(PathSeg::M(a[0], a[1]));
            }
            "L" => {
                let a = n(2);
                segs.push(PathSeg::L(a[0], a[1]));
            }
            "Q" => {
                let a = n(4);
                segs.push(PathSeg::Q(a[0], a[1], a[2], a[3]));
            }
            "C" => {
                let a = n(6);
                segs.push(PathSeg::C(a[0], a[1], a[2], a[3], a[4], a[5]));
            }
            "Z" => segs.push(PathSeg::Z),
            other => panic!("unsupported path command {other}"),
        }
    }
    segs
}

fn close(a: f64, b: f64) -> bool {
    (a - b).abs() <= 1e-7 * (1.0 + a.abs().max(b.abs()))
}

fn op_data(op: &Op) -> (&'static str, Vec<f64>) {
    match *op {
        Op::Move(x, y) => ("move", vec![x, y]),
        Op::LineTo(x, y) => ("lineTo", vec![x, y]),
        Op::BCurveTo(a, b, c, d, e, f) => ("bcurveTo", vec![a, b, c, d, e, f]),
    }
}

#[test]
fn matches_rough_js_reference_ops() {
    let cases: Vec<Value> = serde_json::from_str(REFERENCE).unwrap();
    assert!(cases.len() > 20);
    let generator = Generator::new();
    for case in &cases {
        let name = case["name"].as_str().unwrap();
        let o = options_from(&case["options"]);
        let args = &case["args"];
        let drawable = match case["call"].as_str().unwrap() {
            "rectangle" => generator.rectangle(num(&args[0]), num(&args[1]), num(&args[2]), num(&args[3]), &o),
            "ellipse" => generator.ellipse(num(&args[0]), num(&args[1]), num(&args[2]), num(&args[3]), &o),
            "circle" => generator.circle(num(&args[0]), num(&args[1]), num(&args[2]), &o),
            "line" => generator.line(num(&args[0]), num(&args[1]), num(&args[2]), num(&args[3]), &o),
            "linearPath" => generator.linear_path(&points_from(&args[0]), &o),
            "polygon" => generator.polygon(&points_from(&args[0]), &o),
            "curve" => generator.curve(&points_from(&args[0]), &o),
            "path" => generator.path(&parse_path(case["d"].as_str().unwrap()), &o),
            other => panic!("unknown call {other}"),
        };
        let expected = case["sets"].as_array().unwrap();
        assert_eq!(drawable.sets.len(), expected.len(), "{name}: set count");
        for (si, (set, exp)) in drawable.sets.iter().zip(expected).enumerate() {
            let kind = match set.kind {
                SetKind::Path => "path",
                SetKind::FillPath => "fillPath",
                SetKind::FillSketch => "fillSketch",
            };
            assert_eq!(kind, exp["type"].as_str().unwrap(), "{name}: set {si} type");
            let exp_ops = exp["ops"].as_array().unwrap();
            assert_eq!(set.ops.len(), exp_ops.len(), "{name}: set {si} op count");
            for (oi, (op, eo)) in set.ops.iter().zip(exp_ops).enumerate() {
                let (op_name, data) = op_data(op);
                assert_eq!(op_name, eo["op"].as_str().unwrap(), "{name}: set {si} op {oi} kind");
                let exp_data: Vec<f64> = eo["data"].as_array().unwrap().iter().map(num).collect();
                assert_eq!(data.len(), exp_data.len(), "{name}: set {si} op {oi} arity");
                for (k, (a, b)) in data.iter().zip(&exp_data).enumerate() {
                    assert!(close(*a, *b), "{name}: set {si} op {oi} data[{k}]: got {a}, expected {b}");
                }
            }
        }
    }
}

#[test]
fn prng_matches_rough_js_sequence() {
    // Math.imul(48271, seed) chain for seed 1234567, as produced by Rough.js' `Random`.
    let mut o = Options { seed: 1234567.0, ..Options::default() };
    let mut state: i32 = 1234567;
    for _ in 0..1000 {
        state = state.wrapping_mul(48271);
        let expected = f64::from(state & 0x7fff_ffff) / 2_147_483_648.0;
        assert_eq!(o.random(), expected);
    }
}
