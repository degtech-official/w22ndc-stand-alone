#[cfg(test)]
use egui::pos2;
use egui::{Pos2, Rect, Vec2};
use glam::Vec3;
use std::sync::Arc;
use w22_protocol::{
    math::{EDGE, Id, Pos, pt},
    terrain::Map,
};

pub struct Camera {
    pub map: Arc<Map>,
    pub at: Pos,
    pub span: f32,
    pub area: Rect,
    pub cos: f32,
    pub sin: f32,
    pub icons: bool,
    pub scale: f32,
    level: u8,
    z: f32,
    bookmark: Option<(Pos, f32)>,
    pub follow: Option<Id>,
}
impl Camera {
    pub fn new(map: Arc<Map>, home: Pos) -> Self {
        Self {
            map,
            at: home,
            span: 57600.,
            area: Rect::from_min_size(Pos2::ZERO, Vec2::splat(1.)),
            cos: 1.,
            sin: 0.,
            icons: false,
            scale: 1.,
            level: 1,
            z: 0.,
            bookmark: None,
            follow: None,
        }
    }
    pub fn width(&self) -> f32 {
        self.area.width() / self.scale
    }
    pub fn resize(&mut self, area: Rect, distance: u8) {
        self.area = area;
        self.level = distance;
        self.update()
    }
    pub fn maximum(&self) -> f32 {
        806400. * (self.area.height() / self.area.width().max(1.)).max(1.)
    }
    fn update(&mut self) {
        let threshold = [117000., 174000., 232000.][self.level as usize];
        let f = ((self.span / threshold - 0.53) / 0.47).clamp(0., 1.);
        let angle = 33f32.to_radians() * (1. - f * f * (3. - 2. * f));
        (self.sin, self.cos) = angle.sin_cos();
        self.scale = self.area.height().max(1.) / self.span;
        self.z = self.map.ground(self.at) as f32;
        // Trackpads can send tiny alternating deltas at the end of a gesture.
        // Leave tactical view only after a deliberate step back into the field.
        self.icons = self.span >= threshold * if self.icons { 0.96 } else { 1. };
    }
    pub fn set(&mut self, at: Pos, span: f32) {
        self.span = span.clamp(10500., self.maximum());
        let max = (EDGE - (self.span * 0.16) as i64).max(0);
        self.at = pt(at.x.clamp(-max, max), at.y.clamp(-max, max));
        self.update();
    }
    pub fn jump(&mut self, at: Pos) {
        self.follow = None;
        self.bookmark = None;
        self.set(at, if self.icons { 35400. } else { self.span })
    }
    pub fn overview(&mut self) {
        self.follow = None;
        if let Some((at, span)) = self.bookmark.take() {
            self.set(at, span)
        } else {
            self.bookmark = Some((self.at, self.span));
            self.set(Pos::default(), self.maximum())
        }
    }
    pub fn pan(&mut self, d: Vec2) {
        self.follow = None;
        let units = |x: f32| (x / self.scale).round() as i64;
        self.set(self.at.offset(units(d.x), units(d.y / self.cos)), self.span)
    }
    pub fn project(&self, p: Pos, lift: i64) -> Pos2 {
        let z = (self.map.ground(p) + lift) as f32 - self.z;
        let x = (p.x - self.at.x) as f32;
        let y = (p.y - self.at.y) as f32;
        self.area.center() + Vec2::new(x, self.cos * y - self.sin * z) * self.scale
    }
    pub fn world(&self, p: Pos, h: f32) -> Vec3 {
        Vec3::new(p.x as f32, self.map.ground(p) as f32 + h, p.y as f32) * 0.001
    }
    pub fn contains(&self, p: Pos, r: i64) -> bool {
        (p.x - self.at.x).abs() <= r + (self.width() * 0.5) as i64
            && (p.y - self.at.y).abs() <= r + ((0.5 * self.span + 18000. * self.sin) / self.cos) as i64
    }
    pub fn pick(&self, point: Pos2) -> Pos {
        let d = (point - self.area.center()) / self.scale;
        let x = self.at.x + d.x.round() as i64;
        let base = self.at.y as f32 + d.y / self.cos;
        let mut y = base;
        for _ in 0..10 {
            let z = self.map.ground(pt(x, y.round() as i64)) as f32 - self.z;
            let next = base + z * self.sin / self.cos;
            if (next - y).abs() < 0.25 {
                break;
            }
            y = next;
        }
        pt(x, y.round() as i64)
    }
    pub fn zoom(&mut self, at: Pos2, factor: f32) {
        self.bookmark = None;
        if self.follow.is_some() {
            self.set(self.at, self.span * factor);
            return;
        }
        let center = self.pick(at);
        self.set(self.at, self.span * factor);
        // Keep the ground under the pointer fixed as the view approaches vertical.
        for _ in 0..8 {
            let error = self.project(center, 0) - at;
            if error.length_sq() < 0.0025 {
                break;
            }
            self.pan(error)
        }
    }
    pub fn frame(&self) -> [Pos; 4] {
        [
            self.area.left_top(),
            self.area.right_top(),
            self.area.right_bottom(),
            self.area.left_bottom(),
        ]
        .map(|p| self.pick(p))
    }
}
pub fn mini(area: Rect, p: Pos) -> Pos2 {
    area.center() + Vec2::new(p.x as f32 * area.width(), p.y as f32 * area.height()) / (2 * EDGE) as f32
}
pub fn unmini(area: Rect, p: Pos2) -> Pos {
    let v = (p - area.center()) / area.size() * (2 * EDGE) as f32;
    pt(v.x.round() as i64, v.y.round() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn trackpad_tail_near_threshold_does_not_flash_between_icons_and_models() {
        let mut cam = Camera::new(Arc::new(Map::new(428731)), pt(0, 0));
        for n in [174001., 173820., 174012., 173600.] {
            cam.set(cam.at, n);
            assert!(cam.icons)
        }
        cam.set(cam.at, 166000.);
        assert!(!cam.icons);
    }
    #[test]
    fn point_under_cursor_survives_transition_to_symbols() {
        let mut cam = Camera::new(Arc::new(Map::new(428731)), pt(-176000, 110000));
        cam.resize(Rect::from_min_max(pos2(0., 56.), pos2(1536., 778.)), 1);
        let point = pos2(1045., 521.);
        let pos = cam.pick(point);
        for f in [1.6, 1.3, 1.6, 1.8, 0.5, 0.74, 0.6, 0.4] {
            cam.zoom(point, f);
            assert!(point.distance(cam.project(pos, 0)) < 0.24);
            assert!(cam.pick(cam.project(pos, 0)).dist(pos) < 4);
        }
        let start = (cam.at, cam.span);
        cam.overview();
        assert!(cam.icons);
        cam.overview();
        assert_eq!((cam.at, cam.span), start);
    }
}
