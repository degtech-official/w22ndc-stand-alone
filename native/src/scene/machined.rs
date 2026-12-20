//! Shared machined surfaces for articulated models and fixtures.
use super::{Asset, Vec3, Vertex};
use std::f32::consts::TAU;

#[derive(Clone, Copy)]
pub(super) struct Finish(pub Vec3, pub [u8; 4]);
pub(super) const ALLOY: Finish = Finish(Vec3::new(0.52, 0.565, 0.598), [183, 102, 0, 0]);
pub(super) const SOCKET: Finish = Finish(Vec3::new(0.071, 0.084, 0.098), [154, 91, 0, 0]);
pub(super) const RUBBER: Finish = Finish(Vec3::new(0.026, 0.029, 0.037), [18, 181, 0, 0]);
pub(super) const PAINT: Finish = Finish(Vec3::splat(0.81), [96, 81, 0, 255]);

pub(super) struct Builder {
    pub asset: Asset,
    pub detail: bool,
}
impl Builder {
    /// Finish one independently moving, instanced piece.
    pub fn section(&mut self, name: impl Into<String>) {
        let start = self.asset.nodes.last().map_or(0, |node| node.range.end);
        let end = self.asset.triangles.len() as u32;
        if start < end {
            self.asset.nodes.push(super::Node {
                name: name.into(),
                parent: None,
                local: glam::Mat4::IDENTITY,
                range: start..end,
            });
        }
    }
    pub fn strut(&mut self, from: Vec3, to: Vec3, radius: f32, finish: Finish) {
        let along = (to - from).normalize();
        let x = along.any_orthonormal_vector();
        let y = along.cross(x);
        let n = if self.detail { 10 } else { 5 };
        self.strip(n, if self.detail { 5 } else { 1 }, finish, |u, angle| {
            let (s, c) = angle.sin_cos();
            let normal = c * x + s * y;
            let waist = 1. - 0.21 * (4. * u * (1. - u));
            (from.lerp(to, u) + normal * (radius * waist), normal)
        });
        if self.detail {
            for (p, norm) in [(from, -along), (to, along)] {
                self.strip(n, 1, finish, |u, a| {
                    let (s, c) = a.sin_cos();
                    let f = if norm == along { 1. - u } else { u };
                    (p + (c * x + s * y) * (radius * f), norm)
                })
            }
        }
    }
    /// Bevel the four long edges. Cross-section runs from +Y towards +Z.
    pub fn panel(&mut self, center: Vec3, size: Vec3, finish: Finish) {
        let h = size * 0.5;
        let lip = h.min_element() * 0.32;
        let outline = [
            (h.y, h.z - lip),
            (h.y - lip, h.z),
            (-h.y + lip, h.z),
            (-h.y, h.z - lip),
            (-h.y, -h.z + lip),
            (-h.y + lip, -h.z),
            (h.y - lip, -h.z),
            (h.y, -h.z + lip),
        ];
        for i in 0..8 {
            let (y, z) = outline[i];
            let (v, w) = outline[(i + 1) % 8];
            let normal = Vec3::new(0., w - z, y - v).normalize();
            let base = self.asset.vertices.len() as u32;
            for x in [-h.x, h.x] {
                for (a, b) in [(y, z), (v, w)] {
                    self.asset.vertices.push(Vertex::new(
                        center + Vec3::new(x, a, b),
                        normal,
                        finish.0,
                        finish.1,
                    ));
                }
            }
            self.asset
                .triangles
                .extend([base, base + 1, base + 2, base + 1, base + 3, base + 2]);
            for sign in [-1., 1.] {
                let base = self.asset.vertices.len() as u32;
                for (a, b) in [(0., 0.), (y, z), (v, w)] {
                    self.asset.vertices.push(Vertex::new(
                        center + Vec3::new(sign * h.x, a, b),
                        Vec3::X * sign,
                        finish.0,
                        finish.1,
                    ));
                }
                self.asset.triangles.extend(if sign > 0. {
                    [base, base + 1, base + 2]
                } else {
                    [base, base + 2, base + 1]
                });
            }
        }
    }
    pub fn strip(&mut self, segments: u32, rows: u32, finish: Finish, st: impl Fn(f32, f32) -> (Vec3, Vec3)) {
        let start = self.asset.vertices.len() as u32;
        for i in 0..=rows {
            for j in 0..segments {
                let (p, n) = st(i as f32 / rows as f32, TAU * j as f32 / segments as f32);
                self.asset
                    .vertices
                    .push(Vertex::new(p, n.normalize_or(Vec3::Z), finish.0, finish.1));
                if i == 0 {
                    continue;
                }
                let prev = start + (i - 1) * segments;
                let a = prev + j;
                let b = prev + (j + 1) % segments;
                self.asset
                    .triangles
                    .extend([a, b, a + segments, b, b + segments, a + segments]);
            }
        }
    }
    // Turn the bearing around the local Z axis. Each stop describes radius and depth.
    pub fn turn(&mut self, x: f32, profile: &[(f32, f32)], finish: Finish) {
        for w in profile.windows(2) {
            let (r, z) = w[0];
            let dr = w[1].0 - r;
            let dz = w[1].1 - z;
            self.strip(if self.detail { 20 } else { 6 }, 1, finish, |u, angle| {
                let (s, c) = angle.sin_cos();
                let a = r + dr * u;
                (
                    Vec3::new(x + a * c, a * s, z + dz * u),
                    Vec3::new(c * dz, s * dz, -dr),
                )
            })
        }
    }
}
