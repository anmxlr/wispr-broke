#!/usr/bin/env bash
# Only run on an ephemeral macOS runner with trusted, smoke-tested archives.
set -euo pipefail
: "${APPLE_CERTIFICATE_P12_BASE64:?Missing Developer ID Application certificate}"
: "${APPLE_CERTIFICATE_PASSWORD:?Missing P12 password}"
: "${APPLE_TEAM_ID:?Missing Developer Team ID}"
: "${APPLE_API_KEY_ID:?Missing App Store Connect key ID}"
: "${APPLE_API_ISSUER:?Missing App Store Connect issuer ID}"
: "${APPLE_API_KEY_BASE64:?Missing App Store Connect team API private key}"

archive=$1
dmg=$2
app="image/Wispr Broke.app"
umask 077
work=$(mktemp -d)
keychain="$work/signing.keychain-db"
original=()
while IFS= read -r path; do
  original+=("$path")
done < <(security list-keychains -d user | sed -E 's/^[[:space:]]*"//;s/"$//')
cleanup() {
  security list-keychains -d user -s "${original[@]}" || true
  security delete-keychain "$keychain" || true
  rm -rf -- "$work"
}
trap cleanup EXIT
password=$(openssl rand -hex 32)
security create-keychain -p "$password" "$keychain"
security set-keychain-settings -lut 7200 "$keychain"
security unlock-keychain -p "$password" "$keychain"
security list-keychains -d user -s "$keychain" "${original[@]}"
printf '%s' "$APPLE_CERTIFICATE_P12_BASE64" | base64 -D > "$work/signing.p12"
printf '%s' "$APPLE_API_KEY_BASE64" | base64 -D > "$work/key.p8"
security import "$work/signing.p12" -k "$keychain" -P "$APPLE_CERTIFICATE_PASSWORD" -T /usr/bin/codesign
unset APPLE_CERTIFICATE_PASSWORD APPLE_CERTIFICATE_P12_BASE64 APPLE_API_KEY_BASE64
security set-key-partition-list -S apple-tool:,apple:,codesign: -s -k "$password" "$keychain" >/dev/null
identity=$(security find-identity -v -p codesigning "$keychain" |
  awk -v team="($APPLE_TEAM_ID)" '/"Developer ID Application: / && index($0,team) {print $2}')
[[ $identity =~ ^[0-9A-Fa-f]{40}$ ]] || { echo "Expected one valid Developer ID Application identity for this team." >&2; exit 1; }

notarize() {
  local upload=$1 target=$2
  xcrun notarytool submit "$upload" --key "$work/key.p8" --key-id "$APPLE_API_KEY_ID" \
    --issuer "$APPLE_API_ISSUER" --wait --timeout 45m --output-format json > "$work/status.json"
  cat "$work/status.json"
  jq -e '.status == "Accepted"' "$work/status.json" >/dev/null
  xcrun stapler staple "$target"
  xcrun stapler validate "$target"
}

sign=(codesign --force --timestamp --sign "$identity" --keychain "$keychain")
for worker in wispr-broke-stt-worker wispr-cleanup; do
  "${sign[@]}" --options runtime "$app/Contents/MacOS/$worker"
done
"${sign[@]}" --options runtime --entitlements native/macos.plist "$app"
codesign --verify --deep --strict "$app"
ditto -c -k --keepParent "$app" "$work/upload.zip"
notarize "$work/upload.zip" "$app"
spctl --assess --type execute --verbose=4 "$app"
ditto -c -k --keepParent "$app" "$work/stapled.zip"
mv -f "$work/stapled.zip" "$archive"

ln -s /Applications image/Applications
hdiutil create -volname "Wispr Broke" -srcfolder image -format UDZO "$dmg"
"${sign[@]}" --identifier com.wisprbroke.desktop.dmg "$dmg"
notarize "$dmg" "$dmg"
codesign --verify --strict "$dmg"
hdiutil verify "$dmg"
spctl --assess --type open --context context:primary-signature --verbose=4 "$dmg"
