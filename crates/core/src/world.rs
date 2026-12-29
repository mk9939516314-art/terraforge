//! Terrain mesh and walking camera.
use crate::height;
pub const HALF: i64 = 64;
const SEA: i32 = 58;

fn top(x: i64, z: i64) -> i32 {
    height(7, x, z).max(SEA)
}

/// Visible faces only, as x,y,z,r,g,b per vertex.
pub fn mesh() -> Vec<f32> {
    let mut v = Vec::new();
    for x in -HALF..HALF {
        for z in -HALF..HALF {
            let h = top(x, z);
            let c: [f32; 3] = match h {
                SEA => [0.20, 0.42, 0.69],
                59 | 60 => [0.84, 0.77, 0.56],
                72.. => [0.50, 0.52, 0.55],
                _ => [0.34, 0.60, 0.28],
            };
            let (x0, z0, y) = (x as f32, z as f32, h as f32);
            let (x1, z1) = (x0 + 1.0, z0 + 1.0);
            let mut quad = |p: [[f32; 3]; 4], k: f32, c: [f32; 3]| {
                for i in [0, 1, 2, 0, 2, 3] {
                    v.extend_from_slice(&p[i]);
                    v.extend(c.map(|a| a * k));
                }
            };
            quad([[x0, y, z0], [x1, y, z0], [x1, y, z1], [x0, y, z1]], 1.0, c);
            let sides = [
                (1, 0, [x1, z0], [x1, z1], 0.7),
                (-1, 0, [x0, z1], [x0, z0], 0.7),
                (0, 1, [x1, z1], [x0, z1], 0.55),
                (0, -1, [x0, z0], [x1, z0], 0.55),
            ];
            for (dx, dz, a, b, k) in sides {
                let n = top(x + dx, z + dz) as f32;
                if n < y {
                    let p = [
                        [a[0], y, a[1]],
                        [b[0], y, b[1]],
                        [b[0], n, b[1]],
                        [a[0], n, a[1]],
                    ];
                    quad(p, k, [0.55, 0.39, 0.27]);
                }
            }
        }
    }
    v
}

#[derive(Default, Clone, Copy)]
pub struct Player {
    pub x: f32,
    pub z: f32,
    pub yaw: f32,
    pub pitch: f32,
}

impl Player {
    pub fn walk(&mut self, forward: f32, right: f32, dt: f32) {
        let (s, c) = self.yaw.sin_cos();
        let edge = HALF as f32 - 1.0;
        let speed = 8.0 * dt;
        self.x = (self.x + (s * forward + c * right) * speed).clamp(-edge, edge);
        self.z = (self.z + (-c * forward + s * right) * speed).clamp(-edge, edge);
    }

    pub fn look(&mut self, dx: f32, dy: f32) {
        self.yaw += dx * 0.005;
        self.pitch = (self.pitch - dy * 0.005).clamp(-1.4, 1.4);
    }

    /// Column-major view-projection for Vulkan clip space.
    pub fn view_projection(&self, aspect: f32) -> [f32; 16] {
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        let eye = [
            self.x,
            top(self.x.floor() as i64, self.z.floor() as i64) as f32 + 2.6,
            self.z,
        ];
        let f = [sy * cp, sp, -cy * cp];
        let r = [cy, 0.0, sy];
        let u = [-sy * sp, cp, cy * sp];
        let dot = |a: [f32; 3]| a[0] * eye[0] + a[1] * eye[1] + a[2] * eye[2];
        let g = 1.0 / 0.7; // about 70 degrees across the shorter side
        let (px, py) = if aspect < 1.0 {
            (g, g * aspect)
        } else {
            (g / aspect, g)
        };
        let (near, far) = (0.1, 300.0);
        let q = far / (far - near);
        let mut m = [0.0; 16];
        for i in 0..3 {
            m[i * 4] = px * r[i];
            m[i * 4 + 1] = -py * u[i];
            m[i * 4 + 2] = q * f[i];
            m[i * 4 + 3] = f[i];
        }
        m[12] = -px * dot(r);
        m[13] = py * dot(u);
        m[14] = -q * dot(f) - q * near;
        m[15] = -dot(f);
        m
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mesh_is_whole_triangles_and_walk_is_bounded() {
        let m = mesh();
        assert!(!m.is_empty() && m.len().is_multiple_of(18));
        let mut p = Player::default();
        p.walk(1.0, 0.0, 1000.0);
        assert!(p.z >= -(HALF as f32));
    }
}
