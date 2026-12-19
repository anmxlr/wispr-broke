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
The source PNGs in `icons/png/` cover seven sizes from 16 to 256 px. The 16/24/32/48/64 px PNGs are the
supplied small-size artwork; 128/256 px exports derive from the supplied 1024 px
master. Recreate the container with `node scripts/build-icons.mjs`.
The checked-in browser favicon uses the supplied small dark app icon SVG.

Gabarito is bundled locally. Preserve `third-party/Gabarito-OFL.txt` in binary
packages; no network request is needed to load the font or brand artwork.
