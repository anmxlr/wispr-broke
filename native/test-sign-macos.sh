#!/usr/bin/env bash
# Exercise release gates without any system signing tools or real credentials.
set -euo pipefail
script="$(cd "$(dirname "$0")" && pwd)/sign-macos.sh"
scratch=$(mktemp -d)
trap 'rm -rf -- "$scratch"' EXIT
cd "$scratch"
export APPLE_CERTIFICATE_P12_BASE64=fake APPLE_CERTIFICATE_PASSWORD=fake
export APPLE_TEAM_ID=TEST APPLE_API_KEY_BASE64=fake APPLE_API_KEY_ID=fake APPLE_API_ISSUER=fake
security() {
  case $1 in
    list-keychains) echo '  "/tmp/mock.keychain-db"' ;;
    find-identity) echo '1) 0123456789ABCDEF0123456789ABCDEF01234567 "Developer ID Application: Test (TEST)"' ;;
    delete-keychain) echo cleanup >> calls ;;
  esac
}
base64() { cat; }
codesign() { echo "sign $*" >> calls; }
ditto() { touch "${!#}"; }
hdiutil() { touch "${!#}"; }
ln() { :; }
spctl() { echo "assess $*" >> calls; [[ $scenario != blocked ]]; }
jq() { grep -q '"Accepted"' "${!#}"; }
xcrun() {
  echo "$*" >> calls
  if [[ $1 == notarytool ]]; then
    if [[ $scenario == reject-app || ( $scenario == reject-dmg && $3 == *.dmg ) ]]; then
      echo '{"status":"Invalid"}'
    else
      echo '{"status":"Accepted"}'
    fi
  fi
}
for scenario in missing reject-app blocked reject-dmg success; do
  mkdir "$scenario"
  cd "$scenario"
  : > calls
  set +e
  (
    trap - EXIT
    if [[ $scenario == missing ]]; then unset APPLE_TEAM_ID; fi
    source "$script" test.zip test.dmg
  ) >log 2>&1
  result=$?
  set -e
  if [[ $scenario == missing ]]; then
    [[ $result != 0 && ! -s calls ]]
  else
    grep -q '^cleanup$' calls
    if [[ $scenario == success ]]; then
      [[ $result == 0 && -f test.zip && -f test.dmg ]]
      [[ $(grep -c '^stapler validate' calls) == 2 ]]
      [[ $(grep -c '^assess' calls) == 2 ]]
    else
      [[ $result != 0 ]]
      if [[ $scenario == reject-dmg ]]; then
        [[ -f test.zip && -f test.dmg ]]
        ! grep -q 'stapler staple test.dmg' calls || exit 1
      else
        [[ ! -f test.zip && ! -f test.dmg ]]
      fi
    fi
  fi
  echo "Passed $scenario"
  cd ..
done
