# resvg 0.47.0 with one correction

A copy of [resvg](https://github.com/linebender/resvg) 0.47.0, the version that Typst 0.15 uses to draw SVG images on the page, under its own licenses (Apache-2.0 or MIT, in this folder). The command line program is left out.

One change, in `src/render.rs`: the size limit of a layer follows the layer. Without it, a drawing whose colours are large rectangles cut to shape by several nested clips and masks, as heraldry programs write them, loses its foreground.

Newer versions of resvg have the correction: when Typst moves to one of them, delete this folder and the `[patch.crates-io]` section of `Cargo.toml`. The test `nested_clips_and_masks_are_drawn` in `tests/layout.rs` tells whether it is still needed.
