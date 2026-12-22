#!/bin/sh
# Builds "Lightweight Excalidraw.app" into target/release/ (macOS only).
# Pass --install to also copy it into ~/Applications and register it with Launch Services.
set -eu
cd "$(dirname "$0")/.."

if [ "$(uname -s)" != "Darwin" ]; then
    echo "bundle.sh: builds a macOS app bundle; run scripts/install.sh on Linux" >&2
    exit 1
fi

NAME="Lightweight Excalidraw"
BUNDLE_ID="com.dappner.lightweight-excalidraw"
EXECUTABLE="lightweight-excalidraw"
# The type identifier for .excalidraw files. Declared (exported) below so Finder knows the extension.
UTI="com.dappner.lightweight-excalidraw.excalidraw"
VERSION=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
LSREGISTER=/System/Library/Frameworks/CoreServices.framework/Frameworks/LaunchServices.framework/Support/lsregister
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"

echo "bundle: building release $VERSION (cargo prints progress below)"
cargo build --release --workspace --locked

# Cross builds (CARGO_BUILD_TARGET, as scripts/release-macos.sh sets) land in a directory per target.
RELEASE="$CARGO_TARGET_DIR/${CARGO_BUILD_TARGET:+$CARGO_BUILD_TARGET/}release"
APP="$RELEASE/$NAME.app"
rm -rf "$APP"
mkdir -p "$APP/Contents/MacOS" "$APP/Contents/Resources"
cp "$RELEASE/$EXECUTABLE" "$APP/Contents/MacOS/"
cp assets/AppIcon.icns "$APP/Contents/Resources/"
# The licenses travel with the app: a downloaded copy has no checkout to look them up in.
cp LICENSE THIRD_PARTY_NOTICES.md RUST_NOTICES.txt "$APP/Contents/Resources/"
cp assets/fonts/LICENSES.md "$APP/Contents/Resources/FONT_LICENSES.md"

# LSEnvironment: LaunchServices starts the app with MallocSpaceEfficient=1 already set, so
# it needs no relaunch (see app/src/memory.rs).
# LSHandlerRank "Alternate" lists the app under "Open With" without taking over as the
# default app for these files; pick it as the default in Finder's Get Info if you want that.
# Obsidian's .excalidraw.md notes are plain Markdown files to the system (the extension is
# just "md"), so the second document type is Markdown, and the app shows up in "Open With"
# for every Markdown file; it says so if the file isn't a drawing.
cat > "$APP/Contents/Info.plist" <<EOF
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleName</key><string>$NAME</string>
    <key>CFBundleDisplayName</key><string>$NAME</string>
    <key>CFBundleIdentifier</key><string>$BUNDLE_ID</string>
    <key>CFBundleExecutable</key><string>$EXECUTABLE</string>
    <key>CFBundlePackageType</key><string>APPL</string>
    <key>CFBundleIconFile</key><string>AppIcon</string>
    <key>CFBundleShortVersionString</key><string>$VERSION</string>
    <key>CFBundleVersion</key><string>$VERSION</string>
    <key>LSMinimumSystemVersion</key><string>11.0</string>
    <key>LSApplicationCategoryType</key><string>public.app-category.graphics-design</string>
    <key>NSHighResolutionCapable</key><true/>
    <key>NSSupportsAutomaticGraphicsSwitching</key><true/>
    <key>LSEnvironment</key>
    <dict>
        <key>MallocSpaceEfficient</key><string>1</string>
    </dict>
    <key>UTExportedTypeDeclarations</key>
    <array>
        <dict>
            <key>UTTypeIdentifier</key><string>$UTI</string>
            <key>UTTypeDescription</key><string>Excalidraw Drawing</string>
            <key>UTTypeConformsTo</key><array><string>public.json</string></array>
            <key>UTTypeTagSpecification</key>
            <dict>
                <key>public.filename-extension</key><array><string>excalidraw</string></array>
                <key>public.mime-type</key><array><string>application/vnd.excalidraw+json</string></array>
            </dict>
        </dict>
    </array>
    <key>CFBundleDocumentTypes</key>
    <array>
        <dict>
            <key>CFBundleTypeName</key><string>Excalidraw Drawing</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>LSItemContentTypes</key><array><string>$UTI</string></array>
        </dict>
        <dict>
            <key>CFBundleTypeName</key><string>Obsidian Excalidraw Note</string>
            <key>CFBundleTypeRole</key><string>Editor</string>
            <key>LSHandlerRank</key><string>Alternate</string>
            <key>CFBundleTypeExtensions</key><array><string>md</string></array>
            <key>LSItemContentTypes</key><array><string>net.daringfireball.markdown</string></array>
        </dict>
    </array>
</dict>
</plist>
EOF

plutil -lint "$APP/Contents/Info.plist"
codesign --force --sign - "$APP"

if [ "${1:-}" = "--install" ]; then
    rm -rf "$HOME/Applications/$NAME.app"
    mkdir -p "$HOME/Applications"
    ditto "$APP" "$HOME/Applications/$NAME.app"
    # Keep only the installed copy registered, so "Open With" lists the app once.
    "$LSREGISTER" -u "$APP" 2>/dev/null || true  # fails (-10814) when it was never registered
    APP="$HOME/Applications/$NAME.app"
fi

# Release builds (LWX_REGISTER=0) are signed copies-to-be: keep them out of Launch Services.
if [ "${LWX_REGISTER:-1}" = 1 ]; then
    "$LSREGISTER" -f "$APP"
fi
echo "Built $APP"
