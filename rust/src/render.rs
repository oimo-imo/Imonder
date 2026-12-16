//! Small CPU rasterizer: z-buffered flat-shaded polygons + depth-tested lines.
//! It sits behind `render_scene` so a wgpu backend can replace it later.

use crate::camera::Camera;
use crate::edit::{edge_faces, face_front_facing, Selection, SelectMode};
use crate::math::{v3, M4, V3};
use crate::scene::Object;

const BG: [f32; 3] = [30.0, 30.0, 33.0]; // #1E1E21

pub struct Frame<'a> {
    pub w: usize,
    pub h: usize,
    pub rgba: &'a mut [u8],
    depth: Vec<f32>,
    /// Pixels covered by selected characters (outlined afterwards), while `masking`.
    mask: Vec<bool>,
    masking: bool,
}

/// What to draw besides the models, and how to frame the image.
#[derive(Clone, Copy, Debug)]
pub struct RenderOpts {
    pub grid: bool,
    /// Dark outlines on every face edge.
    pub edges: bool,
    /// Transparent background (alpha 0) instead of the dark backdrop.
    pub transparent: bool,
    /// Render only part of the view: (aspect of the full view, rect as fractions of it).
    pub crop: Option<(f32, [f32; 4])>,
    /// Darken the backdrop slightly toward the edges (editing only; images get a flat backdrop).
    pub vignette: bool,
    /// Characters as plain grey figures instead of textured.
    pub mannequin: bool,
}

impl Default for RenderOpts {
    fn default() -> Self {
        RenderOpts { grid: true, edges: true, transparent: false, crop: None, vignette: true, mannequin: false }
    }
}

#[derive(Clone, Copy)]
struct Clip([f32; 4]);

impl<'a> Frame<'a> {
    fn new(w: usize, h: usize, rgba: &'a mut [u8], transparent: bool, vignette: bool) -> Self {
        let mut f = Frame { w, h, rgba, depth: vec![f32::INFINITY; w * h], mask: Vec::new(), masking: false };
        if transparent {
            f.rgba[..w * h * 4].fill(0);
        } else if vignette {
            f.clear();
        } else {
            for px in f.rgba[..w * h * 4].chunks_exact_mut(4) {
                px.copy_from_slice(&[BG[0] as u8, BG[1] as u8, BG[2] as u8, 255]);
            }
        }
        f
    }

    fn clear(&mut self) {
        // Soft vignette so the grid fades out toward the edges.
        let (cx, cy) = (self.w as f32 * 0.5, self.h as f32 * 0.5);
        let inv_r2 = 1.0 / (cx * cx + cy * cy);
        for y in 0..self.h {
            let dy2 = (y as f32 - cy).powi(2);
            let row = &mut self.rgba[y * self.w * 4..(y + 1) * self.w * 4];
            for (x, px) in row.chunks_exact_mut(4).enumerate() {
                let d2 = ((x as f32 - cx).powi(2) + dy2) * inv_r2;
                let k = 1.0 + 0.10 * (1.0 - d2.min(1.0));
                px[0] = (BG[0] * k) as u8;
                px[1] = (BG[1] * k) as u8;
                px[2] = (BG[2] * k) as u8;
                px[3] = 255;
            }
        }
    }

    fn to_screen(&self, c: Clip) -> (f32, f32, f32) {
        let iw = 1.0 / c.0[3];
        (
            (c.0[0] * iw * 0.5 + 0.5) * self.w as f32,
            (1.0 - (c.0[1] * iw * 0.5 + 0.5)) * self.h as f32,
            c.0[2] * iw,
        )
    }

    fn blend(&mut self, x: i32, y: i32, z: f32, col: [f32; 3], alpha: f32, write_depth: bool) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 {
            return;
        }
        let idx = y as usize * self.w + x as usize;
        if z > self.depth[idx] {
            return;
        }
        if write_depth {
            self.depth[idx] = z;
        }
        let i = idx * 4;
        let dst_a = self.rgba[i + 3] as f32 / 255.0;
        if dst_a >= 1.0 {
            for c in 0..3 {
                let dst = self.rgba[i + c] as f32;
                self.rgba[i + c] = (dst + (col[c] - dst) * alpha) as u8;
            }
            return;
        }
        // Over a (partly) transparent background: regular "over" compositing.
        let out_a = alpha + dst_a * (1.0 - alpha);
        if out_a <= 0.0 {
            return;
        }
        for c in 0..3 {
            let dst = self.rgba[i + c] as f32;
            self.rgba[i + c] = ((col[c] * alpha + dst * dst_a * (1.0 - alpha)) / out_a).round().min(255.0) as u8;
        }
        self.rgba[i + 3] = (out_a * 255.0).round() as u8;
    }

    fn triangle(&mut self, a: Clip, b: Clip, c: Clip, col: [f32; 3]) {
        let (ax, ay, az) = self.to_screen(a);
        let (bx, by, bz) = self.to_screen(b);
        let (cx, cy, cz) = self.to_screen(c);
        let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
        if area.abs() < 1e-6 {
            return;
        }
        let minx = ax.min(bx).min(cx).floor().max(0.0) as i32;
        let maxx = ax.max(bx).max(cx).ceil().min(self.w as f32 - 1.0) as i32;
        let miny = ay.min(by).min(cy).floor().max(0.0) as i32;
        let maxy = ay.max(by).max(cy).ceil().min(self.h as f32 - 1.0) as i32;
        let inv = 1.0 / area;
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((bx - px) * (cy - py) - (by - py) * (cx - px)) * inv;
                let w1 = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * az + w1 * bz + w2 * cz;
                self.blend(x, y, z, col, 1.0, true);
            }
        }
    }

    /// Triangle with per-vertex attributes interpolated perspective-correctly; `shade` turns
    /// them into a colour. Depth is tested before shading.
    fn triangle_attr<const N: usize>(&mut self, a: Clip, b: Clip, c: Clip, at: &[[f32; N]; 3], shade: &impl Fn(&[f32; N]) -> [f32; 3]) {
        const EPS: f32 = 0.05;
        if a.0[3] < EPS || b.0[3] < EPS || c.0[3] < EPS {
            return;
        }
        let (ax, ay, az) = self.to_screen(a);
        let (bx, by, bz) = self.to_screen(b);
        let (cx, cy, cz) = self.to_screen(c);
        let area = (bx - ax) * (cy - ay) - (by - ay) * (cx - ax);
        if area.abs() < 1e-6 {
            return;
        }
        let minx = ax.min(bx).min(cx).floor().max(0.0) as i32;
        let maxx = ax.max(bx).max(cx).ceil().min(self.w as f32 - 1.0) as i32;
        let miny = ay.min(by).min(cy).floor().max(0.0) as i32;
        let maxy = ay.max(by).max(cy).ceil().min(self.h as f32 - 1.0) as i32;
        if minx > maxx || miny > maxy {
            return;
        }
        let inv = 1.0 / area;
        let iw = [1.0 / a.0[3], 1.0 / b.0[3], 1.0 / c.0[3]];
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let w0 = ((bx - px) * (cy - py) - (by - py) * (cx - px)) * inv;
                let w1 = ((cx - px) * (ay - py) - (cy - py) * (ax - px)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                    continue;
                }
                let z = w0 * az + w1 * bz + w2 * cz;
                let idx = y as usize * self.w + x as usize;
                if z > self.depth[idx] {
                    continue;
                }
                let (p0, p1, p2) = (w0 * iw[0], w1 * iw[1], w2 * iw[2]);
                let s = 1.0 / (p0 + p1 + p2);
                let mut v = [0.0f32; N];
                for k in 0..N {
                    v[k] = (at[0][k] * p0 + at[1][k] * p1 + at[2][k] * p2) * s;
                }
                let col = shade(&v);
                self.blend(x, y, z, col, 1.0, true);
                if self.masking {
                    self.mask[idx] = true;
                }
            }
        }
    }

    fn line(&mut self, a: Clip, b: Clip, col: [f32; 3], alpha: f32, width: f32, bias: f32) {
        // Clip against the near plane in clip space (w > eps).
        const EPS: f32 = 0.05;
        let (mut a, mut b) = (a, b);
        if a.0[3] < EPS && b.0[3] < EPS {
            return;
        }
        let lerp = |p: Clip, q: Clip, t: f32| {
            let mut r = [0.0; 4];
            for i in 0..4 {
                r[i] = p.0[i] + (q.0[i] - p.0[i]) * t;
            }
            Clip(r)
        };
        if a.0[3] < EPS {
            a = lerp(a, b, (EPS - a.0[3]) / (b.0[3] - a.0[3]));
        } else if b.0[3] < EPS {
            b = lerp(b, a, (EPS - b.0[3]) / (a.0[3] - b.0[3]));
        }
        let (x0, y0, z0) = self.to_screen(a);
        let (x1, y1, z1) = self.to_screen(b);
        let steps = ((x1 - x0).abs().max((y1 - y0).abs()).ceil() as i32).clamp(1, 8000);
        let r = (width * 0.5).max(0.5);
        // Thinner than a pixel: draw one pixel wide but fainter, which reads as thinner.
        let alpha = if width < 1.0 { alpha * width.max(0.0) } else { alpha };
        let ri = r.ceil() as i32;
        for s in 0..=steps {
            let t = s as f32 / steps as f32;
            let (x, y, z) = (x0 + (x1 - x0) * t, y0 + (y1 - y0) * t, z0 + (z1 - z0) * t - bias);
            for oy in -ri..=ri {
                for ox in -ri..=ri {
                    let d = ((ox * ox + oy * oy) as f32).sqrt();
                    if d <= r {
                        let fall = if width <= 1.2 { 1.0 } else { (r + 0.5 - d).clamp(0.0, 1.0) };
                        self.blend(x as i32 + ox, y as i32 + oy, z, col, alpha * fall, false);
                    }
                }
            }
        }
    }

    /// A soft line of `width` pixels around the outside of the masked area.
    fn outline_mask(&mut self, col: [f32; 3], width: f32) {
        if self.mask.is_empty() {
            return;
        }
        let (w, h) = (self.w as i32, self.h as i32);
        let r = width.max(1.0);
        let ri = r.ceil() as i32 + 1;
        let mut cover = vec![0.0f32; self.w * self.h];
        let inside = |m: &[bool], x: i32, y: i32| x >= 0 && y >= 0 && x < w && y < h && m[(y * w + x) as usize];
        for y in 0..h {
            for x in 0..w {
                if !self.mask[(y * w + x) as usize] {
                    continue;
                }
                let border = !inside(&self.mask, x - 1, y) || !inside(&self.mask, x + 1, y) || !inside(&self.mask, x, y - 1) || !inside(&self.mask, x, y + 1);
                if !border {
                    continue;
                }
                for oy in -ri..=ri {
                    for ox in -ri..=ri {
                        let (px, py) = (x + ox, y + oy);
                        if px < 0 || py < 0 || px >= w || py >= h || self.mask[(py * w + px) as usize] {
                            continue;
                        }
                        let d = ((ox * ox + oy * oy) as f32).sqrt();
                        let c = (r + 0.5 - d).clamp(0.0, 1.0);
                        let i = (py * w + px) as usize;
                        cover[i] = cover[i].max(c);
                    }
                }
            }
        }
        for (i, &c) in cover.iter().enumerate() {
            if c > 0.0 {
                self.blend(i as i32 % w, i as i32 / w, f32::MIN, col, c, false);
            }
        }
    }

    /// Filled convex polygon in screen pixels, drawn on top of everything, with soft edges.
    fn polygon_on_top(&mut self, pts: &[(f32, f32)], col: [f32; 3]) {
        if pts.len() < 3 {
            return;
        }
        let area: f32 = (0..pts.len())
            .map(|i| {
                let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                a.0 * b.1 - b.0 * a.1
            })
            .sum();
        let sign = if area < 0.0 { -1.0 } else { 1.0 };
        let minx = pts.iter().map(|p| p.0).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
        let maxx = pts.iter().map(|p| p.0).fold(f32::MIN, f32::max).ceil().min(self.w as f32 - 1.0) as i32;
        let miny = pts.iter().map(|p| p.1).fold(f32::MAX, f32::min).floor().max(0.0) as i32;
        let maxy = pts.iter().map(|p| p.1).fold(f32::MIN, f32::max).ceil().min(self.h as f32 - 1.0) as i32;
        for y in miny..=maxy {
            for x in minx..=maxx {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                // Distance to the nearest edge, positive inside.
                let mut inside = f32::MAX;
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    let (ex, ey) = (b.0 - a.0, b.1 - a.1);
                    let len = (ex * ex + ey * ey).sqrt().max(1e-6);
                    inside = inside.min(sign * (ex * (py - a.1) - ey * (px - a.0)) / len);
                }
                let cover = (inside + 0.5).clamp(0.0, 1.0);
                if cover > 0.0 {
                    self.blend(x, y, f32::MIN, col, cover, false);
                }
            }
        }
    }

    fn dot(&mut self, c: Clip, r: f32, col: [f32; 3], alpha: f32, bias: f32) {
        if c.0[3] < 0.05 {
            return;
        }
        let (x, y, z) = self.to_screen(c);
        let ri = r.ceil() as i32 + 1;
        for oy in -ri..=ri {
            for ox in -ri..=ri {
                let d = ((ox * ox + oy * oy) as f32).sqrt();
                let a = (r + 0.5 - d).clamp(0.0, 1.0) * alpha;
                if a > 0.0 {
                    self.blend(x as i32 + ox, y as i32 + oy, z - bias, col, a, false);
                }
            }
        }
    }
}

fn clip(m: &M4, p: V3) -> Clip {
    Clip(m.apply(p))
}

/// Edit-mode overlay: selection highlight, vertex dots and move handles.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HandleStyle {
    Move,
    Rotate,
    Scale,
}

pub struct EditOverlay<'a> {
    pub sel: &'a Selection,
}

pub struct Scene<'a> {
    pub objects: &'a [Object],
    pub active: usize,
    /// Edit mode: selection highlight and vertex dots on the active object.
    pub edit: Option<EditOverlay<'a>>,
    /// Transform handles: centre, world length, style and the axes they follow.
    pub handles: Option<(V3, f32, HandleStyle, crate::edit::Axes)>,
    /// Outline the selected objects (object mode).
    pub highlight: bool,
    /// Pose mode: the character object whose skeleton to show, and its selected bone.
    pub pose: Option<(usize, Option<usize>)>,
}

/// How much thinner outlines get as the camera pulls back: unchanged up to the default
/// distance (7), then shrinking with the square root of the distance, down to 40%.
pub fn edge_width_factor(distance: f32) -> f32 {
    (7.0 / distance.max(0.01)).sqrt().clamp(0.4, 1.0)
}

const ACCENT: [f32; 3] = [242.0, 163.0, 94.0]; // #F2A35E
const AXIS_COL: [[f32; 3]; 3] = [[229.0, 83.0, 75.0], [123.0, 200.0, 108.0], [91.0, 141.0, 239.0]];

/// Renders into `rgba` (w*h*4, tightly packed). `scale` = device pixel ratio (line widths).
pub fn render_scene(scene: &Scene, cam: &Camera, w: usize, h: usize, scale: f32, rgba: &mut [u8], opts: &RenderOpts) {
    assert!(rgba.len() >= w * h * 4);
    let mut f = Frame::new(w, h, rgba, opts.transparent, opts.vignette);
    let view = cam.view();
    let vp = match opts.crop {
        Some((view_aspect, rect)) => M4::crop(rect).mul(&cam.proj(view_aspect)).mul(&view),
        None => cam.proj(w as f32 / h.max(1) as f32).mul(&view),
    };
    let eye = cam.view_eye();
    // Outlines sit a hair in front of their faces: 0.6% of the viewing distance, so they never
    // poke through an object that is only slightly in front of them.
    let line_bias = cam.depth_bias(cam.distance * 0.006);
    let thin = edge_width_factor(cam.distance);

    // Ground grid (XY plane) + axes.
    if opts.grid {
        let n = 10i32;
        for i in -n..=n {
            if i == 0 {
                continue;
            }
            let a = i as f32;
            let alpha = if i % 5 == 0 { 0.14 } else { 0.07 };
            let g = [255.0, 255.0, 255.0];
            let (p0, p1) = (clip(&vp, v3(a, -n as f32, 0.0)), clip(&vp, v3(a, n as f32, 0.0)));
            f.line(p0, p1, g, alpha, 1.0 * scale.min(1.5), 0.0);
            let (q0, q1) = (clip(&vp, v3(-n as f32, a, 0.0)), clip(&vp, v3(n as f32, a, 0.0)));
            f.line(q0, q1, g, alpha, 1.0 * scale.min(1.5), 0.0);
        }
        let big = n as f32;
        f.line(clip(&vp, v3(-big, 0.0, 0.0)), clip(&vp, v3(big, 0.0, 0.0)), [229.0, 83.0, 75.0], 0.55, 1.5 * scale, 0.0);
        f.line(clip(&vp, v3(0.0, -big, 0.0)), clip(&vp, v3(0.0, big, 0.0)), [123.0, 200.0, 108.0], 0.55, 1.5 * scale, 0.0);
    }

    // Faces: back-face cull, soft headlight + hemisphere shading (clay look).
    let light = eye.sub(cam.target).norm();
    for (oi, obj) in scene.objects.iter().enumerate() {
    if !obj.visible {
        continue;
    }
    if let Some(rig) = &obj.rig {
        // Selected characters get one outline around the whole figure (drawn afterwards).
        f.masking = scene.highlight && obj.selected;
        if f.masking && f.mask.is_empty() {
            f.mask = vec![false; w * h];
        }
        let outline = opts.edges.then_some(([42.0, 42.0, 46.0], 1.4 * scale * thin));
        draw_rig(&mut f, rig, &vp, eye, light, opts.mannequin, outline, line_bias);
        f.masking = false;
        continue;
    }
    let evaluated = obj.evaluated();
    let mesh: &crate::mesh::Mesh = &evaluated;
    let outlined = scene.highlight && obj.selected;
    let is_active = oi == scene.active;
    for (fi, face) in mesh.faces.iter().enumerate() {
        if face.len() < 3 {
            continue;
        }
        let nrm = mesh.face_normal(face);
        let centre = face
            .iter()
            .fold(v3(0.0, 0.0, 0.0), |s, &i| s.add(mesh.verts[i as usize]))
            .scale(1.0 / face.len() as f32);
        if nrm.dot(eye.sub(centre)) <= 0.0 {
            continue;
        }
        let head = nrm.dot(light).max(0.0);
        let sky = nrm.z * 0.5 + 0.5;
        let k = 0.30 + 0.45 * head + 0.25 * sky;
        let base = [148.0, 148.0, 155.0]; // #94949B
        let mut col = [base[0] * k * 1.15, base[1] * k * 1.15, base[2] * k * 1.15].map(|c: f32| c.min(255.0));
        if let (Some(e), true) = (&scene.edit, is_active) {
            if e.sel.mode == SelectMode::Face && e.sel.faces.contains(&fi) {
                for c in 0..3 {
                    col[c] = col[c] * 0.45 + ACCENT[c] * k.min(1.0) * 0.55;
                }
            }
        }
        let c0 = clip(&vp, mesh.verts[face[0] as usize]);
        let mut prev = clip(&vp, mesh.verts[face[1] as usize]);
        for &i in &face[2..] {
            let cur = clip(&vp, mesh.verts[i as usize]);
            tri_clipped(&mut f, c0, prev, cur, col);
            prev = cur;
        }
    }

    // Edges on top (slight depth bias so they sit on the surface).
    for face in &mesh.faces {
        let nrm = mesh.face_normal(face);
        let centre = face
            .iter()
            .fold(v3(0.0, 0.0, 0.0), |s, &i| s.add(mesh.verts[i as usize]))
            .scale(1.0 / face.len() as f32);
        if nrm.dot(eye.sub(centre)) <= 0.0 {
            continue;
        }
        for k in 0..face.len() {
            let a = clip(&vp, mesh.verts[face[k] as usize]);
            let b = clip(&vp, mesh.verts[face[(k + 1) % face.len()] as usize]);
            if outlined {
                // The active object a little bolder than the rest of the selection.
                f.line(a, b, ACCENT, 1.0, if is_active { 2.4 } else { 1.7 } * scale * thin.max(0.6), line_bias * 1.5);
            } else if opts.edges {
                f.line(a, b, [42.0, 42.0, 46.0], 0.9, 1.4 * scale * thin, line_bias);
            }
        }
    }
    }

    f.outline_mask(ACCENT, 2.2 * scale * thin.max(0.6));
    if let Some((oi, bone)) = scene.pose {
        if let Some(rig) = scene.objects.get(oi).and_then(|o| o.rig.as_ref()) {
            draw_skeleton(&mut f, rig, bone, &vp, scale);
        }
    } else if let (Some(e), Some(obj)) = (&scene.edit, scene.objects.get(scene.active)) {
        draw_edit_overlay(&mut f, &obj.mesh, e, &vp, eye, scale, line_bias * 2.0);
    }
    if let Some((centre, len, style, axes)) = scene.handles {
        let c0 = clip(&vp, centre);
        match style {
            HandleStyle::Rotate => {
                for (axis, col) in AXIS_COL.iter().enumerate() {
                    let mut prev = clip(&vp, crate::edit::ring_point(centre, axes[axis], len * 0.9, 0));
                    for i in 1..=crate::edit::RING_SEGMENTS {
                        let cur = clip(&vp, crate::edit::ring_point(centre, axes[axis], len * 0.9, i));
                        f.line(prev, cur, *col, 0.9, 2.6 * scale, 4.0);
                        prev = cur;
                    }
                }
            }
            HandleStyle::Move | HandleStyle::Scale => {
                for (axis, col) in AXIS_COL.iter().enumerate() {
                    let tip = clip(&vp, centre.add(axes[axis].scale(len)));
                    f.line(c0, tip, *col, 0.95, 3.0 * scale, 4.0);
                    // The axis direction on screen; an axis pointing at the camera has none.
                    let head = (c0.0[3] > 0.05 && tip.0[3] > 0.05).then(|| {
                        let (a, b) = (f.to_screen(c0), f.to_screen(tip));
                        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                        let l = (dx * dx + dy * dy).sqrt();
                        (l > 2.0 * scale).then_some(((b.0, b.1), (dx / l, dy / l)))
                    });
                    match head.flatten() {
                        // Move: an arrowhead whose base sits on the end of the shaft.
                        Some(((tx, ty), (dx, dy))) if style == HandleStyle::Move => {
                            let (len_h, half_w) = (17.0 * scale, 8.0 * scale);
                            let (px, py) = (-dy, dx);
                            f.polygon_on_top(
                                &[(tx + px * half_w, ty + py * half_w), (tx + dx * len_h, ty + dy * len_h), (tx - px * half_w, ty - py * half_w)],
                                *col,
                            );
                        }
                        // Scale: a small square turned along the axis.
                        Some(((tx, ty), (dx, dy))) => {
                            let s = 6.5 * scale;
                            let (px, py) = (-dy, dx);
                            f.polygon_on_top(
                                &[
                                    (tx + (dx + px) * s, ty + (dy + py) * s),
                                    (tx + (dx - px) * s, ty + (dy - py) * s),
                                    (tx + (-dx - px) * s, ty + (-dy - py) * s),
                                    (tx + (-dx + px) * s, ty + (-dy + py) * s),
                                ],
                                *col,
                            );
                        }
                        None => f.dot(tip, 8.0 * scale, *col, 1.0, 4.0),
                    }
                }
                if style == HandleStyle::Scale {
                    f.dot(c0, 7.0 * scale, [235.0, 235.0, 240.0], 1.0, 4.0);
                }
            }
        }
    }
}

fn draw_rig(f: &mut Frame, rig: &crate::character::Rig, vp: &M4, eye: V3, light: V3, mannequin: bool, outline: Option<([f32; 3], f32)>, bias: f32) {
    let a = &rig.asset;
    let sk = rig.skinned();
    let clips: Vec<Clip> = sk.pos.iter().map(|&p| clip(vp, p)).collect();
    let tex = if mannequin { None } else { a.texture.as_ref() };
    let shade = |v: &[f32; 5]| {
        let n = v3(v[2], v[3], v[4]).norm();
        let head = n.dot(light).max(0.0);
        let sky = n.z * 0.5 + 0.5;
        let k = 0.30 + 0.45 * head + 0.25 * sky;
        match tex {
            Some(t) => {
                let c = t.sample(v[0], v[1]);
                let l = 0.45 + 0.7 * k;
                [(c[0] * l).min(255.0), (c[1] * l).min(255.0), (c[2] * l).min(255.0)]
            }
            None => {
                let base = [196.0, 192.0, 186.0];
                [base[0] * k * 1.1, base[1] * k * 1.1, base[2] * k * 1.1].map(|c: f32| c.min(255.0))
            }
        }
    };
    let mut facing = vec![false; a.tris.len()];
    for (t, tri) in a.tris.iter().enumerate() {
        let (p0, p1, p2) = (sk.pos[tri[0] as usize], sk.pos[tri[1] as usize], sk.pos[tri[2] as usize]);
        let fnrm = p1.sub(p0).cross(p2.sub(p0));
        let front = fnrm.dot(eye.sub(p0)) > 0.0;
        facing[t] = front;
        // Two-sided: clothes are thin sheets, so their insides show (lit from the side seen).
        let flip = if front { 1.0 } else { -1.0 };
        let at = |i: u32| {
            let n = sk.nrm[i as usize].scale(flip);
            let uv = a.uvs[i as usize];
            [uv[0], uv[1], n.x, n.y, n.z]
        };
        let tint = a.tint[tri[0] as usize];
        let attrs = [at(tri[0]), at(tri[1]), at(tri[2])];
        if tint == [1.0, 1.0, 1.0] || mannequin {
            f.triangle_attr(clips[tri[0] as usize], clips[tri[1] as usize], clips[tri[2] as usize], &attrs, &shade);
        } else {
            let tinted = |v: &[f32; 5]| {
                let c = shade(v);
                [c[0] * tint[0], c[1] * tint[1], c[2] * tint[2]]
            };
            f.triangle_attr(clips[tri[0] as usize], clips[tri[1] as usize], clips[tri[2] as usize], &attrs, &tinted);
        }
    }
    // Outlines: the silhouette (where the surface turns away) and the borders of open sheets.
    if let Some((col, width)) = outline {
        for &(va, vb, t0, t1) in &a.edges {
            let show = if t1 == u32::MAX { facing[t0 as usize] } else { facing[t0 as usize] != facing[t1 as usize] };
            if show {
                f.line(clips[va as usize], clips[vb as usize], col, 0.95, width, bias);
            }
        }
    }
}

/// The bones as sticks on top of the figure, the selected one highlighted.
fn draw_skeleton(f: &mut Frame, rig: &crate::character::Rig, selected: Option<usize>, vp: &M4, scale: f32) {
    let a = &rig.asset;
    let g = &rig.skinned().globals;
    const ON_TOP: f32 = 1.0e6;
    for (b, bone) in a.bones.iter().enumerate() {
        if !bone.posable || Some(b) == selected {
            continue;
        }
        let (head, tail) = a.bone_ends(g, b);
        f.line(clip(vp, head), clip(vp, tail), [235.0, 235.0, 240.0], 0.55, 1.6 * scale, ON_TOP);
        f.dot(clip(vp, head), 2.6 * scale, [235.0, 235.0, 240.0], 0.8, ON_TOP);
    }
    if let Some(b) = selected.filter(|&b| b < a.bones.len()) {
        let (head, tail) = a.bone_ends(g, b);
        f.line(clip(vp, head), clip(vp, tail), ACCENT, 1.0, 3.4 * scale, ON_TOP);
        f.dot(clip(vp, head), 4.5 * scale, ACCENT, 1.0, ON_TOP);
    }
}

fn draw_edit_overlay(f: &mut Frame, mesh: &crate::mesh::Mesh, e: &EditOverlay, vp: &M4, eye: V3, scale: f32, bias: f32) {
    let visible_face: Vec<bool> = (0..mesh.faces.len()).map(|i| face_front_facing(mesh, i, eye)).collect();

    // Selected edges: explicit ones, or the outline of selected faces.
    let mut hot: Vec<(u32, u32)> = Vec::new();
    match e.sel.mode {
        SelectMode::Edge => hot.extend(e.sel.edges.iter().copied()),
        SelectMode::Face => {
            for &fi in &e.sel.faces {
                if let Some(face) = mesh.faces.get(fi) {
                    for k in 0..face.len() {
                        hot.push(crate::edit::edge_key(face[k], face[(k + 1) % face.len()]));
                    }
                }
            }
        }
        SelectMode::Vertex => {}
    }
    let edges = edge_faces(mesh);
    for (a, b) in hot {
        let vis = edges.get(&(a, b)).map_or(false, |fs| fs.iter().any(|&fi| visible_face[fi]));
        if vis {
            f.line(clip(vp, mesh.verts[a as usize]), clip(vp, mesh.verts[b as usize]), ACCENT, 1.0, 2.8 * scale, bias);
        }
    }

    // Vertex dots (only on front-facing geometry).
    let mut shown = std::collections::BTreeSet::new();
    for (fi, face) in mesh.faces.iter().enumerate() {
        if visible_face[fi] {
            shown.extend(face.iter().copied());
        }
    }
    let affected = e.sel.affected_verts(mesh);
    for vi in shown {
        let sel = e.sel.mode == SelectMode::Vertex && e.sel.verts.contains(&vi);
        let (r, col) = if sel {
            (5.5 * scale, ACCENT)
        } else if affected.contains(&vi) {
            (4.0 * scale, ACCENT)
        } else {
            (3.2 * scale, [210.0, 210.0, 216.0])
        };
        f.dot(clip(vp, mesh.verts[vi as usize]), r, col, 1.0, bias);
    }
}

/// Triangle with simple near-plane rejection (all vertices must be in front).
fn tri_clipped(f: &mut Frame, a: Clip, b: Clip, c: Clip, col: [f32; 3]) {
    const EPS: f32 = 0.05;
    if a.0[3] < EPS || b.0[3] < EPS || c.0[3] < EPS {
        return;
    }
    f.triangle(a, b, c, col);
}
