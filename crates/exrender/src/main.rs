//! `exrender <in.excalidraw> <out.png|out.svg> [--scale N] [--dark]`
//!
//! `--dark` is Excalidraw's "export with dark mode": the drawing as its dark theme shows it.
use std::{path::PathBuf, process::ExitCode};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut opts = excalidraw_render::ExportOptions::default();
    let mut paths = Vec::new();
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--scale" => opts.scale = it.next().and_then(|s| s.parse().ok()).unwrap_or(1.0),
            "--dark" => opts.theme = excalidraw_render::Theme::Dark,
            _ => paths.push(PathBuf::from(a)),
        }
    }
    let [input, output] = paths.as_slice() else {
        eprintln!("usage: exrender <in.excalidraw> <out.png|out.svg> [--scale N] [--dark]");
        return ExitCode::from(2);
    };
    let scene = match excalidraw_render::load(input) {
        Ok(s) => s,
        Err(e) => {
            eprintln!("exrender: {}: {e}", input.display());
            return ExitCode::FAILURE;
        }
    };
    let result = if output.extension().is_some_and(|e| e == "svg") {
        std::fs::write(output, excalidraw_render::render_to_svg(&scene, &opts)).map_err(|e| e.to_string())
    } else {
        match excalidraw_render::render_to_pixmap(&scene, &opts) {
            Ok(p) => p.save_png(output).map_err(|e| e.to_string()),
            Err(e) => Err(e.to_string()),
        }
    };
    if let Err(e) = result {
        eprintln!("exrender: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}
