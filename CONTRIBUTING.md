# Contributing

Start with a small drawing that demonstrates the behavior you want to change.
For new editor interactions, describe what happens in Excalidraw with the same input.
Check [the project guide](AGENTS.md) for the crate layout and conventions.

## Build and test

Use stable Rust 1.90 or later. On macOS, install Xcode Command Line Tools.
On Ubuntu, install `build-essential pkg-config libxkbcommon-dev libwayland-dev`.
The Linux editor also needs a working Vulkan driver. The CLI works headlessly.

```sh
cargo build --workspace --locked
cargo run --bin lightweight-excalidraw -- tests/fixtures/synthetic/diagram.excalidraw
```

The editor autosaves in place. Copy fixtures to `out/` before editing them.

Run the same checks as CI before submitting a pull request.

```sh
cargo fmt --check
cargo clippy --workspace --locked --all-targets -- -D warnings
cargo test --workspace --locked
```

The tests compare rendered fixtures with committed reference images. For visual changes,
inspect the side-by-side images from `scripts/compare.sh --strict` (requires Node and pnpm).
See [reference tooling](tools/reference/README.md) for regenerating fixtures.
Explain any tolerance changes. For editor changes, include the steps you tried and what
you saw in the saved file. The [verification recipes](.claude/skills/verify-lightweight-excalidraw/SKILL.md)
cover the CLI and Linux desktop.

## Dependencies

When Cargo.lock changes, regenerate the Rust notices with cargo-about 0.9.3 and Python 3.
Review changed licenses, copyright lines and any bundled assets before committing.

```sh
mkdir -p out
cargo about generate --workspace --locked --fail --format json -o out/licenses.json
python3 scripts/notices.py < out/licenses.json | sed 's/[[:blank:]]*$//' > RUST_NOTICES.txt
```

Keep examples synthetic or remove private content, including embedded images and links.
Report security issues [privately](SECURITY.md).
