use super::*;
use egui::{Color32 as C, Mesh, Pos2, Shape, Vec2, epaint::Vertex};
use std::f32::consts::PI;
fn pill(center: Pos2, half: f32, radius: f32, angle: f32, n: usize) -> Vec<Pos2> {
    let (sin, cos) = angle.sin_cos();
    let arc = PI * radius;
    let length = 2. * arc + 4. * half;
    (0..n)
        .map(|i| {
            let d = i as f32 * length / n as f32;
            let (x, y) = if d < arc {
                let a = d / radius - PI * 0.5;
                (half + a.cos() * radius, a.sin() * radius)
            } else if d < arc + 2. * half {
                (half - (d - arc), radius)
            } else if d < 2. * arc + 2. * half {
                let a = (d - arc - 2. * half) / radius + PI * 0.5;
                (-half + a.cos() * radius, a.sin() * radius)
            } else {
                (-half + (d - 2. * arc - 2. * half), -radius)
            };
            center + vec2(cos * x - sin * y, sin * x + cos * y)
        })
        .collect()
}
fn plus(p: &egui::Painter, at: Pos2, n: f32, w: f32, col: C) {
    for axis in [Vec2::X, Vec2::Y] {
        p.line_segment([at - axis * n, at + axis * n], (w, col));
    }
}
impl Client {
    pub(super) fn wall(&self, pen: &Pen) {
        let r = pen.bounds;
        let p = &pen.p;
        let c = pen.c;
        let s = pen.s;
        let (w, h) = (r.width(), r.height());
        let shade = if c.light { rgb(0xdce9fa) } else { rgb(0x0a214b) };
        let end = if c.light { rgb(0xc9f0ff) } else { rgb(0x0d4c81) };
        gradient(p, r, shade, c.right, c.bg, end);
        let tint = if c.light { rgb(0x276493) } else { rgb(0x5ca9ff) };
        let step = 96. * s;
        for i in 0..=(h / step) as usize {
            for j in 0..=(w / step) as usize {
                let a = pos2(w * 0.048 + step * j as f32, h * 0.163 + step * i as f32);
                plus(
                    p,
                    a,
                    3. * s,
                    1.,
                    tint.gamma_multiply(if (i + 2 * j) % 5 == 0 { 0.4 } else { 0.24 }),
                );
            }
        }
        let count = 32;
        for k in 0..count {
            let t = k as f32 / (count - 1) as f32;
            let points = (0..=96)
                .map(|n| {
                    let a = n as f32 / 96.;
                    let x = a * w;
                    let y = if t < 0.56 {
                        let m = t / 0.56;
                        h * ((1. - m) * (0.673 + 0.225 * (a * 4.85 - 0.52).sin())
                            + m * (0.39 + 0.533 * (a * 4.4 - 0.12).sin()))
                    } else {
                        h * (0.96 - 0.36 * a * a * a + 0.04 * (a * 6. - 2.).cos() + (t - 0.56) * (0.5 - a))
                    };
                    pos2(x, y)
                })
                .collect::<Vec<_>>();
            p.add(Shape::line(
                points,
                Stroke::new(
                    0.82 * s,
                    tint.gamma_multiply(if k % 8 == 0 { 0.21 } else { 0.105 }),
                ),
            ));
        }
    }

    pub(super) fn header(&mut self, ui: &mut Ui, pen: &Pen) {
        let (c, s, r) = (pen.c, pen.s, pen.bounds);
        let x = r.width() * 0.035;
        let y = 40. * s;
        let mut left = x;
        let size = 30. * s;
        if self.page != Page::Home {
            if pen.button(
                ui,
                "back",
                centred(x + size * 0.5, y, size),
                "back",
                "",
                Kind::Normal,
            ) {
                self.back()
            }
            left += size + 16. * s;
        }
        let logo = box_at(left, y - 12. * s, 26. * s, 24. * s);
        pen.p
            .image(pen.art.logo.id(), logo, box_at(0., 0., 1., 1.), C::WHITE);
        pen.text(
            pos2(logo.right() + 5. * s, y),
            Align2::LEFT_CENTER,
            "W22NDC",
            title(13. * s),
            c.text,
        );
        pen.line(
            pos2(x, 74. * s),
            pos2(r.width() - x, 74. * s),
            c.border.gamma_multiply(0.68),
        );
        let right = r.width() - x - size * 0.5;
        if pen.button(
            ui,
            "top-options",
            centred(right, y, size),
            "gear",
            "",
            Kind::Normal,
        ) {
            if self.page.preferences() {
                if !self.updates.installing() {
                    self.updates.leave();
                    self.page = Page::Settings
                }
            } else {
                self.push(Page::Settings)
            }
        }
        if pen.button(
            ui,
            "top-theme",
            centred(right - 43. * s, y, size),
            if c.light { "moon" } else { "sun" },
            "",
            Kind::Normal,
        ) {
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
        if pen.button(
            ui,
            "top-profile",
            box_at(right - 75. * s - width, y - size * 0.5, width, size),
            "user",
            &title,
            Kind::Normal,
        ) {
            self.connect.name = title;
            self.push(Page::Profile)
        }
    }
    pub(super) fn film(&self, pen: &Pen, centre: Pos2, span: f32, scout: bool) {
        let p = &pen.p;
        let s = span / 850.;
        let half = if scout { 0. } else { 172. * s };
        let radius = if scout { 315. * s } else { 249. * s };
        let alpha = if scout { 0. } else { -0.21 };
        let rim = pill(centre, half, radius, alpha, 284);
        p.add(Shape::convex_polygon(rim.clone(), rgb(0x071f3c), Stroke::NONE));
        if let Some(texture) = self.reel.as_ref().and_then(|r| r.texture.as_ref()) {
            let mut mesh = Mesh::with_texture(texture.id());
            let w = if scout { 1040. * s } else { 1050. * s };
            let h = w * texture.aspect_ratio().recip();
            let origin = centre
                - vec2(
                    w * 0.50,
                    h * if self.page == Page::Home && !self.studio_day() {
                        0.50
                    } else {
                        0.46
                    },
                );
            for &at in std::iter::once(&centre).chain(rim.iter()) {
                let delta = at - origin;
                let uv = pos2((delta.x / w).clamp(0., 1.), (delta.y / h).clamp(0., 1.));
                mesh.vertices.push(Vertex {
                    pos: at,
                    uv,
                    color: C::WHITE,
                })
            }
            for i in 0..rim.len() as u32 {
                mesh.indices.extend([0, 1 + i, 1 + (i + 1) % rim.len() as u32])
            }
            p.add(Shape::mesh(mesh));
        }
        let rim = pill(centre, half, radius + 12. * s, alpha, 286);
        p.add(Shape::closed_line(
            rim.clone(),
            Stroke::new(s * 1.6, pen.c.accent),
        ));
        p.add(Shape::line(
            rim[15..46].to_vec(),
            Stroke::new(6. * s, pen.c.accent),
        ));
        p.add(Shape::line(
            rim[164..193].to_vec(),
            Stroke::new(6. * s, pen.c.accent),
        ));
        let stars = pill(centre, half, radius + 26. * s, alpha, 244);
        for at in &stars {
            p.circle_filled(*at, 2.4 * s, pen.c.accent.gamma_multiply(0.55));
        }
        p.add(Shape::line(stars[208..222].to_vec(), Stroke::new(2.4 * s, RED)));
        plus(p, stars[211], 9. * s, 2.5 * s, RED);
        if self.page == Page::Home {
            return;
        }
        let tank = self.page == Page::Results;
        let label = if scout {
            "Разведчик XS"
        } else if tank {
            "Тяжёлый танк L"
        } else {
            "M-01    Сборщик M"
        };
        let tag = Rect::from_center_size(
            centre
                + vec2(
                    if scout { 0. } else { 267. * s },
                    if scout { 323. * s } else { 237. * s },
                ),
            vec2(164. * s, 33. * s),
        );
        pen.paint_button(tag, Kind::Normal, false);
        pen.icon(
            if scout {
                "scan"
            } else if tank {
                "trophy"
            } else {
                "plus"
            },
            tag.left_center() + vec2(18. * s, 0.),
            17. * s,
            pen.c.accent,
        );
        pen.text(
            tag.center() + vec2(9. * s, 0.),
            Align2::CENTER_CENTER,
            label,
            bold(13. * s),
            pen.c.text,
        );
    }

    fn film_controls(&mut self, ui: &Ui, pen: &Pen, centre: Pos2, span: f32) {
        let scale = span / 850.;
        let tag = Rect::from_center_size(centre + vec2(235., 238.) * scale, vec2(182., 36.) * scale);
        let full = Rect::from_center_size(tag.right_center() + vec2(26., 0.) * scale, vec2(36., 36.) * scale);
        let large = pen
            .hit(
                ui,
                "view-film",
                Rect::from_center_size(centre, vec2(725., 414.) * scale),
                true,
            )
            .on_hover_text("Смотреть во всё окно");
        let change = pen
            .hit(ui, "switch-film", tag, true)
            .on_hover_text(if self.studio_day() {
                "Показать ночной поиск"
            } else {
                "Показать студийную съёмку"
            });
        let play = pen
            .hit(ui, "play-film", full, true)
            .on_hover_text("Смотреть с начала");
        pen.paint_button(tag, Kind::Normal, change.hovered());
        pen.paint_button(full, Kind::Normal, play.hovered() || large.hovered());
        let (icon, name) = if self.studio_day() {
            ("sun", "Сборщик M-01")
        } else {
            ("moon", "Ночной поиск")
        };
        pen.icon(
            icon,
            tag.left_center() + vec2(21. * scale, 0.),
            17. * scale,
            pen.c.accent,
        );
        pen.text(
            tag.center(),
            Align2::CENTER_CENTER,
            name,
            bold(13.5 * scale),
            pen.c.text,
        );
        pen.icon(
            "chev",
            tag.right_center() - vec2(19. * scale, 0.),
            15. * scale,
            pen.c.soft,
        );
        pen.icon("play", full.center(), 19. * scale, pen.c.accent);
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
                pen.p.rect_filled(r, 17. * pen.s, C::from_black_alpha(167));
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
        let (c, r) = (pen.c, pen.bounds);
        let (w, h) = (r.width(), r.height());
        let s = pen.s;
        let x = w * 0.107;
        let y = h * 0.48 - 190. * s;
        let centre = pos2(w * 0.638, h * 0.5);
        let span = (w * 0.565).min(h * 1.012);
        self.film(pen, centre, span, false);
        self.film_controls(ui, pen, centre, span);
        pen.text(
            pos2(x + 2. * s, y),
            Align2::LEFT_CENTER,
            "W 2 2 N D C",
            bold(12. * s),
            c.accent,
        );
        pen.text(
            pos2(x - 2. * s, y + 49. * s),
            Align2::LEFT_CENTER,
            "Stand-alone",
            title(47. * s),
            c.text,
        );
        pen.text(
            pos2(x, y + 94. * s),
            Align2::LEFT_CENTER,
            "Полное уничтожение  ·  2–4 стороны",
            font(14.5 * s),
            c.soft,
        );
        let rows = [
            ("plus", "Создать матч", Page::Create),
            ("join", "Подключиться", Page::Connect),
            ("grid", "Пресеты", Page::Presets),
            ("ai", "Нейросеть", Page::Assistant),
            ("gear", "Настройки", Page::Settings),
            ("clock", "Повторы", Page::Replays),
        ];
        let width = (286. * s).min(w * 0.226);
        for (i, (ic, text, page)) in rows.into_iter().enumerate() {
            let row = box_at(x, y + (132. + 44. * i as f32) * s, width, 36. * s);
            let k = if i == 0 { Kind::Primary } else { Kind::Normal };
            let response = pen.hit(ui, ("row", i), row, true);
            pen.paint_button(row, k, response.hovered());
            let ink = pen.ink(k);
            pen.icon(ic, row.left_center() + vec2(20. * s, 0.), 16. * s, ink);
            pen.text(
                row.left_center() + vec2(37. * s, 0.),
                Align2::LEFT_CENTER,
                text,
                bold(13.5 * s),
                ink,
            );
            pen.icon("chev", row.right_center() - vec2(16. * s, 0.), 13. * s, ink);
            if response.clicked() {
                if page == Page::Replays {
                    self.request(Request::Library);
                }
                if page == Page::Create {
                    self.connect.local = !self.online
                }
                self.push(page)
            }
        }
        let exit = box_at(x, y + 406. * s, 104. * s, 34. * s);
        if pen.button(ui, "exit", exit, "power", "Выйти", Kind::Quiet) {
            self.quit = true
        }
        let floor = h - 66. * s;
        let a = w * 0.035;
        pen.line(pos2(a, floor), pos2(w - a, floor), c.border);
        pen.icon("signal", pos2(a + 10. * s, floor + 31. * s), 17. * s, c.accent);
        pen.text(
            pos2(a + 28. * s, floor + 31. * s),
            Align2::LEFT_CENTER,
            "Прямое подключение по IP и порту",
            font(12. * s),
            c.soft,
        );
        let label = format!("{}   ·   Обновления", w22_protocol::VERSION);
        if pen.button(
            ui,
            "patch",
            box_at(w - a - 262. * s, floor + 15. * s, 260. * s, 32. * s),
            "redo",
            &label,
            Kind::Normal,
        ) {
            self.push(Page::Updates)
        }
    }
}
