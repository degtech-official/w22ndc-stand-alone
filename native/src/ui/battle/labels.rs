//! Place world captions in screen space. Keep the hover target readable
//! first. When a group is too dense an incidental name may disappear, while
//! hulls, selection rings and health bars remain visible.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Priority {
    Nearby,
    Structure,
    Selected,
    Warning,
    Pointer,
}

struct Caption {
    at: Pos2,
    icon: &'static str,
    name: String,
    color: Color,
    priority: Priority,
    health: Option<(i64, i64)>,
}

pub(super) struct Labels {
    items: Vec<Caption>,
    area: Rect,
    taken: Vec<Rect>,
    s: f32,
}

fn available(area: Rect, at: Pos2, size: Vec2, taken: &[Rect], s: f32) -> Option<Rect> {
    if size.x > area.width() || size.y > area.height() {
        return None;
    }
    let half = size * 0.5;
    let preferred = at.clamp(area.min + half, area.max - half);
    let gap = size.y + 4. * s;
    let side = size.x * 0.62 + 6. * s;
    let test = |x: f32, y: f32| {
        let center = preferred + vec2(side * x, gap * y);
        let r = Rect::from_center_size(center, size);
        (area.contains_rect(r) && !taken.iter().any(|a| a.intersects(r))).then_some(r)
    };
    for (x, y) in [
        (0., 0.),
        (0., -1.),
        (-1., 0.),
        (1., 0.),
        (-1., -1.),
        (1., -1.),
        (0., -2.),
        (-1., -2.),
        (1., -2.),
        (0., 1.),
        (-1., 1.),
        (1., 1.),
        (-1., 2.),
        (1., 2.),
        (0., 2.),
        (0., -3.),
        (0., 3.),
    ] {
        if let Some(r) = test(x, y) {
            return Some(r);
        }
    }
    None
}

impl Labels {
    pub fn new(area: Rect, s: f32, groups: usize) -> Self {
        let mut board = Self {
            area: area.shrink(2. * s),
            s,
            items: vec![],
            taken: vec![],
        };
        if groups > 0 {
            board.taken.push(Rect::from_min_size(
                area.min,
                vec2(15. + 122. * groups as f32, 37.) * s,
            ));
        }
        board.taken.push(Rect::from_min_max(
            area.right_top() - vec2(43. * s, 0.),
            area.right_top() + vec2(0., 172. * s),
        ));
        board
    }
    pub fn reserve(&mut self, rect: Rect) {
        self.taken.push(rect.expand(2. * self.s));
    }
    pub fn unit(&mut self, top: Pos2, radius: f32, eye: Pos2) {
        let half = radius.max(17. * self.s);
        self.taken.push(Rect::from_min_max(
            top - vec2(half, 3. * self.s),
            eye + vec2(half, radius),
        ));
    }
    pub fn add(&mut self, at: Pos2, icon: &'static str, name: &str, color: Color, priority: Priority) {
        if self.area.expand(10. * self.s).contains(at) {
            self.items.push(Caption {
                at,
                icon,
                name: name.into(),
                color,
                priority,
                health: None,
            })
        }
    }
    pub fn center(&mut self, at: Pos2, body: Body, own: bool, hot: bool) {
        if self.area.expand(10. * self.s).contains(at) {
            self.items.push(Caption {
                at,
                icon: "base",
                name: if own {
                    "Командный центр"
                } else {
                    "Центр противника"
                }
                .into(),
                color: TEAM[body.paint],
                priority: if hot {
                    Priority::Selected
                } else {
                    Priority::Structure
                },
                health: Some((body.hp, body.max_hp)),
            })
        }
    }
    pub fn draw(mut self, p: &Pen<'_>) {
        let s = self.s;
        self.items.sort_by_key(|item| std::cmp::Reverse(item.priority));
        let mut visible = vec![];
        for item in self.items {
            if visible.len() >= 96 {
                break;
            }
            let text = p.p.layout_no_wrap(item.name, bold(11.25 * s), WHITE);
            let size = vec2(
                text.size().x + 33. * s,
                if item.health.is_some() { 26. } else { 20. } * s,
            );
            if let Some(rect) = available(self.area, item.at, size, &self.taken, s) {
                self.taken.push(rect.expand(2. * s));
                if item.health.is_none()
                    && item.priority != Priority::Pointer
                    && item.at.distance(rect.center()) > 10. * s
                {
                    let anchor = item.at + vec2(0., 10. * s);
                    let end = anchor.clamp(rect.min, rect.max);
                    p.line(anchor, end, super::overlay::INK);
                    p.p.line_segment([anchor, end], (s, item.color.gamma_multiply(0.8)));
                }
                visible.push((rect, text, item.icon, item.color, item.health));
            }
        }
        for (r, text, icon, color, hp) in visible {
            let r = if let Some((hp, max)) = hp {
                super::overlay::health(
                    p,
                    r.center_bottom() - vec2(0., 3. * s),
                    s,
                    r.width() - 4. * s,
                    hp,
                    max,
                    color,
                );
                Rect::from_min_max(r.min, r.max - vec2(0., 6. * s))
            } else {
                r
            };
            p.p.rect(
                r,
                5. * s,
                super::overlay::INK,
                Stroke::new(s * 0.86, color.gamma_multiply(0.55)),
                StrokeKind::Inside,
            );
            p.icon(icon, r.left_center() + vec2(13. * s, 0.), 13. * s, color);
            p.p.galley(
                r.left_center() + vec2(25.5 * s, -text.size().y * 0.5),
                text,
                WHITE,
            );
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn separate_overlapping_ground_and_air_tags_at_different_scales() {
        for s in [0.65, 1., 1.3, 2.] {
            let r = Rect::from_min_size(Pos2::ZERO, vec2(1024., 610.) * s);
            let a = r.center();
            let b = a + vec2(18., -7.) * s;
            let size = vec2(117., 20.) * s;
            let mut labels = Labels::new(r, s, 2);
            labels.unit(a + vec2(0., 14.) * s, 24. * s, a + vec2(0., 50.) * s);
            labels.unit(b + vec2(0., 14.) * s, 18. * s, b + vec2(0., 45.) * s);
            for at in [a, b, r.left_bottom(), r.right_top(), r.left_top()] {
                let placed = available(labels.area, at, size, &labels.taken, s).unwrap();
                assert!(r.contains_rect(placed));
                assert!(labels.taken.iter().all(|other| !other.intersects(placed)));
                labels.taken.push(placed.expand(2. * s));
            }
        }
    }
}
