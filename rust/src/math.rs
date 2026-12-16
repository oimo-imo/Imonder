//! Minimal vector / matrix helpers (right-handed, Z-up like Blender).

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct V3 {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub const fn v3(x: f32, y: f32, z: f32) -> V3 {
    V3 { x, y, z }
}

impl V3 {
    pub fn add(self, o: V3) -> V3 {
        v3(self.x + o.x, self.y + o.y, self.z + o.z)
    }
    pub fn sub(self, o: V3) -> V3 {
        v3(self.x - o.x, self.y - o.y, self.z - o.z)
    }
    pub fn scale(self, s: f32) -> V3 {
        v3(self.x * s, self.y * s, self.z * s)
    }
    pub fn dot(self, o: V3) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: V3) -> V3 {
        v3(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V3 {
        let l = self.len();
        if l < 1e-9 {
            self
        } else {
            self.scale(1.0 / l)
        }
    }
}

/// Row-major 4x4 matrix; points are column vectors (`m * p`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct M4(pub [[f32; 4]; 4]);

impl M4 {
    pub fn mul(&self, o: &M4) -> M4 {
        let mut r = [[0.0f32; 4]; 4];
        for (i, row) in r.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..4).map(|k| self.0[i][k] * o.0[k][j]).sum();
            }
        }
        M4(r)
    }

    pub fn apply(&self, p: V3) -> [f32; 4] {
        let m = &self.0;
        [
            m[0][0] * p.x + m[0][1] * p.y + m[0][2] * p.z + m[0][3],
            m[1][0] * p.x + m[1][1] * p.y + m[1][2] * p.z + m[1][3],
            m[2][0] * p.x + m[2][1] * p.y + m[2][2] * p.z + m[2][3],
            m[3][0] * p.x + m[3][1] * p.y + m[3][2] * p.z + m[3][3],
        ]
    }

    pub fn look_at(eye: V3, target: V3, up: V3) -> M4 {
        let f = target.sub(eye).norm();
        let s = f.cross(up).norm();
        let u = s.cross(f);
        M4([
            [s.x, s.y, s.z, -s.dot(eye)],
            [u.x, u.y, u.z, -u.dot(eye)],
            [-f.x, -f.y, -f.z, f.dot(eye)],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Symmetric orthographic projection with half-width `hw` and half-height `hh`; clip z in [-1, 1].
    pub fn orthographic(hw: f32, hh: f32, near: f32, far: f32) -> M4 {
        M4([
            [1.0 / hw, 0.0, 0.0, 0.0],
            [0.0, 1.0 / hh, 0.0, 0.0],
            [0.0, 0.0, -2.0 / (far - near), -(far + near) / (far - near)],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// Maps the sub-rectangle `rect` = (x0, y0, x1, y1) of the viewport (fractions, y down) onto
    /// the whole clip space, so rendering with `crop * proj` shows exactly that part of the view.
    pub fn crop(rect: [f32; 4]) -> M4 {
        let [x0, y0, x1, y1] = rect;
        let (sx, sy) = ((x1 - x0).max(1e-6), (y1 - y0).max(1e-6));
        let (cx, cy) = (x0 + x1 - 1.0, 1.0 - (y0 + y1));
        M4([
            [1.0 / sx, 0.0, 0.0, -cx / sx],
            [0.0, 1.0 / sy, 0.0, -cy / sy],
            [0.0, 0.0, 1.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
        ])
    }

    /// OpenGL-style perspective; clip z in [-w, w].
    pub fn perspective(fovy: f32, aspect: f32, near: f32, far: f32) -> M4 {
        let t = 1.0 / (fovy * 0.5).tan();
        M4([
            [t / aspect, 0.0, 0.0, 0.0],
            [0.0, t, 0.0, 0.0],
            [0.0, 0.0, (far + near) / (near - far), 2.0 * far * near / (near - far)],
            [0.0, 0.0, -1.0, 0.0],
        ])
    }
}

/// Unit quaternion (x, y, z, w) for joint rotations.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Quat {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Quat {
    pub const IDENTITY: Quat = Quat { x: 0.0, y: 0.0, z: 0.0, w: 1.0 };

    pub fn from_axis_angle(axis: V3, angle: f32) -> Quat {
        let a = axis.norm();
        let (s, c) = (angle * 0.5).sin_cos();
        Quat { x: a.x * s, y: a.y * s, z: a.z * s, w: c }
    }

    pub fn mul(self, o: Quat) -> Quat {
        Quat {
            w: self.w * o.w - self.x * o.x - self.y * o.y - self.z * o.z,
            x: self.w * o.x + self.x * o.w + self.y * o.z - self.z * o.y,
            y: self.w * o.y - self.x * o.z + self.y * o.w + self.z * o.x,
            z: self.w * o.z + self.x * o.y - self.y * o.x + self.z * o.w,
        }
    }

    pub fn conj(self) -> Quat {
        Quat { x: -self.x, y: -self.y, z: -self.z, w: self.w }
    }

    pub fn norm(self) -> Quat {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        if l < 1e-12 {
            Quat::IDENTITY
        } else {
            Quat { x: self.x / l, y: self.y / l, z: self.z / l, w: self.w / l }
        }
    }

    pub fn rotate(self, v: V3) -> V3 {
        let q = v3(self.x, self.y, self.z);
        let t = q.cross(v).scale(2.0);
        v.add(t.scale(self.w)).add(q.cross(t))
    }

    /// The shortest rotation turning direction `a` into direction `b`.
    pub fn between(a: V3, b: V3) -> Quat {
        let (a, b) = (a.norm(), b.norm());
        let d = a.dot(b);
        if d > 1.0 - 1e-7 {
            return Quat::IDENTITY;
        }
        if d < -1.0 + 1e-7 {
            // Opposite: any perpendicular axis.
            let p = if a.x.abs() < 0.9 { v3(1.0, 0.0, 0.0) } else { v3(0.0, 1.0, 0.0) };
            return Quat::from_axis_angle(a.cross(p), std::f32::consts::PI);
        }
        let c = a.cross(b);
        Quat { x: c.x, y: c.y, z: c.z, w: 1.0 + d }.norm()
    }

    /// Rotation part of a matrix whose 3x3 block is a rotation times a uniform scale.
    pub fn from_m4(m: &M4) -> Quat {
        let col = |j: usize| v3(m.0[0][j], m.0[1][j], m.0[2][j]).norm();
        let (x, y, z) = (col(0), col(1), col(2));
        let (m00, m11, m22) = (x.x, y.y, z.z);
        let tr = m00 + m11 + m22;
        let q = if tr > 0.0 {
            let s = (tr + 1.0).sqrt() * 2.0;
            Quat { w: 0.25 * s, x: (y.z - z.y) / s, y: (z.x - x.z) / s, z: (x.y - y.x) / s }
        } else if m00 > m11 && m00 > m22 {
            let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
            Quat { w: (y.z - z.y) / s, x: 0.25 * s, y: (y.x + x.y) / s, z: (z.x + x.z) / s }
        } else if m11 > m22 {
            let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
            Quat { w: (z.x - x.z) / s, x: (y.x + x.y) / s, y: 0.25 * s, z: (z.y + y.z) / s }
        } else {
            let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
            Quat { w: (x.y - y.x) / s, x: (z.x + x.z) / s, y: (z.y + y.z) / s, z: 0.25 * s }
        };
        q.norm()
    }
}

impl M4 {
    pub const IDENTITY: M4 = M4([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);

    /// Translation * rotation * scale.
    pub fn trs(t: V3, r: Quat, s: V3) -> M4 {
        let x = r.rotate(v3(1.0, 0.0, 0.0)).scale(s.x);
        let y = r.rotate(v3(0.0, 1.0, 0.0)).scale(s.y);
        let z = r.rotate(v3(0.0, 0.0, 1.0)).scale(s.z);
        M4([[x.x, y.x, z.x, t.x], [x.y, y.y, z.y, t.y], [x.z, y.z, z.z, t.z], [0.0, 0.0, 0.0, 1.0]])
    }

    /// glTF stores matrices column by column.
    pub fn from_cols(c: &[f32]) -> M4 {
        let mut m = [[0.0f32; 4]; 4];
        for (j, col) in c.chunks(4).take(4).enumerate() {
            for i in 0..4 {
                m[i][j] = col[i];
            }
        }
        M4(m)
    }

    pub fn point(&self, p: V3) -> V3 {
        let r = self.apply(p);
        v3(r[0], r[1], r[2])
    }

    pub fn vector(&self, v: V3) -> V3 {
        let m = &self.0;
        v3(
            m[0][0] * v.x + m[0][1] * v.y + m[0][2] * v.z,
            m[1][0] * v.x + m[1][1] * v.y + m[1][2] * v.z,
            m[2][0] * v.x + m[2][1] * v.y + m[2][2] * v.z,
        )
    }

    pub fn translation(&self) -> V3 {
        v3(self.0[0][3], self.0[1][3], self.0[2][3])
    }

    /// Inverse of an affine matrix (rotation / scale / translation).
    pub fn inverse_affine(&self) -> M4 {
        let m = &self.0;
        let a = [[m[0][0], m[0][1], m[0][2]], [m[1][0], m[1][1], m[1][2]], [m[2][0], m[2][1], m[2][2]]];
        let det = a[0][0] * (a[1][1] * a[2][2] - a[1][2] * a[2][1]) - a[0][1] * (a[1][0] * a[2][2] - a[1][2] * a[2][0])
            + a[0][2] * (a[1][0] * a[2][1] - a[1][1] * a[2][0]);
        let id = if det.abs() < 1e-20 { 0.0 } else { 1.0 / det };
        let inv = [
            [(a[1][1] * a[2][2] - a[1][2] * a[2][1]) * id, (a[0][2] * a[2][1] - a[0][1] * a[2][2]) * id, (a[0][1] * a[1][2] - a[0][2] * a[1][1]) * id],
            [(a[1][2] * a[2][0] - a[1][0] * a[2][2]) * id, (a[0][0] * a[2][2] - a[0][2] * a[2][0]) * id, (a[0][2] * a[1][0] - a[0][0] * a[1][2]) * id],
            [(a[1][0] * a[2][1] - a[1][1] * a[2][0]) * id, (a[0][1] * a[2][0] - a[0][0] * a[2][1]) * id, (a[0][0] * a[1][1] - a[0][1] * a[1][0]) * id],
        ];
        let t = [m[0][3], m[1][3], m[2][3]];
        let mut r = [[0.0f32; 4]; 4];
        for i in 0..3 {
            for j in 0..3 {
                r[i][j] = inv[i][j];
            }
            r[i][3] = -(inv[i][0] * t[0] + inv[i][1] * t[1] + inv[i][2] * t[2]);
        }
        r[3][3] = 1.0;
        M4(r)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: V3, b: V3) -> bool {
        a.sub(b).len() < 1e-5
    }

    #[test]
    fn quaternion_basics() {
        let q = Quat::from_axis_angle(v3(0.0, 0.0, 1.0), std::f32::consts::FRAC_PI_2);
        assert!(close(q.rotate(v3(1.0, 0.0, 0.0)), v3(0.0, 1.0, 0.0)));
        let r = q.mul(q);
        assert!(close(r.rotate(v3(1.0, 0.0, 0.0)), v3(-1.0, 0.0, 0.0)));
        assert!(close(q.conj().rotate(q.rotate(v3(0.3, 0.2, 0.9))), v3(0.3, 0.2, 0.9)));
        let b = Quat::between(v3(1.0, 0.0, 0.0), v3(0.0, 0.0, 1.0));
        assert!(close(b.rotate(v3(1.0, 0.0, 0.0)), v3(0.0, 0.0, 1.0)));
        let opp = Quat::between(v3(1.0, 0.0, 0.0), v3(-1.0, 0.0, 0.0));
        assert!(close(opp.rotate(v3(1.0, 0.0, 0.0)), v3(-1.0, 0.0, 0.0)));
    }

    #[test]
    fn matrices_round_trip() {
        let q = Quat::from_axis_angle(v3(0.3, 1.0, 0.2), 0.7);
        let m = M4::trs(v3(1.0, 2.0, 3.0), q, v3(2.0, 2.0, 2.0));
        let p = v3(0.4, -0.2, 0.9);
        assert!(close(m.inverse_affine().point(m.point(p)), p));
        let back = Quat::from_m4(&m);
        assert!(close(back.rotate(v3(0.0, 1.0, 0.0)), q.rotate(v3(0.0, 1.0, 0.0))));
        let cols: Vec<f32> = (0..4).flat_map(|j| (0..4).map(move |i| m.0[i][j])).collect();
        assert_eq!(M4::from_cols(&cols).0, m.0);
    }
}
