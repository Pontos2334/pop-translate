# Local font-loading patch

Source: crates.io `gpui-pre-wgpu` **0.3.14**, the version already in this
repository's lockfile (Zed snapshot `f126950f9d3b62666f97437ae5d4ccac2272c4db`).
The Apache-2.0 license and published source are retained. Cargo registry files
are not modified; the root `[patch.crates-io]` makes builds reproducible.

Only `src/cosmic_text_system.rs` differs from the published source:

- Cache family **database IDs**, without mapping every font file.
- Run the existing weight/style matcher on metadata, then load the selected
  face. Preserve candidate order, both matcher feature paths, and stable IDs.
- If a primary candidate has no Latin `m`, try the next candidate without
  removing anything from the database used by Unicode fallback.
- Preserve explicit-fallback order and its first-eligible-face policy.
- Clear family metadata on `add_fonts`, as before, and retain loaded-face,
  OpenType-feature and user-fallback cache keys.

The application keeps its system font, full font database, glyph shaping,
rasterization and graphics backend. No font assets are embedded in production.

Regression tests live in `tests/font_loading.rs` in the root project and run
with `cargo test --features ui-tests --test font_loading --locked`. Its tiny
original font fixtures can be regenerated with
`uv run --no-project --with fonttools tests/fixtures/fonts/generate.py`; fonttools is not a
build/runtime dependency. Published upstream unit tests are retained verbatim
but require the original Zed workspace font assets, omitted by that package.

When upgrading GPUI, reassess whether upstream has equivalent lazy resolution;
remove this patch once no longer needed. Do not mix GPUI snapshot versions.
