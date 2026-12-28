use super::*;
use egui::Color32 as C;

/// The subject is staged in the right-hand 60% of the film. Limit cropping
/// at either extreme and feather the spare space on tall displays.
fn stage(view: Rect, aspect: f32) -> Rect {
    let width = (view.height() * aspect)
        .clamp(view.width(), view.width() * 1.07)
        .min(view.height() * 2.18);
    let height = width / aspect;
    // Leave the bay number in frame on wide displays.
    let shift = (height - view.height()).max(0.) * 0.31;
    Rect::from_center_size(
        view.right_center() + vec2(-width * 0.5, shift),
        vec2(width, height),
    )
}

pub(super) fn inset(p: &Pen) -> f32 {
    (p.bounds.width() * 0.057).max(46. * p.s)
}

impl Client {
    pub(super) fn wall(&self, pen: &Pen) {
        pen.p.rect_filled(pen.bounds, 0., pen.c.bg);
    }

    pub(super) fn backdrop(&self, pen: &Pen) {
        let (p, r, c) = (&pen.p, pen.bounds, pen.c);
        let Some(texture) = self.reel.as_ref().and_then(|reel| reel.texture.as_ref()) else {
            return;
        };
        let frame = stage(r, texture.aspect_ratio());
        p.image(texture.id(), frame, box_at(0., 0., 1., 1.), C::WHITE);

        let clear = C::TRANSPARENT;
        if frame.top() > r.top() {
            let fade = frame.height() * 0.055;
            let edge = |y| box_at(frame.left(), y, frame.width(), fade);
            gradient(p, edge(frame.top()), c.bg, c.bg, clear, clear);
            gradient(p, edge(frame.bottom() - fade), clear, clear, c.bg, c.bg);
        }

        // Only the navigation side needs to separate from the moving image.
        let margin = match self.page {
            Page::Home => (334. * pen.s).min(r.width() * 0.284),
            Page::Results => 488. * pen.s.min(r.width() / 1320.).min(r.height() / 792.),
            _ => (424. * pen.s).min(r.width() * 0.39),
        };
        let left = (inset(pen) + margin).max(frame.left()).max(r.width() * 0.265);
        let right = (left + frame.width() * 0.146).min(r.right());
        let shade = c.bg.gamma_multiply(0.975);
        let band = |x1, x2| box_at(x1, r.top(), x2 - x1, r.height());
        gradient(p, band(r.left(), left), c.bg, shade, c.bg, shade);
        let mid = (left + right) * 0.5;
        let half = c.bg.gamma_multiply(0.43);
        gradient(p, band(left, mid), shade, half, shade, half);
        gradient(p, band(mid, right), half, clear, half, clear);
    }

    fn wordmark(p: &Pen, at: egui::Pos2, size: f32) -> Rect {
        let width = size * 2.26;
        let logo = Rect::from_center_size(at + vec2(width * 0.5, 0.), vec2(width, width));
        p.art.logo(&p.p, logo);
        p.text(
            logo.right_center() + vec2(size * 0.58, 0.),
            Align2::LEFT_CENTER,
            "W22NDC",
            display(size),
            p.c.text,
        )
    }

    pub(super) fn header(&mut self, ui: &mut Ui, pen: &Pen) -> Rect {
        let (c, s, r) = (pen.c, pen.s, pen.bounds);
        let x = inset(pen);
        let y = 40. * s;
        let size = 34. * s;
        let tool = |id: &str, at: f32, icon: &str, hint: &str| {
            let r = centred(at, y, size);
            let response = pen.hit(ui, id, r, true).on_hover_text(hint);
            pen.paint_button(r, Kind::Normal, response.hovered());
            pen.icon(icon, r.center(), 19. * s, c.text);
            response.clicked()
        };
        let mut left = x;
        if self.page != Page::Home {
            if tool("back", x + size * 0.5, "back", "Назад") {
                self.back()
            }
            left = Self::wordmark(pen, pos2(x + size + 22. * s, y), 13. * s).right();
            if self.reel.is_none() {
                pen.line(pos2(x, 74. * s), pos2(r.width() - x, 74. * s), c.rule);
            }
        }
        let right = r.width() - x - size * 0.5;
        if tool("top-options", right, "gear", "Настройки") {
            if self.page.preferences() {
                if !self.updates.installing() {
                    self.updates.leave();
                    self.page = Page::Settings
                }
            } else {
                self.push(Page::Settings)
            }
        }
        let (icon, hint) = if c.light {
            ("moon", "Тёмная тема")
        } else {
            ("sun", "Светлая тема")
        };
        if tool("top-theme", right - 44. * s, icon, hint) {
            self.profile.light = !self.profile.light;
            self.save()
        }
        let title = self.profile.name.clone();
        let width = (pen
            .p
            .layout_no_wrap(title.clone(), bold(13. * s), c.text)
            .size()
            .x
            + 47. * s)
            .clamp(86. * s, 215. * s);
        let profile = box_at(right - 71. * s - width, y - size * 0.5, width, size);
        if pen.button(ui, "top-profile", profile, "user", &title, Kind::Normal) {
            self.connect.name = title;
            self.push(Page::Profile)
        }
        Rect::from_min_max(
            pos2(left + 16. * s, y - 32. * s),
            pos2(profile.left() - 16. * s, y + 32. * s),
        )
    }

    fn film_controls(&mut self, ui: &Ui, pen: &Pen, floor: f32) {
        let (s, r) = (pen.s, pen.bounds);
        let right = r.right() - inset(pen);
        let full = centred(right - 18. * s, floor, 36. * s);
        let tag = box_at(right - 231. * s, floor - 18. * s, 187. * s, 36. * s);
        let large = pen
            .hit(
                ui,
                "view-film",
                Rect::from_min_max(pos2(r.width() * 0.40, 82. * s), pos2(r.right(), floor - 40. * s)),
                true,
            )
            .on_hover_text("Смотреть во всё окно");
        let change = pen
            .hit(ui, "switch-film", tag, true)
            .on_hover_text(if self.studio_day() {
                "Показать «Ночной поиск»"
            } else {
                "Показать сборщика в ангаре"
            });
        let play = pen
            .hit(ui, "play-film", full, true)
            .on_hover_text("Смотреть с начала");
        pen.paint_button(tag, Kind::Normal, change.hovered());
        pen.paint_button(full, Kind::Normal, play.hovered() || large.hovered());
        let (icon, name) = if self.studio_day() {
            ("sun", "Ангар 04")
        } else {
            ("moon", "Ночной поиск")
        };
        pen.icon(icon, tag.left_center() + vec2(20. * s, 0.), 18. * s, pen.c.soft);
        pen.text(
            tag.left_center() + vec2(40. * s, 0.),
            Align2::LEFT_CENTER,
            name,
            bold(14. * s),
            pen.c.text,
        );
        pen.icon(
            "loop",
            tag.right_center() - vec2(20. * s, 0.),
            17. * s,
            pen.c.soft,
        );
        pen.icon("play", full.center(), 18. * s, pen.c.text);
        if change.clicked() {
            self.profile.studio_day = !self.studio_day();
            self.night_unavailable = false;
            self.save();
        } else if (large.clicked() || play.clicked())
            && let Some(r) = &mut self.reel
        {
            if play.clicked() || self.profile.reduced {
                r.restart();
            }
            self.cinema = true;
        }
    }

    pub(super) fn cinema(&mut self, ui: &Ui, pen: &Pen) {
        pen.p.rect_filled(pen.bounds, 0., C::BLACK);
        if let Some(texture) = self.reel.as_ref().and_then(|r| r.texture.as_ref()) {
            let width = pen
                .bounds
                .width()
                .min(pen.bounds.height() * texture.aspect_ratio());
            let frame =
                Rect::from_center_size(pen.bounds.center(), vec2(width, width / texture.aspect_ratio()));
            pen.p.image(
                texture.id(),
                frame,
                Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                C::WHITE,
            );
        }
        let close = ui.input(|i| {
            i.key_pressed(Key::Escape) || i.pointer.primary_clicked() || i.pointer.secondary_clicked()
        });
        if close {
            self.cinema = false;
        } else {
            let now = Instant::now();
            if ui.input(|i| i.pointer.delta().length_sq() > 0.0) {
                self.film_hint = Some(now)
            }
            if self.film_hint.is_none() {
                self.film_hint = Some(now)
            }
            if self.film_hint.is_some_and(|t| t.elapsed().as_millis() < 1850) {
                let r = Rect::from_center_size(
                    pen.bounds.right_top() + vec2(-100., 42.) * pen.s,
                    vec2(154., 33.) * pen.s,
                );
                pen.p.rect_filled(r, 5. * pen.s, C::from_black_alpha(167));
                pen.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    "Esc    К меню",
                    bold(13.5 * pen.s),
                    C::WHITE,
                );
            } else {
                ui.ctx().set_cursor_icon(egui::CursorIcon::None);
            }
        }
        self.last = Instant::now();
    }

    pub(super) fn home(&mut self, ui: &mut Ui, pen: &Pen) {
        let (c, r, s) = (pen.c, pen.bounds, pen.s);
        let x = inset(pen);
        let y = r.center().y - 245. * s;
        let width = (334. * s).min(r.width() * 0.284);
        let floor = r.bottom() - 42. * s;
        let row_at = |offset, height| box_at(x, y + offset * s, width, height * s);
        Self::wordmark(pen, pos2(x, y + 6. * s), 18. * s);
        pen.headline(row_at(36., 70.), "Stand-alone", 52. * s);
        pen.left(
            row_at(107., 27.),
            "Полное уничтожение  ·  2–4 стороны",
            font(15. * s),
            c.soft,
        );
        let rows = [
            ("plus", "Создать матч", Page::Create),
            ("join", "Подключиться", Page::Connect),
            ("grid", "Пресеты", Page::Presets),
            ("ai", "Нейросеть", Page::Assistant),
            ("gear", "Настройки", Page::Settings),
            ("clock", "Повторы", Page::Replays),
            ("save", "Сохранения", Page::Saves),
        ];
        // Stable widget IDs for shortcuts and accessibility across menu changes.
        for (index, i) in [0usize, 1, 6, 2, 3, 4, 5].into_iter().enumerate() {
            let (ic, text, page) = rows[i];
            let first = i == 0;
            let row = row_at(
                153. + 44. * index as f32 + if first { 0. } else { 12. },
                if first { 50. } else { 42. },
            );
            let response = pen.hit(ui, ("row", i), row, true);
            let hot = response.hovered() || response.has_focus();
            let shift = if self.profile.reduced {
                0.
            } else {
                ui.ctx()
                    .animate_bool_with_time(response.id.with("focus"), hot, 0.085)
            } * 5.
                * s;
            let ink = if first { c.action } else { c.text };
            if first {
                pen.paint_button(row, Kind::Primary, hot);
            } else if hot {
                pen.p.rect_filled(row, 1.5 * s, c.raised);
                pen.p.rect_filled(
                    box_at(row.left(), row.top() + 10. * s, 2. * s, row.height() - 20. * s),
                    0.,
                    c.brand,
                );
            }
            pen.icon(
                ic,
                row.left_center() + vec2(25. * s, 0.),
                20. * s,
                if first || hot { ink } else { c.soft },
            );
            pen.text(
                row.left_center() + vec2(52. * s, 0.),
                Align2::LEFT_CENTER,
                text,
                bold(if first { 18. } else { 17. } * s),
                ink,
            );
            if first || hot {
                pen.icon(
                    "next",
                    row.right_center() - vec2(25. * s - shift, 0.),
                    20. * s,
                    ink,
                );
            }
            if response.clicked() {
                if page == Page::Saves {
                    self.request(Request::Saves);
                }
                if page == Page::Replays {
                    self.request(Request::Library);
                }
                if page == Page::Create {
                    self.connect.local = !self.online
                }
                self.push(page)
            }
        }
        let exit = box_at(x, y + 488. * s, 111. * s, 36. * s);
        if pen.button(ui, "exit", exit, "power", "Выйти", Kind::Quiet) {
            self.quit = true
        }
        let version = format!(
            "Ядро {}  ·  Клиент {}",
            w22_protocol::VERSION,
            w22_protocol::CLIENT_VERSION
        );
        let mark = pen.text(
            pos2(x, floor),
            Align2::LEFT_CENTER,
            version,
            mono(13. * s),
            c.soft,
        );
        if pen.button(
            ui,
            "patch",
            box_at(mark.right() + 16. * s, floor - 17. * s, 147. * s, 34. * s),
            "redo",
            "Обновления",
            Kind::Normal,
        ) {
            self.push(Page::Updates)
        }
        self.film_controls(ui, pen, floor);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn film_keeps_its_aspect_and_right_anchor() {
        for (width, height) in [
            (960., 600.),
            (1024., 768.),
            (1920., 1080.),
            (3440., 1440.),
            (3840., 1080.),
        ] {
            let r = box_at(0., 0., width, height);
            let frame = stage(r, 16. / 9.);
            assert!((frame.aspect_ratio() - 16. / 9.).abs() < 0.001);
            assert!((frame.right() - r.right()).abs() < 0.1);
            assert!((frame.top() + frame.height() * 0.06) >= r.top());
            assert!((frame.top() + frame.height() * 0.82) <= r.bottom());
            assert!(frame.left() + frame.width() * 0.38 > 0.33 * width);
        }
    }
}
