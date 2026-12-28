//! A local reading position. Opening or dismissing the journal never changes
//! the match log, other players' indicators or the audible combat alarms.
use super::*;
use crate::ui::messages::{clock, event};
use egui::Sense;

#[derive(Default)]
pub(super) struct Journal {
    pub open: bool,
    read: Option<Id>,
    scroll: f32,
    last_tick: i64,
}

impl Journal {
    pub fn toggle(&mut self, v: &View) {
        self.open = !self.open;
        self.scroll = 0.;
        self.observe(v);
    }

    pub fn observe(&mut self, v: &View) {
        if v.tick < self.last_tick {
            self.read = None;
            self.scroll = 0.;
        }
        self.last_tick = v.tick;
        if self.open {
            let newest = v.log.last().map(|e| e.id);
            // Keep the text under the cursor still while reading older entries.
            if self.scroll > 0.
                && self.read != newest
                && let Some(id) = self.read
            {
                self.scroll += v.log.iter().rev().take_while(|e| e.id > id).count() as f32;
            }
            self.read = newest;
        }
    }

    pub fn unread(&self, v: &View) -> bool {
        !self.open && v.log.last().is_some_and(|e| Some(e.id) != self.read)
    }
}

impl Frames {
    pub(super) fn journal_button(self, no_pin: bool) -> Rect {
        self.view_button(if no_pin { 6 } else { 7 })
    }

    fn journal_scale(self) -> f32 {
        self.s
            .max(0.85)
            .min(self.area.width() / 460.)
            .min(self.area.height() / 355.)
    }

    pub(super) fn journal_card(self, no_pin: bool, rows: usize) -> Rect {
        let s = self.journal_scale();
        let button = self.journal_button(no_pin);
        let width = 370. * s;
        let height = ((52. + 25. * rows.clamp(2, 14) as f32) * s).min(self.area.height() - 92. * s);
        let y = button.top().min(self.area.bottom() - height - 33. * s);
        box_at(button.left() - width - 9. * s, y, width, height)
    }
}

impl Battle {
    pub(super) fn history(&mut self, ui: &Ui, p: &Pen<'_>, f: Frames, v: &View, no_pin: bool) {
        let s = f.journal_scale();
        let c = p.c;
        let card = f.journal_card(no_pin, v.log.len());
        // Consume gestures even on blank rows. Wheel events stay in this list.
        ui.interact(card, egui::Id::unique("event-card"), Sense::click_and_drag());
        p.p.rect(card, 6. * s, c.panel, (1.2 * s, c.border), StrokeKind::Inside);
        let head = box_at(
            card.left() + 11. * s,
            card.top() + 6. * s,
            card.width() - 20. * s,
            27. * s,
        );
        p.icon("lists", head.left_center() + vec2(9. * s, 0.), 16. * s, c.accent);
        p.left(head.shrink2(vec2(24. * s, 0.)), "События", bold(14. * s), c.text);
        let close = Rect::from_center_size(head.right_center() - vec2(13. * s, 0.), Vec2::splat(25. * s));
        if p.button(ui, "events-close", close, "x", "", Kind::Normal) {
            self.journal.open = false;
        }
        let foot = card.left_top() + vec2(11., 39.) * s;
        p.line(foot, pos2(card.right() - 11. * s, foot.y), c.rule);
        let area = Rect::from_min_max(foot + vec2(0., 5. * s), card.max - vec2(10., 8.) * s);
        if v.log.is_empty() {
            p.left(area, "Начало партии", font(12.4 * s), c.soft);
            p.right(area, format!("Сид  {}", v.seed), mono(11.5 * s), c.muted);
            return;
        }
        let dy = 25. * s;
        let mut offset = self.journal.scroll * dy;
        p.scroll(ui, area, v.log.len() as f32 * dy, &mut offset);
        self.journal.scroll = offset / dy;
        let label = &p.clip(area);
        for (i, e) in v.log.iter().rev().enumerate() {
            let row = box_at(
                area.left(),
                area.top() + i as f32 * dy - offset,
                area.width() - 6. * s,
                dy,
            );
            if !row.intersects(area) {
                continue;
            }
            let gate = (e.code == "GATE")
                .then(|| usize::try_from(e.object).ok()?.checked_sub(1))
                .flatten()
                .filter(|&n| n < v.shop.lanes.len());
            let focus = if gate.is_some() {
                Some(Focus::Workshop)
            } else if matches!(
                e.code.as_str(),
                "GATE" | "ELIMINATED" | "QUEUED" | "CANCELLED" | "COMPLETE" | "UPGRADED"
            ) {
                None
            } else if v.unit(e.object).is_some() {
                Some(Focus::Unit(e.object))
            } else if v.site(e.object).is_some() {
                Some(Focus::Pile(e.object))
            } else if v.contact(e.object).is_some() {
                Some(Focus::Contact(e.object))
            } else if e.object == v.center.id {
                Some(Focus::Center)
            } else {
                None
            };
            let react = label.hit(ui, ("event", e.id), row, focus.is_some());
            if react.hovered() {
                label.p.rect_filled(row, 2. * s, c.focused);
            }
            let ink = if matches!(
                e.code.as_str(),
                "LOST" | "UNDER_ATTACK" | "REJECTED" | "GATE" | "OUTSIDE_YARD"
            ) {
                c.red
            } else if matches!(e.code.as_str(), "DELIVERED" | "BUILT" | "KILL") {
                c.good
            } else {
                c.text
            };
            label.left(row, clock(e.tick), mono(11. * s), c.muted);
            let text = Rect::from_min_max(row.min + vec2(55. * s, 0.), row.max);
            if label.fitted_left(text, event(e, &v.deployment.colors), font(12.4 * s), ink) {
                react.clone().on_hover_text(event(e, &v.deployment.colors));
            }
            if react.clicked()
                && let Some(where_) = focus
            {
                if let Some(lane) = gate {
                    self.locate_gate(v, lane)
                } else {
                    self.jump(v, where_, true)
                }
                self.journal.open = false;
            }
        }
    }
}
