use super::*;
use egui::{Color32 as C, FontId, Response, RichText, TextEdit};

impl Pen<'_> {
    pub fn edit(
        &self,
        ui: &mut Ui,
        key: &str,
        r: Rect,
        value: &mut String,
        hint: &str,
        face: FontId,
        limit: usize,
    ) -> Response {
        let s = self.s;
        let c = self.c;
        let id = egui::Id::unique(("text", key));
        let active = ui.memory(|m| m.has_focus(id));
        let stroke = Stroke::new(
            if active { (s * 1.65).max(1.5) } else { s.max(1.) },
            if active { c.brand } else { c.border },
        );
        self.p.rect(r, 2. * s, c.field, stroke, StrokeKind::Inside);
        let widget = TextEdit::singleline(value)
            .id(id)
            .frame(egui::Frame::NONE)
            .char_limit(limit)
            .font(face.clone())
            .text_color(c.text)
            .hint_text(RichText::new(hint).font(face).color(c.muted))
            .align(Align2::LEFT_CENTER)
            .desired_width(r.width());
        ui.place(r.shrink2(vec2(12., 2.) * s), widget)
    }
    pub fn check(
        &self,
        ui: &Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        r: Rect,
        label: &str,
        on: &mut bool,
    ) -> bool {
        let (c, s) = (self.c, self.s);
        let res = self.hit(ui, id, r, true);
        if res.clicked() {
            *on = !*on
        }
        let tile = centred(r.left() + 11. * s, r.center().y, 21. * s);
        self.p.rect(
            tile,
            2. * s,
            if *on { c.brand } else { c.field },
            Stroke::new(1., if res.hovered() { c.text } else { c.border }),
            StrokeKind::Inside,
        );
        if *on {
            self.icon("ok", tile.center(), 17. * s, c.action)
        }
        self.left(
            Rect::from_min_max(r.min + vec2(32. * s, 0.), r.max),
            label,
            bold(14. * s),
            if *on { c.text } else { c.soft },
        );
        res.clicked()
    }
    pub fn segment(&self, ui: &Ui, key: &str, r: Rect, options: &[&str], i: usize) -> Option<usize> {
        let mut chosen = None;
        let width = (r.width() + 4. * self.s) / options.len() as f32;
        for (n, &name) in options.iter().enumerate() {
            let rect = box_at(
                r.left() + n as f32 * width,
                r.top(),
                width - 4. * self.s,
                r.height(),
            );
            if self.button(
                ui,
                (key, n),
                rect,
                "",
                name,
                if i == n { Kind::Active } else { Kind::Normal },
            ) {
                chosen = Some(n)
            }
        }
        chosen
    }
    pub fn paragraph(&self, area: Rect, s: impl ToString, face: FontId, c: C) {
        let galley = self.p.layout(s.to_string(), face, c, area.width());
        self.p.with_clip_rect(area).galley(area.min, galley, c);
    }
    pub fn heading(&self, r: Rect, title_text: &str, tag: &str) {
        let c = self.c;
        self.p.rect_filled(
            box_at(r.left(), r.top() + 2. * self.s, 3. * self.s, 13. * self.s),
            0.,
            c.brand,
        );
        self.text(
            r.left_top() + vec2(11., 0.) * self.s,
            Align2::LEFT_TOP,
            tag,
            bold(12.5 * self.s),
            c.soft,
        );
        self.text(
            r.left_top() + vec2(-1., 20.) * self.s,
            Align2::LEFT_TOP,
            title_text,
            display(31. * self.s),
            c.text,
        );
    }
    pub fn page(&self, width: f32, height: f32) -> Rect {
        let s = self.s;
        let h = self.bounds.height() - 86. * s;
        Rect::from_center_size(
            self.bounds.center() + vec2(0., 36. * s),
            vec2(
                (self.bounds.width() - 62. * s).min(width * s),
                (height * s).min(h - 12. * s),
            ),
        )
    }
    pub fn scroll(&self, ui: &Ui, area: Rect, content: f32, offset: &mut f32) {
        if ui.rect_contains_pointer(area) {
            *offset -= ui.input(|i| i.smooth_scroll_delta.y)
        }
        let max = (content - area.height()).max(0.);
        *offset = offset.clamp(0., max);
        if max > 0. {
            let height = (area.height() * area.height() / content).max(27. * self.s);
            let strip = box_at(
                area.right() - 4. * self.s,
                area.top() + *offset / max * (area.height() - height),
                3. * self.s,
                height,
            );
            self.p.rect_filled(strip, 1., self.c.muted);
        }
    }
}
