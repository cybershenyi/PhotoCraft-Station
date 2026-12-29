#!/bin/bash
# Local testing only. Build an independent application without publishing.
set -euo pipefail
cd "$(dirname "$0")/../.."
proj="$PWD"
export PCS_BETA="${PCS_BETA:-1}"
python3 - <<'CHECK_NOTES'
from pathlib import Path
import re
version = Path("STATION_VERSION").read_text().strip()
latest = Path("RELEASE-HISTORY.md").read_text().split("\n## ", 2)[1]
header, _, body = latest.partition("\n")
import os
if os.environ["PCS_BETA"] == "1":
    number = Path("STATION_BETA_NUMBER").read_text().strip()
    if not re.fullmatch(r"[1-9][0-9]*", number) or header.split(" · ")[0] != f"{version} Beta {number}" and f"Beta {number}" not in header.split(" · "):
        raise SystemExit("请核对测试版编号与中文更新日志")
if header.split()[0] != version or not re.search(r"(?m)^- .*?[一-鿿]", body):
    raise SystemExit(f"请先在 RELEASE-HISTORY.md 顶部补齐 {version} 的中文更新日志")
CHECK_NOTES
export CRAFT_I18N_DIR="${CRAFT_I18N_DIR:-$proj/../../开发文档/PhotoCraft Studio/v02/i18n}"
export CRAFT_I18N_REQUIRED=1
test -s "$CRAFT_I18N_DIR/locales/zh-hans/photocraft.tsv" || { echo "缺少简体中文翻译" >&2; exit 1; }
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$proj/target}"
export PC_LAB_DATE="${PC_LAB_DATE:-$(date '+%Y-%m-%d %H:%M')}"
doc="$CARGO_TARGET_DIR/studio-helpers"
mkdir -p "$doc"
swiftc -O tools/pcstudio/recognize.swift -o "$doc/recognize"
swiftc -O tools/pcstudio/proof.swift -o "$doc/proof"
swiftc -O tools/pcstudio/player.swift -o "$doc/player"
cargo build --locked --release -p photocraft --bin photocraft
app="${PC_STUDIO_APP:-$proj/out/PhotoCraft Station.app}"
export app
export PCS_BUNDLE_VERSION="$(cat STATION_VERSION)"
mkdir -p "$app/Contents/"{MacOS,Resources}
cp "$CARGO_TARGET_DIR/release/photocraft" "$app/Contents/MacOS/photocraft"
# Strip only the bundled copy before Developer ID signing.
xcrun strip -u "$app/Contents/MacOS/photocraft"
cp "$doc/recognize" "$app/Contents/MacOS/recognize"
cp "$doc/proof" "$app/Contents/MacOS/proof"
cp "$doc/player" "$app/Contents/MacOS/player"
mkdir -p "$app/Contents/Resources"
# Clear retired components when reusing an older build directory.
rm -rf -- "$app/Contents/Helpers/Pitu.app"
rm -f -- "$app/Contents/Resources/"bigbang-{fields,regions}.json
fields="${PCS_TRAINING_FIELDS:-$doc/bigbang-fields.json}"
if [[ -z "${PCS_TRAINING_FIELDS:-}" ]]; then
  library="${PCS_TRAINING_LIBRARY:-../P图不求人/训练工作区/独立训练库/训练库.json}"
  sync="${PCS_TRAINING_SYNC:-../Patchy Pro/工作区/ps-161101/scripts/sync-bigbang-training.py}"
  python3 "$sync" --source "${PCS_TRAINING_SOURCE:-../P图不求人/pitu-v2/v2}" --library "$library" --output "$fields" --force
fi
install -m 644 "$fields" "$app/Contents/Resources/bigbang-fields.json"
regions="${PCS_FONT_REGIONS:-../P图不求人/pitu-v2/v2/psd-font-training.json}"
if [[ -s "$regions" ]]; then
    python3 tools/pcstudio/pack-font-regions.py "$regions" "$app/Contents/Resources/bigbang-regions.json"
fi
cp tools/pcstudio/focus_radio_player.js "$app/Contents/Resources/"
cp crates/ui-egui/src/dialogs/export_dialog/studio/icons/LICENSE-Patchy LICENSE-APACHE LICENSE-MIT NOTICE assets/app-icon/{studio-fox.icns,LICENSE.txt} "$app/Contents/Resources/"
cp crates/ui-egui/src/dialogs/export_dialog/studio/roles/NOTICE.txt "$app/Contents/Resources/Model-Artwork-Notice.txt"
cp -R licenses "$app/Contents/Resources/"
if [[ "$PCS_BETA" == 1 ]]; then
    swift tools/pcstudio/beta-icon.swift assets/app-icon/studio-fox.png "$doc/station-beta.iconset"
    iconutil -c icns "$doc/station-beta.iconset" -o "$app/Contents/Resources/station-cyan-grid.icns"
else
    cp assets/app-icon/studio-fox.icns "$app/Contents/Resources/station-cyan-grid.icns"
fi
python3 - <<'PY'
import plistlib,os,pathlib
a=pathlib.Path(os.environ["app"])/"Contents"
(a/"Info.plist").write_bytes(plistlib.dumps(dict(CFBundleExecutable="photocraft",CFBundleName="PhotoCraft Station",CFBundleDisplayName="PhotoCraft Station",CFBundleIdentifier="local.photocraft.studio",CFBundlePackageType="APPL",CFBundleIconFile="station-cyan-grid.icns",CFBundleVersion=os.environ.get("PCS_BUILD_NUMBER",os.environ["PCS_BUNDLE_VERSION"]),CFBundleShortVersionString=os.environ["PCS_BUNDLE_VERSION"],NSHighResolutionCapable=True,LSMinimumSystemVersion="15.0")))
PY
identity="${PC_STUDIO_SIGN_IDENTITY:-Developer ID Application: JINGQIU LAN (H958H878D2)}"
codesign --force --options runtime --timestamp --sign "$identity" "$app/Contents/MacOS/proof"
codesign --force --options runtime --timestamp --sign "$identity" "$app/Contents/MacOS/recognize"
codesign --force --options runtime --timestamp --sign "$identity" "$app/Contents/MacOS/player"
codesign --force --options runtime --timestamp --sign "$identity" "$app"
codesign --verify --deep --strict --verbose=2 "$app"
du -sh "$app"
