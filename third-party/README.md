# Dependency notice fallbacks

These files restore notices omitted from a small number of published dependency
archives. They do not replace those packages' licenses or change their terms.
`licenses/provenance.json` records source URLs and SHA-256 hashes, checked by the
release notice exporter.

Crate revisions come from each archive's `.cargo_vcs_info.json`. The selectors
fallback is Mozilla's official MPL 2.0 text; the exact crate source is linked in the
generated inventory. The npm package react-remove-scroll-bar 2.3.8 advertises a
gitHead that is unavailable in its upstream GitHub repository; its MIT notice is
captured from the pinned upstream revision listed in provenance.json.

Review fallback notices when upgrading these package versions. New missing notices
cause the exporter to fail. Model weights and their terms are handled separately
in [docs/LICENSING.md](../docs/LICENSING.md).
