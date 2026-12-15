#!/bin/bash
# Local testing only. Build an independent application without publishing.
set -euo pipefail
cd "$(dirname "$0")/../.."
proj="$PWD"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$proj/target}"
export PC_LAB_DATE="${PC_LAB_DATE:-$(date '+%Y-%m-%d %H:%M')}"
doc="$CARGO_TARGET_DIR/studio-helpers"
mkdir -p "$doc"
swiftc -O tools/pcstudio/recognize.swift -o "$doc/recognize"
swiftc -O tools/pcstudio/ambience.swift -o "$doc/ambience"
cargo build --locked --release -p photocraft --bin photocraft
app="$proj/out/PhotoCraft Studio.app"
export app
mkdir -p "$app/Contents/"{MacOS,Resources}
cp "$CARGO_TARGET_DIR/release/photocraft" "$app/Contents/MacOS/photocraft"
cp "$doc/recognize" "$app/Contents/MacOS/recognize"
cp "$doc/ambience" "$app/Contents/MacOS/ambience"
cp crates/ui-egui/src/dialogs/export_dialog/studio/icons/LICENSE-Patchy LICENSE-APACHE LICENSE-MIT NOTICE assets/app-icon/{photocraft-nightly.icns,LICENSE.txt} "$app/Contents/Resources/"
cp -R licenses "$app/Contents/Resources/"
python3 - <<'PY'
import plistlib,os,pathlib
a=pathlib.Path(os.environ["app"])/"Contents"
(a/"Info.plist").write_bytes(plistlib.dumps(dict(CFBundleExecutable="photocraft",CFBundleName="PhotoCraft Studio",CFBundleDisplayName="PhotoCraft Studio",CFBundleIdentifier="local.photocraft.studio",CFBundlePackageType="APPL",CFBundleIconFile="photocraft-nightly.icns",CFBundleVersion="1",CFBundleShortVersionString="0.24.6",NSHighResolutionCapable=True,LSMinimumSystemVersion="15.0",LSEnvironment={"PHOTOCRAFT_CONFIG_DIR":str(pathlib.Path.home()/"Library/Application Support/PhotoCraft Studio")})))
PY
codesign --force -s - "$app/Contents/MacOS/recognize"
codesign --force -s - "$app/Contents/MacOS/ambience"
codesign --force -s - "$app"
codesign --verify --deep --strict --verbose=2 "$app"
du -sh "$app"
