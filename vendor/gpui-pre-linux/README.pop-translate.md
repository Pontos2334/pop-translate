# GPUI Linux platform patch for Pop Translate

This is the source of `gpui-pre-linux 0.3.14` (Zed snapshot `f126950`), under
`LICENSE-APACHE`. Pop Translate adds a Wayland renderer that rasterizes the
popup's GPUI scene and presents it through `wl_shm`. The window lifecycle, layout,
text shaping, keyboard, clipboard and input method code remain in GPUI.

The software renderer targets the popup's solid fills, borders, shadows, paths,
text and image sprites. It uses grayscale text antialiasing. The path coverage
implementation follows GPUI's shader, which credits the MIT-licensed Slug shader
in `LICENSE-SLUG`. `POP_TRANSLATE_RENDERER=wgpu` selects the upstream Wayland
renderer. X11 uses the upstream wgpu renderer.

When updating GPUI, check scene primitive formats, BGRA sprite data, ordering,
and Wayland frame and buffer release handling before applying these changes.
