#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
mkdir -p out
if [[ $(uname) == Darwin ]]; then
  app="out/Wispr Broke.app"
  bin="$app/Contents/MacOS"
  resources="$app/Contents/Resources"
  mkdir -p "$bin" "$resources"
  version=$(awk -F'"' '/^version = /{print $2; exit}' native/Cargo.toml)
  version=${version%%-*}
  cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<plist version="1.0"><dict>
<key>CFBundleIdentifier</key><string>com.wisprbroke.desktop</string>
<key>CFBundleExecutable</key><string>wispr-broke</string>
<key>CFBundleName</key><string>Wispr Broke</string>
<key>CFBundlePackageType</key><string>APPL</string>
<key>CFBundleVersion</key><string>$version</string>
<key>CFBundleShortVersionString</key><string>$version</string>
<key>NSMicrophoneUsageDescription</key><string>Record speech for offline dictation.</string>
</dict></plist>
PLIST
else
  bin="out/wispr-broke"
  resources="$bin"
  mkdir -p "$bin"
fi
cp native/target/release/wispr-broke engine/target/release/wispr-broke-stt-worker "$bin/"
cp LICENSE THIRD_PARTY_NOTICES.md native/README.md "$resources/"
mkdir -p "$resources/engine" "$resources/third-party"
cp -R engine/licenses engine/LICENSE-HANDY "$resources/engine/"
cp third-party/Whisper-Apache-2.0.txt third-party/LFM-Open-License.txt "$resources/third-party/"
python3 - "$resources" <<'PY'
import json, hashlib, pathlib, sys, subprocess
m=json.load(open("models/default.json"))
dest=pathlib.Path(sys.argv[1])/"model.gguf"
subprocess.run(["curl","-fLsS","--retry","3",m["url"],"-o",dest],check=True)
if dest.stat().st_size != m["size"] or hashlib.sha256(dest.read_bytes()).hexdigest()!=m["sha256"]:
    sys.exit("Unexpected speech model hash")
PY
if [[ $(uname) == Darwin ]]; then
  codesign --force --sign - "$bin/wispr-broke-stt-worker"
  codesign --force --sign - "$app"
  codesign --verify --deep --strict "$app"
  "$bin/wispr-broke" --smoke-test
  ditto -c -k --keepParent "$app" wispr-broke-macos-arm64.zip
else
  "$bin/wispr-broke" --smoke-test
  tar czf wispr-broke-linux-x64.tar.gz -C out wispr-broke
fi
