#!/bin/sh
# One command to install the editor.
#   macOS: builds "Lightweight Excalidraw.app" into ~/Applications (see bundle.sh).
#   Linux: installs a release build to ~/.local (or $LIGHTWEIGHT_EXCALIDRAW_PREFIX) with a
#          desktop entry, an icon, and MIME types for .excalidraw and .excalidraw.md.
set -eu
cd "$(dirname "$0")/.."

export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

case "$(uname -s)" in
    Darwin)
        exec scripts/bundle.sh --install
        ;;
    Linux) ;;
    *)
        echo "install: supports macOS and Linux" >&2
        exit 1
        ;;
esac

PREFIX="${LIGHTWEIGHT_EXCALIDRAW_PREFIX:-$HOME/.local}"
case "$PREFIX" in
    *"
"*) echo "install: prefix must not contain newlines" >&2; exit 1 ;;
esac

echo "install: building release (cargo prints progress below)"
cargo build --release --workspace --locked

install -d "$PREFIX/bin" "$PREFIX/share/applications" "$PREFIX/share/mime/packages" \
    "$PREFIX/share/icons/hicolor/scalable/apps" "$PREFIX/share/icons/hicolor/512x512/apps"
PREFIX="$(cd "$PREFIX" && pwd)"
DEST="$PREFIX/bin/lightweight-excalidraw"
install -m 755 "$CARGO_TARGET_DIR/release/lightweight-excalidraw" "$DEST"
install -m 644 assets/icon.svg "$PREFIX/share/icons/hicolor/scalable/apps/lightweight-excalidraw.svg"
install -m 644 assets/icon-512.png "$PREFIX/share/icons/hicolor/512x512/apps/lightweight-excalidraw.png"

NOTICES="$PREFIX/share/doc/lightweight-excalidraw"
install -d "$NOTICES"
install -m 644 LICENSE THIRD_PARTY_NOTICES.md RUST_NOTICES.txt "$NOTICES/"
install -m 644 assets/fonts/LICENSES.md "$NOTICES/FONT_LICENSES.md"

# Obsidian's notes end in .excalidraw.md; the longer glob outweighs plain Markdown's *.md.
cat > "$PREFIX/share/mime/packages/lightweight-excalidraw.xml" <<'MIME'
<?xml version="1.0" encoding="UTF-8"?>
<mime-info xmlns="http://www.freedesktop.org/standards/shared-mime-info">
  <mime-type type="application/vnd.excalidraw+json">
    <comment>Excalidraw drawing</comment>
    <sub-class-of type="application/json"/>
    <glob pattern="*.excalidraw"/>
  </mime-type>
  <mime-type type="application/x-excalidraw-markdown">
    <comment>Obsidian Excalidraw note</comment>
    <sub-class-of type="text/markdown"/>
    <glob pattern="*.excalidraw.md" weight="60"/>
  </mime-type>
</mime-info>
MIME

# Desktop entries unescape strings before parsing Exec's quoted arguments.
# Escape both layers and double literal percent signs (field-code syntax).
EXEC_PATH="$(printf '%s' "$DEST" | sed -e 's/\\/\\\\\\\\/g' -e 's/["`$]/\\\\&/g' -e 's/%/%%/g')"
cat > "$PREFIX/share/applications/lightweight-excalidraw.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Lightweight Excalidraw
GenericName=Excalidraw Editor
Comment=View and edit .excalidraw drawings and Obsidian Excalidraw notes
Exec="$EXEC_PATH" %F
Icon=lightweight-excalidraw
Terminal=false
Categories=Graphics;VectorGraphics;
MimeType=application/vnd.excalidraw+json;application/x-excalidraw-markdown;
StartupWMClass=lightweight-excalidraw
DESKTOP

# Refresh the caches when the tools exist; desktops also do this on their own, later.
if command -v update-mime-database >/dev/null 2>&1; then
    update-mime-database "$PREFIX/share/mime" || true
fi
if command -v update-desktop-database >/dev/null 2>&1; then
    update-desktop-database "$PREFIX/share/applications" || true
fi

echo "install: installed $DEST with a desktop entry and MIME types under $PREFIX/share"
case ":$PATH:" in
    *":$PREFIX/bin:"*) ;;
    *) echo "install: note: $PREFIX/bin is not on your PATH" ;;
esac
