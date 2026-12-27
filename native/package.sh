#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
case "$(uname -m)" in
  arm64|aarch64) arch=arm64 ;;
  x86_64) arch=x64 ;;
  *) exit 1 ;;
esac
mkdir -p out
if [[ $(uname) == Darwin ]]; then
  app="out/Wispr Broke.app"
  bin="$app/Contents/MacOS"
  resources="$app/Contents/Resources"
  mkdir -p "$bin" "$resources"
  iconset=out/WisprBroke.iconset
  mkdir -p "$iconset"
  for size in 16 32 128 256 512; do
    cp "icons/png/app-icon-dark-$size.png" "$iconset/icon_${size}x${size}.png"
    cp "icons/png/app-icon-dark-$((size * 2)).png" "$iconset/icon_${size}x${size}@2x.png"
  done
  iconutil -c icns "$iconset" -o "$resources/WisprBroke.icns"
  test -s "$resources/WisprBroke.icns"
  version=$(awk -F'"' '/^version = /{print $2; exit}' native/Cargo.toml)
  version=${version%%-*}
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.wisprbroke.desktop</string>
<key>CFBundleExecutable</key><string>wispr-broke</string>
<key>CFBundleName</key><string>Wispr Broke</string>
<key>CFBundleIconFile</key><string>WisprBroke.icns</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSMicrophoneUsageDescription</key><string>Record speech for offline dictation.</string>
</dict></plist>
PLIST
  plutil -lint "$app/Contents/Info.plist"
else
  bin="out/wispr-broke"
  resources="$bin"
  mkdir -p "$bin"
fi
cp native/target/release/wispr-broke engine/target/release/wispr-broke-stt-worker "$bin/"
cp native/target/cleanup/wispr-cleanup "$bin/"
cp native/target/llama/LICENSE "$resources/llama.cpp-LICENSE.txt"
cp LICENSE THIRD_PARTY_NOTICES.md native/README.md "$resources/"
mkdir -p "$resources/engine" "$resources/third-party"
cp -R engine/licenses engine/LICENSE-HANDY "$resources/engine/"
cp third-party/Whisper-Apache-2.0.txt third-party/LFM-Open-License.txt "$resources/third-party/"
if find "$resources" -iname '*.gguf' -print -quit | grep -q .; then
  echo "Unexpected weights in the release directory" >&2
  exit 1
fi
# Keep the offline engine test fixtures outside the packaged application.
export WISPR_SMOKE_MODELS
WISPR_SMOKE_MODELS=$(mktemp -d)
trap 'rm -f "$WISPR_SMOKE_MODELS/model.gguf" "$WISPR_SMOKE_MODELS/cleanup.gguf"; rmdir "$WISPR_SMOKE_MODELS"' EXIT
python3 - "$WISPR_SMOKE_MODELS" <<'PY'
import json, hashlib, pathlib, sys, subprocess
m=json.load(open("models/default.json"))
dest=pathlib.Path(sys.argv[1])/"model.gguf"
subprocess.run(["curl","-fLsS","--retry","3",m["url"],"-o",dest],check=True)
if dest.stat().st_size != m["size"] or hashlib.sha256(dest.read_bytes()).hexdigest()!=m["sha256"]:
    sys.exit("Unexpected speech model hash")
cleanup=next(m for m in json.load(open("models/cleanup-catalog.json"))["models"] if m["id"]=="lfm2.5-230m-cleanup")
file=next(f for f in cleanup["files"] if f["quant"]=="Q8_0")
dest=dest.with_name("cleanup.gguf")
subprocess.run(["curl","-fLsS","--retry","3",file["url"],"-o",dest],check=True)
if dest.stat().st_size != file["size"] or hashlib.sha256(dest.read_bytes()).hexdigest()!=file["sha256"]:
    sys.exit("Unexpected cleanup model hash")
PY
if [[ $(uname) == Darwin ]]; then
  codesign --force --sign - "$bin/wispr-broke-stt-worker"
  codesign --force --sign - "$bin/wispr-cleanup"
  codesign --force --sign - --options runtime --entitlements native/macos.plist "$app"
  codesign --verify --deep --strict "$app"
  icon=$(plutil -extract CFBundleIconFile raw "$app/Contents/Info.plist")
  iconutil -c iconset "$resources/$icon" -o out/Verified.iconset
  test -s out/Verified.iconset/icon_512x512@2x.png
  "$bin/wispr-broke" --check-settings
  "$bin/wispr-broke" --smoke-test "$@"
  ditto -c -k --keepParent "$app" wispr-broke-macos-${arch}.zip
else
  "$bin/wispr-broke" --smoke-test "$@"
  tar czf wispr-broke-linux-${arch}.tar.gz -C out wispr-broke
fi
