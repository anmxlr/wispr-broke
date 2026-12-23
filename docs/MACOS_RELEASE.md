# Signing Wispr Broke for macOS

The public 0.1.6 downloads predate notarization. The build checks produce
ad hoc test archives. Do not distribute those artifacts to end users.

## One-time setup

Use an Apple Developer team with a Developer ID Application certificate.
Export that certificate **with its private key** from Keychain Access as a
password-protected P12. Create a team API key in App Store Connect with
access to notarization. Download its P8 file and record the key and issuer IDs.

Add the following [repository Actions secrets](https://github.com/anmxlr/wispr-broke/settings/secrets/actions).
Never put the files, passwords or encoded values in source control or logs.

| Secret | Value |
| --- | --- |
| `APPLE_CERTIFICATE_P12_BASE64` | Base64 of the certificate and private key export |
| `APPLE_CERTIFICATE_PASSWORD` | Export password |
| `APPLE_TEAM_ID` | Developer team ID on the certificate |
| `APPLE_API_KEY_BASE64` | Base64 of the team API key P8 file |
| `APPLE_API_KEY_ID` | API key ID |
| `APPLE_API_ISSUER` | App Store Connect issuer UUID |

On a trusted Mac, pipe each file directly into the GitHub CLI from this repo.
Set the remaining values through the link above.

```sh
base64 < DeveloperID.p12 | gh secret set APPLE_CERTIFICATE_P12_BASE64
base64 < AuthKey.p8 | gh secret set APPLE_API_KEY_BASE64
```

## Release

1. Use a new version on main. Run **Native desktop checks** and
   **Additional native architectures** on the same commit. Both verify
   the packaged icon, Settings and bundled workers without release credentials.
2. Run **Stage desktop installers** on that same main commit with the two
   successful run IDs. This is the only workflow that stages Mac downloads.
   It replaces the earlier draft and resume steps in Native desktop checks.
3. The Mac jobs import the P12 into temporary keychains on GitHub-hosted
   runners. Each signs the two workers and the app with hardened runtime,
   retaining microphone access. Apple receives the app archive for notarization.
   The job staples the accepted ticket to the app, checks Gatekeeper and
   rebuilds the ZIP. It then signs, notarizes, staples and checks the DMG.
   Failed verification or missing credentials block staging.
4. Review the draft and its checksums. Download the DMG and ZIP through a
   browser on a clean Mac. Check Finder, launch from Applications, grant
   microphone access and try dictation before publishing manually.

For interrupted uploads, rerun the failed staging job in the same run to
reuse the exact signed artifacts. Re-signing produces different timestamps
and checksums. For rejected submissions, use the submission ID in the job
log with `xcrun notarytool log` and the same team credentials.

Run `bash native/test-sign-macos.sh` to exercise the release gates with
mock tools. This does not validate a certificate or contact Apple.

[Apple notarization guide](https://developer.apple.com/documentation/security/notarizing-macos-software-before-distribution)
