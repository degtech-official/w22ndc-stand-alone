use super::*;
use w22_companion::controls::Shape;

const KINDS: [(Shape, &str); 4] = [
    (Shape::Wedge, "Клин"),
    (Shape::Line, "Линия"),
    (Shape::Column, "Колонна"),
    (Shape::Square, "Каре"),
];
fn symbol(p: &Pen, centre: Pos2, s: f32, shape: Shape, col: Color) {
    let points: &[(i8, i8)] = match shape {
        Shape::Wedge => &[(0, -2), (-2, 0), (2, 0), (-4, 2), (4, 2)],
        Shape::Column => &[(0, -3), (0, -1), (0, 1), (0, 3)],
        Shape::Square => &[
            (-2, -2),
            (0, -2),
            (2, -2),
            (-2, 0),
            (0, 0),
            (2, 0),
            (-2, 2),
            (0, 2),
            (2, 2),
        ],
        Shape::Line => &[(-4, 0), (-2, 0), (0, 0), (2, 0), (4, 0)],
    };
    for &(x, y) in points {
        let at = centre + vec2(x as f32, y as f32) * s * 5.;
        p.p.circle_filled(at, 3.3 * s, col);
    }
}
impl Battle {
    pub(super) fn march_palette(&mut self, ui: &Ui, p: &Pen, area: Rect, s: f32, enabled: bool) {
        let enabled = enabled && !self.march.quick;
        let c = p.c;
        let gap = s * 5.;
        let step = (area.width() + gap) / 4.;
        let h = area.height() * 0.55;
        let opts = &mut self.march.settings;
        for (i, (shape, label)) in KINDS.iter().copied().enumerate() {
            let rect = box_at(area.left() + step * i as f32, area.top(), step - gap, h);
            let hit = p.hit(ui, ("formation", i), rect, enabled);
            let active = opts.shape == shape;
            let col = if active {
                c.good
            } else if hit.hovered() {
                c.text
            } else {
                c.accent
            };
            p.p.rect(
                rect,
                7. * s,
                if active || hit.hovered() {
                    c.focused
                } else {
                    c.control
                },
                Stroke::new(1.1 * s, if active { c.good } else { c.border }),
                StrokeKind::Inside,
            );
            symbol(p, rect.center() - vec2(0., 10. * s), s, shape, col);
            p.text(
                rect.center_bottom() - vec2(0., 7. * s),
                Align2::CENTER_BOTTOM,
                label,
                bold(13. * s),
                if active { col } else { c.text },
            );
            if enabled && hit.clicked() {
                opts.shape = shape
            }
        }
        let y = area.top() + h + (area.height() - h) * 0.54;
        let button = |left: f32, w: f32| box_at(area.left() + left * s, y - 18. * s, w * s, 36. * s);
        let style = |ok: bool| {
            if ok && enabled {
                Kind::Normal
            } else {
                Kind::Disabled
            }
        };
        if p.button(
            ui,
            "march-wait",
            button(0., 168.),
            if opts.wait { "check" } else { "timer" },
            "Ждать отстающих",
            if opts.wait && enabled {
                Kind::Active
            } else {
                style(true)
            },
        ) {
            opts.wait = !opts.wait;
        }
        let limit = button(177., 167.);
        if p.button(
            ui,
            "march-tighter",
            button(177., 34.),
            "minus",
            "",
            style(opts.gap > 1),
        ) {
            opts.gap -= 1
        }
        if p.button(
            ui,
            "march-wider",
            button(310., 34.),
            "plus",
            "",
            style(opts.gap < 30),
        ) {
            opts.gap += 1
        }
        p.text(
            limit.center(),
            Align2::CENTER_CENTER,
            format!("Шаг {} м", opts.gap),
            bold(13.6 * s),
            c.text,
        );
        p.hit(ui, "march-gap-hint", button(212., 96.), false)
            .on_hover_text("Минимальный интервал зависит от размера машин");
        if p.button(ui, "march-cancel", button(354., 97.), "x", "Отмена", style(true)) {
            self.mode = None;
            self.dragging = None;
        }
    }
    pub(super) fn march_preview(
        &self,
        ui: &Ui,
        v: &View,
        p: &Pen,
        frames: Frames,
        mut captions: labels::Labels,
    ) {
        let s = frames.s;
        let dark = rgb(0x08203e);
        let cursor = ui
            .input(|i| i.pointer.latest_pos())
            .filter(|pos| frames.area.contains(*pos));
        let mut ink = BLUE;
        let mut slots = Vec::new();
        let mut text = "ЛКМ — точка сбора · протяните мышь для направления · Esc".to_string();
        if let Some(mouse) = cursor {
            let mut gesture = self.gesture(v, mouse);
            gesture.at = gesture.at.bounded(0);
            let anchor = self.cam.project(gesture.at, 0);
            match self.plan_march(v, gesture) {
                Ok(plan) => {
                    ink = if plan.skipped > 0 { AMBER } else { GREEN };
                    let count = plan.goal.len();
                    for (n, (&id, &goal)) in plan.route.ids.iter().zip(&plan.goal).enumerate() {
                        let spot = self.cam.project(goal, 0);
                        if !frames.area.expand(18. * s).contains(spot) {
                            continue;
                        }
                        if count <= 12
                            && let Some(u) = v.unit(id)
                        {
                            let from = self.cam.project(u.body.at, u.body.lift);
                            if frames.area.contains(from) && from.distance(spot) > 25. * s {
                                overlay::trail(p, from, spot, BLUE.gamma_multiply(0.8), s, true);
                            }
                        }
                        let size = if self.cam.scale * 1000. * self.march.settings.gap as f32 > 24. * s {
                            11.
                        } else {
                            4.
                        };
                        captions.reserve(Rect::from_center_size(spot, Vec2::splat((size + 1.) * 2. * s)));
                        slots.push((spot, size, n + 1));
                    }
                    if plan.skipped > 0 {
                        text = format!(
                            "В строю {} из {} · пропущено недоступных машин {}",
                            count,
                            self.selection.len(),
                            plan.skipped
                        )
                    } else if gesture.direction.is_some() {
                        text =
                            format!("Машин в строю  ·  {count}     Отпустите кнопку, чтобы отправить отряд");
                    }
                }
                Err(reason) => {
                    ink = RED;
                    text = reason.into();
                    captions.reserve(Rect::from_center_size(anchor, Vec2::splat(21. * s)));
                    for k in [-1., 1.] {
                        let d = vec2(1., k) * 8. * s;
                        p.p.line_segment([anchor - d, anchor + d], Stroke::new(s * 2.6, ink));
                    }
                }
            }
            if gesture.direction.is_some() {
                overlay::trail(p, anchor, mouse, ink, s, false);
            }
        }
        let danger = cursor.is_some_and(|mouse| mouse.y > frames.area.bottom() - 66. * s);
        let center = if danger {
            frames.area.center_top() + vec2(0., 62. * s)
        } else {
            frames.area.center_bottom() - vec2(0., 26. * s)
        };
        let body = p.p.layout_no_wrap(text, bold(13. * s), WHITE);
        let bar = Rect::from_center_size(center, body.size() + vec2(57., 17.) * s);
        captions.reserve(bar);
        captions.draw(p);
        for (spot, radius, number) in slots {
            p.p.circle(spot, radius * s, dark, Stroke::new(s * 1.6, ink));
            if radius > 5. {
                p.text(spot, Align2::CENTER_CENTER, number, bold(11.5 * s), ink);
            }
        }
        p.p.rect(bar, 9. * s, dark, (1.2 * s, ink), StrokeKind::Inside);
        p.icon("formation", bar.left_center() + vec2(20. * s, 0.), 20. * s, ink);
        p.p.galley(bar.center() - body.size() * 0.5 + vec2(11. * s, 0.), body, WHITE);
    }
}
