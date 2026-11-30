use super::{Area, bgra, blend, byte, coordinates};
use gpui::{PaintedPath, PathCurve, PathPaint, PathTile};
use tiny_skia::PixmapMut;

#[derive(Default)]
pub(super) struct Paths {
    paints: Vec<PathPaint>,
    curves: Vec<PathCurve>,
    tiles: Vec<PathTile>,
}

impl Paths {
    pub fn draw(&mut self, target: &mut PixmapMut<'_>, paths: &[PaintedPath]) {
        self.paints.clear();
        self.curves.clear();
        self.tiles.clear();
        for path in paths {
            path.append_to(&mut self.paints, &mut self.curves, &mut self.tiles);
        }
        for tile in &self.tiles {
            let paint = &self.paints[tile.paint as usize];
            let Some(color) = paint.color.as_solid() else {
                continue;
            };
            let color = bgra(color);
            let area = Area {
                left: tile.top_left.x,
                top: tile.top_left.y,
                right: tile.bottom_right.x,
                bottom: tile.bottom_right.y,
            }
            .intersect(paint.content_mask.bounds.into());
            let start = tile.curve_start as usize;
            let curves = &self.curves[start..start + tile.curve_count as usize];
            let even_odd = paint.even_odd.as_bool();
            area.pixels(target, |x, y, pixel| {
                blend(pixel, color, byte(coverage(tile, curves, [x, y], even_odd)));
            });
        }
    }
}

// Mirrors GPUI's path tile shader. The ray coverage estimate is adapted from
// SlugPixelShader.hlsl, Copyright (c) 2017 Eric Lengyel, MIT licensed.
fn coverage(tile: &PathTile, curves: &[PathCurve], [x, y]: [f32; 2], even_odd: bool) -> f32 {
    if x < tile.curves_top_left.x
        || x > tile.curves_bottom_right.x
        || y < tile.curves_top_left.y
        || y > tile.curves_bottom_right.y
    {
        return 1.;
    }

    let mut winding = [tile.backdrop as f32; 2];
    let mut weight = [0_f32; 2];
    let [rx, ry] = coordinates(tile.reference);
    for curve in curves {
        let [x0, y0] = coordinates(curve.p0);
        let [x1, y1] = coordinates(curve.p1);
        let min_x = x0.min(x1);
        let max_x = x0.max(x1);
        if min_x >= x + 0.5 {
            break;
        }
        if y0 >= y + 0.5 {
            continue;
        }

        if y0 <= y && y < y1 {
            if max_x <= x - 0.5 {
                winding[0] += curve.sign;
            } else {
                let t = root(curve.a.y, curve.b.y, y0 - y, 1.);
                let distance = x - ((curve.a.x * t + curve.b.x) * t + x0);
                winding[0] += curve.sign * (distance + 0.5).clamp(0., 1.);
                weight[0] = weight[0].max((1. - 2. * distance.abs()).clamp(0., 1.));
            }
        }
        if min_x <= x && x < max_x {
            let direction = if x1 > x0 { 1. } else { -1. };
            if y1 <= y - 0.5 {
                winding[1] -= curve.sign * direction;
            } else {
                let t = root(curve.a.x, curve.b.x, x0 - x, direction);
                let distance = y - ((curve.a.y * t + curve.b.y) * t + y0);
                winding[1] -= curve.sign * direction * (distance + 0.5).clamp(0., 1.);
                weight[1] = weight[1].max((1. - 2. * distance.abs()).clamp(0., 1.));
            }
        }
        for (px, py, step) in [(x0, y0, curve.sign), (x1, y1, -curve.sign)] {
            if px <= rx {
                winding[0] -= step * (i32::from(py <= y) - i32::from(py <= ry)) as f32;
            }
            if py <= ry && px <= x {
                winding[1] += step;
            }
        }
    }
    let ray = (winding[0] * weight[0] + winding[1] * weight[1]).abs();
    let combined = (ray / (weight[0] + weight[1]).max(1. / 65536.))
        .max(winding[0].abs().min(winding[1].abs()));
    if even_odd {
        1. - (1. - (combined * 0.5).fract() * 2.).abs()
    } else {
        combined.clamp(0., 1.)
    }
}

fn root(a: f32, b: f32, c: f32, direction: f32) -> f32 {
    let denominator = b + direction * (b * b - 4. * a * c).max(0.).sqrt();
    if denominator == 0. {
        0.
    } else {
        (-2. * c / denominator).clamp(0., 1.)
    }
}
