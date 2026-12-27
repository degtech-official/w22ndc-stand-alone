use super::*;

// A red team can belong to the viewer. Keep affiliation legible even
// without colour and retain the role icon and the selected outline.
pub(super) enum Outline {
    Round,
    Contact,
}

impl Outline {
    pub(super) fn for_side(side: usize, own: usize) -> Self {
        if side == own { Self::Round } else { Self::Contact }
    }

    pub(super) fn draw(self, p: &Pen<'_>, at: Pos2, icon: &str, r: f32, color: Color, selected: bool) {
        if !p.p.clip_rect().expand(r).contains(at) {
            return;
        }
        let edge = Stroke::new(1.13, color);
        let ring = Stroke::new(1.6, WHITE);
        match self {
            Self::Round => {
                p.p.circle(at, r, INK, edge);
                if selected {
                    p.p.circle_stroke(at, r * 1.29, ring);
                }
            }
            Self::Contact => {
                let frame = centred(at.x, at.y, 1.87 * r);
                p.p.rect(frame, 0.24 * r, INK, edge, StrokeKind::Middle);
                if selected {
                    p.p.rect_stroke(frame.expand(0.29 * r), 0.41 * r, ring, StrokeKind::Middle);
                }
            }
        }
        p.icon(icon, at, r * 1.35, color);
    }
}

// This legend lives entirely in the unused margin of the full map.
// It never reads enemy positions or adds selectable objects to the world.
pub(super) fn legend(p: &Pen<'_>, cam: &Camera, own: Color, s: f32) {
    if !cam.icons || cam.span < cam.maximum() - 0.1 {
        return;
    }
    let area = cam.area;
    let bounds = Rect::from_min_max(cam.project(pt(-EDGE, -EDGE), 0), cam.project(pt(EDGE, EDGE), 0));
    p.p.rect_stroke(bounds, 0., Stroke::new(1., TITANIUM), StrokeKind::Outside);
    let ts = hud::type_scale(p, s);
    let at = area.left_bottom() + vec2(30., -222.) * ts;
    if bounds.left() - at.x < 218. * ts || at.y < area.top() + 202. * ts {
        return;
    }
    p.text(at, Align2::LEFT_CENTER, "Обозначения", bold(16. * ts), WHITE);
    let label = |y: f32, name: &str| {
        p.text(
            at + vec2(34., y) * ts,
            Align2::LEFT_CENTER,
            name,
            font(14. * ts),
            WHITE,
        );
    };
    for (i, (shape, icon, ink, name)) in [
        (Outline::Round, "load", own, "Свой сборщик"),
        (Outline::Contact, "attack", WHITE, "Дрон соперника"),
        (Outline::Contact, "eye", SILVER, "Последняя отметка"),
    ]
    .into_iter()
    .enumerate()
    {
        let y = 36. + i as f32 * 32.;
        shape.draw(p, at + vec2(11., y) * ts, icon, 10. * ts, ink, false);
        label(y, name);
    }
    for (y, ink, name) in [
        (132., AMBER, "Куча деталей"),
        (160., GREEN, "Подходит по фильтру"),
    ] {
        p.p.rect_filled(centred(at.x + 11. * ts, at.y + y * ts, 7. * ts), 2. * ts, ink);
        label(y, name);
    }
    p.text(
        at + vec2(0., 194.) * ts,
        Align2::LEFT_CENTER,
        "Alt   Показать подписи",
        font(13. * ts),
        SILVER,
    );
}
