mod paths;

use super::BitmapStore;
use gpui::{
    AtlasTile, BorderStyle, Bounds, Corners, Hsla, Point, PrimitiveBatch, Quad, Rgba, ScaledPixels,
    Scene, Shadow, TransformationMatrix, Underline,
};
use tiny_skia::{Color, FillRule, Mask, Paint, Path, PathBuilder, PixmapMut, Rect, Transform};

#[derive(Default)]
pub(super) struct Rasterizer {
    clip: Option<(Area, Mask)>,
    paths: paths::Paths,
}

impl Rasterizer {
    pub fn draw(
        &mut self,
        pixels: &mut [u8],
        width: u32,
        height: u32,
        scene: &Scene,
        atlas: &BitmapStore,
    ) {
        let Some(mut target) = PixmapMut::from_bytes(pixels, width, height) else {
            return;
        };
        target.fill(Color::TRANSPARENT);
        for batch in scene.batches() {
            match batch {
                PrimitiveBatch::Quads(range) => {
                    for quad in &scene.quads[range] {
                        self.quad(&mut target, quad);
                    }
                }
                PrimitiveBatch::Shadows(range) => {
                    for value in &scene.shadows[range] {
                        shadow(&mut target, value);
                    }
                }
                PrimitiveBatch::Paths(range) => {
                    self.paths.draw(&mut target, &scene.paths[range]);
                }
                PrimitiveBatch::Underlines(range) => {
                    for value in &scene.underlines[range] {
                        underline(&mut target, value);
                    }
                }
                PrimitiveBatch::MonochromeSprites { range, .. } => {
                    for value in &scene.monochrome_sprites[range] {
                        Sprite::mask(
                            value.tile,
                            value.bounds,
                            value.content_mask.bounds,
                            value.transformation,
                            value.color,
                            1,
                        )
                        .draw(&mut target, atlas);
                    }
                }
                PrimitiveBatch::SubpixelSprites { range, .. } => {
                    for value in &scene.subpixel_sprites[range] {
                        Sprite::mask(
                            value.tile,
                            value.bounds,
                            value.content_mask.bounds,
                            value.transformation,
                            value.color,
                            4,
                        )
                        .draw(&mut target, atlas);
                    }
                }
                PrimitiveBatch::PolychromeSprites { range, .. } => {
                    for value in &scene.polychrome_sprites[range] {
                        Sprite {
                            tile: value.tile,
                            bounds: value.bounds.into(),
                            clip: value.content_mask.bounds.into(),
                            transform: TransformationMatrix::default(),
                            kind: SpriteKind::Color {
                                opacity: byte(value.opacity),
                                grayscale: value.grayscale.as_bool(),
                                radii: radii(value.corner_radii),
                            },
                        }
                        .draw(&mut target, atlas);
                    }
                }
                PrimitiveBatch::Surfaces(_) | PrimitiveBatch::NativeViews(_) => {
                    // Native views and video textures are not produced by GPUI on Linux.
                }
            }
        }

        // Wayland ARGB8888 uses native-endian u32 pixels. The rasterizer paints BGRA.
        #[cfg(target_endian = "big")]
        for pixel in pixels.chunks_exact_mut(4) {
            pixel.reverse();
        }
    }

    fn quad(&mut self, target: &mut PixmapMut<'_>, quad: &Quad) {
        let area = Area::from(quad.bounds);
        // GPUI splits rounded quads into a center and edge strips. Use the same
        // whole-pixel clip for the rectangle fill and the rounded path mask.
        let clip = Area::from(quad.content_mask.bounds).snap_to_pixel_centers();
        let visible = area.intersect(clip);
        if visible.rect().is_none() {
            return;
        }
        let corners = radii(quad.corner_radii);
        let rounded = corners.iter().any(|&radius| radius > 0.);
        let background = quad.background.as_solid().filter(|color| color.a > 0.);
        let edges = quad.border_widths;
        let inner = Area {
            left: area.left + edges.left.0,
            top: area.top + edges.top.0,
            right: area.right - edges.right.0,
            bottom: area.bottom - edges.bottom.0,
        };
        let has_border = quad.border_color.a > 0. && inner != area;
        if !has_border && !rounded {
            if let Some(color) = background {
                fill_rect(target, visible, color);
            }
            return;
        }

        if quad.border_style == BorderStyle::Dashed && has_border {
            self.dashed_quad(target, quad, area, clip, corners, background);
            return;
        }

        let Some(outer_path) = rounded_rect(area, corners) else {
            return;
        };
        let mask = self.mask(target, visible, area);
        if let Some(color) = background {
            target.fill_path(
                &outer_path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                mask,
            );
        }
        if has_border {
            let inner_corners = [
                corners[0] - edges.left.0.max(edges.top.0),
                corners[1] - edges.right.0.max(edges.top.0),
                corners[2] - edges.right.0.max(edges.bottom.0),
                corners[3] - edges.left.0.max(edges.bottom.0),
            ];
            let mut outline = PathBuilder::new();
            outline.push_path(&outer_path);
            if let Some(hole) = rounded_rect(inner, inner_corners) {
                outline.push_path(&hole);
            }
            if let Some(path) = outline.finish() {
                target.fill_path(
                    &path,
                    &paint(quad.border_color),
                    FillRule::EvenOdd,
                    Transform::identity(),
                    mask,
                );
            }
        }
    }

    fn dashed_quad(
        &mut self,
        target: &mut PixmapMut<'_>,
        quad: &Quad,
        area: Area,
        clip: Area,
        corners: [f32; 4],
        background: Option<Hsla>,
    ) {
        let Some(path) = rounded_rect(area, corners) else {
            return;
        };
        let mask = self.mask(target, area.intersect(clip), area);
        if let Some(color) = background {
            target.fill_path(
                &path,
                &paint(color),
                FillRule::Winding,
                Transform::identity(),
                mask,
            );
        }
        let mut side = |start: (f32, f32), end: (f32, f32), width: f32| {
            if width <= 0. {
                return;
            }
            let mut line = PathBuilder::new();
            line.move_to(start.0, start.1);
            line.line_to(end.0, end.1);
            if let Some(line) = line.finish() {
                let stroke = tiny_skia::Stroke {
                    width,
                    dash: tiny_skia::StrokeDash::new(vec![width * 2., width], 0.),
                    ..Default::default()
                };
                target.stroke_path(
                    &line,
                    &paint(quad.border_color),
                    &stroke,
                    Transform::identity(),
                    mask,
                );
            }
        };
        let edges = quad.border_widths;
        let top = area.top + edges.top.0 * 0.5;
        let bottom = area.bottom - edges.bottom.0 * 0.5;
        let left = area.left + edges.left.0 * 0.5;
        let right = area.right - edges.right.0 * 0.5;
        side((area.left, top), (area.right, top), edges.top.0);
        side((area.left, bottom), (area.right, bottom), edges.bottom.0);
        side((left, area.top), (left, area.bottom), edges.left.0);
        side((right, area.top), (right, area.bottom), edges.right.0);
    }

    fn mask(&mut self, target: &PixmapMut<'_>, visible: Area, unclipped: Area) -> Option<&Mask> {
        if visible == unclipped {
            return None;
        }
        if self.clip.as_ref().is_none_or(|(area, mask)| {
            *area != visible || mask.width() != target.width() || mask.height() != target.height()
        }) {
            let rect = visible.rect()?;
            let mut mask = Mask::new(target.width(), target.height())?;
            mask.fill_path(
                &PathBuilder::from_rect(rect),
                FillRule::Winding,
                false,
                Transform::identity(),
            );
            self.clip = Some((visible, mask));
        }
        self.clip.as_ref().map(|(_, mask)| mask)
    }
}

#[derive(Clone, Copy, PartialEq)]
struct Area {
    left: f32,
    top: f32,
    right: f32,
    bottom: f32,
}

impl From<Bounds<ScaledPixels>> for Area {
    fn from(bounds: Bounds<ScaledPixels>) -> Self {
        Self {
            left: bounds.origin.x.0,
            top: bounds.origin.y.0,
            right: bounds.origin.x.0 + bounds.size.width.0,
            bottom: bounds.origin.y.0 + bounds.size.height.0,
        }
    }
}

impl Area {
    fn intersect(self, other: Self) -> Self {
        Self {
            left: self.left.max(other.left),
            top: self.top.max(other.top),
            right: self.right.min(other.right),
            bottom: self.bottom.min(other.bottom),
        }
    }

    fn rect(self) -> Option<Rect> {
        Rect::from_ltrb(self.left, self.top, self.right, self.bottom)
    }

    fn width(self) -> f32 {
        self.right - self.left
    }
    fn height(self) -> f32 {
        self.bottom - self.top
    }

    fn snap_to_pixel_centers(self) -> Self {
        let snap = |edge: f32| (edge - 0.5).ceil();
        Self {
            left: snap(self.left),
            top: snap(self.top),
            right: snap(self.right),
            bottom: snap(self.bottom),
        }
    }

    fn pixels(self, target: &mut PixmapMut<'_>, mut paint: impl FnMut(f32, f32, &mut [u8])) {
        let width = target.width() as usize;
        let height = target.height() as usize;
        let visible = self.snap_to_pixel_centers();
        let left = (visible.left as usize).min(width);
        let right = (visible.right as usize).min(width);
        let top = (visible.top as usize).min(height);
        let bottom = (visible.bottom as usize).min(height);
        if left >= right {
            return;
        }
        let bytes = target.data_mut();
        for y in top..bottom {
            let row = y * width;
            for (x, pixel) in bytes[(row + left) * 4..(row + right) * 4]
                .chunks_exact_mut(4)
                .enumerate()
            {
                paint((x + left) as f32 + 0.5, y as f32 + 0.5, pixel);
            }
        }
    }
}

fn radii(corners: Corners<ScaledPixels>) -> [f32; 4] {
    [
        corners.top_left.0,
        corners.top_right.0,
        corners.bottom_right.0,
        corners.bottom_left.0,
    ]
}

fn rounded_rect(area: Area, corners: [f32; 4]) -> Option<Path> {
    let rect = area.rect()?;
    let limit = rect.width().min(rect.height()) * 0.5;
    let [tl, tr, br, bl] = corners.map(|radius| radius.clamp(0., limit));
    if [tl, tr, br, bl] == [0.; 4] {
        return Some(PathBuilder::from_rect(rect));
    }
    let Area {
        left,
        top,
        right,
        bottom,
    } = area;
    const K: f32 = 0.552_284_8;
    let mut path = PathBuilder::new();
    path.move_to(left + tl, top);
    path.line_to(right - tr, top);
    path.cubic_to(
        right - tr + tr * K,
        top,
        right,
        top + tr - tr * K,
        right,
        top + tr,
    );
    path.line_to(right, bottom - br);
    path.cubic_to(
        right,
        bottom - br + br * K,
        right - br + br * K,
        bottom,
        right - br,
        bottom,
    );
    path.line_to(left + bl, bottom);
    path.cubic_to(
        left + bl - bl * K,
        bottom,
        left,
        bottom - bl + bl * K,
        left,
        bottom - bl,
    );
    path.line_to(left, top + tl);
    path.cubic_to(
        left,
        top + tl - tl * K,
        left + tl - tl * K,
        top,
        left + tl,
        top,
    );
    path.close();
    path.finish()
}

fn paint(color: Hsla) -> Paint<'static> {
    let Rgba { r, g, b, a } = color.into();
    let mut paint = Paint::default();
    // tiny-skia blends RGB channels independently; swap R/B to draw into Wayland pixels.
    paint.set_color_rgba8(byte(b), byte(g), byte(r), byte(a));
    paint
}

fn fill_rect(target: &mut PixmapMut<'_>, area: Area, color: Hsla) {
    if let Some(rect) = area.rect() {
        target.fill_rect(rect, &paint(color), Transform::identity(), None);
    }
}

fn byte(value: f32) -> u8 {
    (value * 255.).round() as u8
}

fn bgra(color: Hsla) -> [u8; 4] {
    let Rgba { r, g, b, a } = color.into();
    [byte(b), byte(g), byte(r), byte(a)]
}

fn scale(left: u8, right: u8) -> u8 {
    ((left as u16 * right as u16 + 127) / 255) as u8
}

fn blend(pixel: &mut [u8], color: [u8; 4], coverage: u8) {
    let alpha = scale(color[3], coverage);
    if alpha == 0 {
        return;
    }
    let inverse = 255 - alpha;
    for i in 0..3 {
        pixel[i] = scale(color[i], alpha) + scale(pixel[i], inverse);
    }
    pixel[3] = alpha + scale(pixel[3], inverse);
}

fn distance(x: f32, y: f32, area: Area, corners: [f32; 4]) -> f32 {
    let half_width = area.width() * 0.5;
    let half_height = area.height() * 0.5;
    let dx = x - area.left - half_width;
    let dy = y - area.top - half_height;
    let corner = match (dx >= 0., dy >= 0.) {
        (false, false) => corners[0],
        (true, false) => corners[1],
        (true, true) => corners[2],
        (false, true) => corners[3],
    }
    .clamp(0., half_width.min(half_height).max(0.));
    let x = dx.abs() - half_width + corner;
    let y = dy.abs() - half_height + corner;
    x.max(0.).hypot(y.max(0.)) + x.max(y).min(0.) - corner
}

fn shadow(target: &mut PixmapMut<'_>, shadow: &Shadow) {
    let color = bgra(shadow.color);
    if color[3] == 0 {
        return;
    }
    let bounds = shadow.bounds.into();
    let shape = shadow.shape_bounds.into();
    let corners = radii(shadow.shape_corner_radii);
    let inset = shadow.inset.as_bool();
    let edge = radii(shadow.corner_radii);
    Area::from(shadow.content_mask.bounds)
        .intersect(bounds)
        .pixels(target, |x, y, pixel| {
            let from_shape = distance(x, y, shape, corners);
            let blur = shadow.blur_radius.0;
            let alpha = if blur > 0. {
                let t = (0.5 - from_shape / (blur * 2.)).clamp(0., 1.);
                t * t * (3. - 2. * t)
            } else {
                (0.5 - from_shape).clamp(0., 1.)
            };
            let alpha = if inset {
                (1. - alpha) * (0.5 - distance(x, y, bounds, edge)).clamp(0., 1.)
            } else {
                alpha
            };
            blend(pixel, color, byte(alpha));
        });
}

fn underline(target: &mut PixmapMut<'_>, underline: &Underline) {
    let bounds = Area::from(underline.bounds);
    let visible = bounds.intersect(underline.content_mask.bounds.into());
    if !underline.wavy.as_bool() {
        fill_rect(target, visible, underline.color);
        return;
    }
    let color = bgra(underline.color);
    let amplitude = underline.thickness.0 * 0.8;
    let middle = bounds.top + bounds.height() / 2.;
    let frequency = std::f32::consts::TAU * underline.thickness.0 / bounds.height().powi(2);
    visible.pixels(target, |x, y, pixel| {
        let angle = (x - bounds.left) * frequency;
        let offset = (y - middle - angle.sin() * amplitude).abs();
        let alpha = 0.5 + underline.thickness.0 * 0.5 - offset;
        blend(pixel, color, byte(alpha.clamp(0., 1.)));
    });
}

enum SpriteKind {
    Mask {
        color: [u8; 4],
        channels: usize,
    },
    Color {
        opacity: u8,
        grayscale: bool,
        radii: [f32; 4],
    },
}

struct Sprite {
    tile: AtlasTile,
    bounds: Area,
    clip: Area,
    transform: TransformationMatrix,
    kind: SpriteKind,
}

impl Sprite {
    fn mask(
        tile: AtlasTile,
        bounds: Bounds<ScaledPixels>,
        clip: Bounds<ScaledPixels>,
        transform: TransformationMatrix,
        color: Hsla,
        channels: usize,
    ) -> Self {
        Self {
            tile,
            bounds: bounds.into(),
            clip: clip.into(),
            transform,
            kind: SpriteKind::Mask {
                color: bgra(color),
                channels,
            },
        }
    }

    fn draw(&self, target: &mut PixmapMut<'_>, atlas: &BitmapStore) {
        let Some(bitmap) = atlas.pixels.get(&self.tile.tile_id.0) else {
            return;
        };
        let size = self.tile.bounds.size;
        let width = size.width.0 as usize;
        let height = size.height.0 as usize;
        let bounds = self.bounds;
        if bounds.width() <= 0. || bounds.height() <= 0. {
            return;
        }
        let [first, second] = self.transform.rotation_scale;
        let [tx, ty] = self.transform.translation;
        let transform = Transform::from_row(first[0], second[0], first[1], second[1], tx, ty);
        let Some(inverse) = transform.invert() else {
            return;
        };
        let mut corners = [
            tiny_skia::Point::from_xy(bounds.left, bounds.top),
            tiny_skia::Point::from_xy(bounds.right, bounds.top),
            tiny_skia::Point::from_xy(bounds.right, bounds.bottom),
            tiny_skia::Point::from_xy(bounds.left, bounds.bottom),
        ];
        transform.map_points(&mut corners);
        let visible = Area {
            left: corners.iter().map(|p| p.x).fold(f32::INFINITY, f32::min),
            top: corners.iter().map(|p| p.y).fold(f32::INFINITY, f32::min),
            right: corners
                .iter()
                .map(|p| p.x)
                .fold(f32::NEG_INFINITY, f32::max),
            bottom: corners
                .iter()
                .map(|p| p.y)
                .fold(f32::NEG_INFINITY, f32::max),
        }
        .intersect(self.clip);
        visible.pixels(target, |x, y, pixel| {
            let mut p = tiny_skia::Point::from_xy(x, y);
            inverse.map_point(&mut p);
            let u = (p.x - bounds.left) / bounds.width() * width as f32;
            let v = (p.y - bounds.top) / bounds.height() * height as f32;
            if u < 0. || v < 0. || u >= width as f32 || v >= height as f32 {
                return;
            }
            let index = v as usize * width + u as usize;
            match self.kind {
                SpriteKind::Mask { color, channels } => {
                    let coverage = if channels == 1 {
                        bitmap[index]
                    } else {
                        bitmap[index * 4 + 1]
                    };
                    blend(pixel, color, coverage);
                }
                SpriteKind::Color {
                    opacity,
                    grayscale,
                    radii,
                } => {
                    let mut color: [u8; 4] = bitmap[index * 4..][..4].try_into().unwrap();
                    if grayscale {
                        let luma =
                            (29 * color[0] as u16 + 150 * color[1] as u16 + 77 * color[2] as u16)
                                >> 8;
                        color[..3].fill(luma as u8);
                    }
                    let coverage = if radii == [0.; 4] {
                        255
                    } else {
                        byte((0.5 - distance(p.x, p.y, bounds, radii)).clamp(0., 1.))
                    };
                    blend(pixel, color, scale(opacity, coverage));
                }
            }
        });
    }
}

fn coordinates(point: Point<f32>) -> [f32; 2] {
    [point.x, point.y]
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ContentMask, point, rgb};
    use tiny_skia::Pixmap;

    #[test]
    fn split_rounded_quad_matches_unsplit_fill() {
        let mask = |left, top, right, bottom| ContentMask {
            bounds: Bounds::from_corners(
                point(ScaledPixels(left), ScaledPixels(top)),
                point(ScaledPixels(right), ScaledPixels(bottom)),
            ),
        };
        let content_mask = mask(0., 0., 60., 32.);
        let quad = Quad {
            bounds: content_mask.bounds,
            content_mask,
            background: rgb(0x59328a).into(),
            corner_radii: Corners::all(ScaledPixels(8.)),
            ..Default::default()
        };
        let mut rasterizer = Rasterizer::default();
        let mut unsplit = Pixmap::new(60, 32).unwrap();
        rasterizer.quad(&mut unsplit.as_mut(), &quad);

        let mut split = Pixmap::new(60, 32).unwrap();
        rasterizer.quad(
            &mut split.as_mut(),
            &Quad {
                content_mask: mask(7.25, 2.75, 52.75, 29.25),
                corner_radii: Corners::default(),
                ..quad
            },
        );
        for content_mask in [
            mask(0., 0., 60., 2.75),
            mask(0., 29.25, 60., 32.),
            mask(0., 2.75, 7.25, 29.25),
            mask(52.75, 2.75, 60., 29.25),
        ] {
            rasterizer.quad(
                &mut split.as_mut(),
                &Quad {
                    content_mask,
                    ..quad
                },
            );
        }

        assert!(
            split.data() == unsplit.data(),
            "split fill changed pixel coverage"
        );
    }
}
