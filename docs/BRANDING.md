# Wispr Broke identity

Settings uses the original Wispr Broke wordmarks, wallet and voice bars, and Gabarito.
The canonical SVGs and unmodified variable font are in `ui/src/assets/brand/`.

- Cheap Paper: `#EEEDEF`
- Solid Black: `#17130E`
- Duct Tape: `#6E6D70`
- White: `#FFFFFF`

Settings keeps the supplied artwork in both themes. The dark theme uses
`#1B1B1B` for the background and `#212121` for panels and navigation.
Both themes use black, white, and neutral grays for controls and text.
Edit the theme variables in `ui/src/styles.css`. Keep the initial background in
`tauri.conf.json` and `ui/index.html` aligned with the dark theme.

Windows uses `icons/icon.ico` for the executable, Settings window, and tray.
The transparent PNGs in `icons/png/` use the small wallet symbol at 16 through 64 px and the full symbol from 72 through 256 px. A grey outline keeps the wallet visible against light backgrounds. To regenerate all sizes from vector artwork, install the UI dependencies and Playwright Chromium, then run `node scripts/build-icons.mjs --render`. Repack existing PNGs without Chromium with `node scripts/build-icons.mjs`. The SVG favicon adapts to the browser color scheme.

Gabarito is bundled locally. Preserve `third-party/Gabarito-OFL.txt` in binary
packages; no network request is needed to load the font or brand artwork.

## Windows setup

The EXE and MSI share the native dialogs in `scripts/installer-ui.wxi`.
`scripts/installer-art.mjs` renders the original wordmark, wallet and grayscale
voice bars into the setup working directory. Keep copy and buttons as Windows
Installer controls so text scales with the dialog and keyboard navigation works.
