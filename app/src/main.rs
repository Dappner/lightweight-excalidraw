fn main() {
    // The viewer window is built in sprint 1 (see AGENTS.md).
    let path = std::env::args().nth(1).expect("usage: lightweight-excalidraw <file.excalidraw>");
    let scene = excalidraw_render::load(path.as_ref()).expect("load");
    println!("{} elements", scene.elements.len());
}
