//! Rune's native Vulkan backend accepts precompiled SPIR-V for custom pipelines.
fn main() {
    println!("cargo:rerun-if-changed=src/canvas.wgsl");
    let source = include_str!("src/canvas.wgsl");
    let module = naga::front::wgsl::parse_str(source).unwrap_or_else(|e| panic!("{}", e.emit_to_string(source)));
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::empty())
        .validate(&module)
        .unwrap();
    // Rune sets a negative Vulkan viewport height, so Naga must not invert Y again.
    let options = naga::back::spv::Options {
        lang_version: (1, 3),
        flags: naga::back::spv::WriterFlags::FORCE_POINT_SIZE,
        ..Default::default()
    };
    let words = naga::back::spv::write_vec(&module, &info, &options, None).unwrap();
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    std::fs::write(out.join("canvas.spv"), words.into_iter().flat_map(u32::to_le_bytes).collect::<Vec<_>>()).unwrap();
}
