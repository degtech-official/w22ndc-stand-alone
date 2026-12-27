use anyhow::Result;
use egui::{
    Align2, Color32 as C, Context, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Id, Mesh,
    Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2,
    vec2,
};
mod art;
pub use art::Art;

pub const fn rgb(v: u32) -> C {
    C::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub const DARK: C = rgb(0x111416);
pub const STEEL: C = rgb(0x202529);
pub const TITANIUM: C = rgb(0x41494d);
pub const SILVER: C = rgb(0x929fa6);
pub const WHITE: C = rgb(0xe9edeb);
pub const SIGNAL: C = rgb(0xff3030);

// Side and map symbols are independent of the command surface.
pub const BLUE: C = rgb(0x71e0ff);
pub const GREEN: C = rgb(0x6aebbb);
pub const AMBER: C = rgb(0xffc475);
pub const RED: C = rgb(0xff807b);
pub const TEAM: [C; 4] = [BLUE, RED, GREEN, AMBER];
// Symbols follow the seat even when the player chooses another colour.
pub const SIDE_ICON: [&str; 4] = ["plus", "x", "box", "flag"];
pub fn box_at(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect::from_min_size(pos2(x, y), vec2(w, h))
}
pub fn centred(x: f32, y: f32, size: f32) -> Rect {
    Rect::from_center_size(pos2(x, y), vec2(size, size))
}
pub fn font(size: f32) -> FontId {
    FontId::proportional(size)
}
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("strong".into()))
}
pub fn title(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("display".into()))
}
pub fn display(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("brand".into()))
}
pub fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

pub fn setup(ctx: &Context) {
    let mut fonts = FontDefinitions::empty();
    let mut add = |name: &str, family: FontFamily, bytes: &'static [u8]| {
        fonts
            .font_data
            .insert(name.to_owned(), FontData::from_static(bytes).into());
        fonts.families.insert(family, vec![name.to_owned()]);
    };
    add(
        "Golos",
        FontFamily::Proportional,
        include_bytes!("../../../assets/type/Golos-500.ttf"),
    );
    add(
        "Golos 680",
        FontFamily::Name("strong".into()),
        include_bytes!("../../../assets/type/Golos-680.ttf"),
    );
    add(
        "Golos 850",
        FontFamily::Name("display".into()),
        include_bytes!("../../../assets/type/Golos-850.ttf"),
    );
    add(
        "Unbounded 700",
        FontFamily::Name("brand".into()),
        include_bytes!("../../../assets/type/Unbounded-700.ttf"),
    );
    add(
        "Plex",
        FontFamily::Monospace,
        include_bytes!("../../../assets/type/IBMPlexMono-Regular.ttf"),
    );
    ctx.set_fonts(fonts);
    for (theme, light) in [(egui::Theme::Light, true), (egui::Theme::Dark, false)] {
        ctx.style_mut_of(theme, |style| Palette::new(light).apply(style));
    }
    ctx.options_mut(|opt| {
        opt.zoom_with_keyboard = false;
        opt.max_passes = std::num::NonZeroUsize::new(1).unwrap()
    });
}
pub fn bitmap(bytes: &[u8]) -> Result<egui::ColorImage> {
    let img = image::load_from_memory(bytes)?.into_rgba8();
    Ok(egui::ColorImage::from_rgba_unmultiplied(
        [img.width() as usize, img.height() as usize],
        &img,
    ))
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: C,
    pub panel: C,
    pub field: C,
    pub control: C,
    pub raised: C,
    pub focused: C,
    pub border: C,
    pub rule: C,
    pub text: C,
    pub soft: C,
    pub muted: C,
    pub accent: C,
    pub brand: C,
    pub action: C,
    pub good: C,
    pub amber: C,
    pub red: C,
    pub light: bool,
}
impl Palette {
    pub fn new(light: bool) -> Self {
        if light {
            Self {
                bg: WHITE,
                panel: rgb(0xf9faf9),
                field: rgb(0xe4e8e6),
                control: C::WHITE,
                raised: rgb(0xdce1df),
                focused: rgb(0xd5dcda),
                border: rgb(0xb7bfbb),
                rule: rgb(0xd2d8d5),
                text: DARK,
                soft: TITANIUM,
                muted: rgb(0x505c60),
                accent: rgb(0x222a2e),
                brand: SIGNAL,
                action: DARK,
                good: rgb(0x00614b),
                amber: rgb(0x834500),
                red: rgb(0x9b2622),
                light,
            }
        } else {
            Self {
                bg: DARK,
                panel: STEEL,
                field: rgb(0x181c1e),
                control: rgb(0x2a3033),
                raised: rgb(0x303639),
                focused: rgb(0x2d3337),
                border: TITANIUM,
                rule: rgb(0x343b3e),
                text: WHITE,
                soft: rgb(0xc0c9cb),
                muted: SILVER,
                accent: WHITE,
                brand: SIGNAL,
                action: DARK,
                good: GREEN,
                amber: AMBER,
                red: rgb(0xff9f91),
                light,
            }
        }
    }

    // Tooltips, text selection and accessibility widgets share the painted UI palette.
    fn apply(self, style: &mut egui::Style) {
        let v = &mut style.visuals;
        v.window_corner_radius = 6.into();
        v.window_fill = self.panel;
        v.panel_fill = self.bg;
        v.window_stroke = Stroke::new(1., self.border);
        v.faint_bg_color = self.panel;
        v.extreme_bg_color = self.field;
        v.override_text_color = Some(self.text);
        v.weak_text_color = Some(self.soft);
        v.widgets.noninteractive.fg_stroke.color = self.text;
        v.widgets.noninteractive.bg_stroke.color = self.rule;
        v.hyperlink_color = self.accent;
        v.warn_fg_color = self.amber;
        v.error_fg_color = self.red;
        v.selection.bg_fill = if self.light { rgb(0xc4cccc) } else { TITANIUM };
        v.selection.stroke = Stroke::new(1., self.text);
        v.text_cursor.stroke = Stroke::new(1.5, self.text);
        style.animation_time = 0.095;
        style.text_styles.insert(egui::TextStyle::Body, font(14.));
    }
}

pub struct Pen<'a> {
    pub art: &'a Art,
    pub c: Palette,
    pub p: Painter,
    pub bounds: Rect,
    pub s: f32,
}
#[derive(Copy, Clone, PartialEq, Eq)]
pub enum Kind {
    Normal,
    Primary,
    Quiet,
    Active,
    Danger,
    Disabled,
}
impl<'a> Pen<'a> {
    pub fn new(ui: &Ui, art: &'a Art, light: bool, scale: f32) -> Self {
        let bounds = ui.max_rect();
        let s = (bounds.width() / 1480.)
            .min(bounds.height() / 864.)
            .clamp(0.73, 2.)
            * scale;
        Self {
            art,
            c: Palette::new(light),
            p: ui.painter().clone(),
            bounds,
            s,
        }
    }
    pub fn clip(&self, r: Rect) -> Self {
        Self {
            art: self.art,
            c: self.c,
            p: self.p.with_clip_rect(r),
            bounds: self.bounds,
            s: self.s,
        }
    }
    pub fn card(&self, r: Rect) {
        self.p.rect(
            r,
            7. * self.s,
            self.c.panel,
            Stroke::new(1., self.c.border),
            StrokeKind::Inside,
        );
    }
    pub fn text(&self, at: Pos2, anchor: Align2, t: impl ToString, face: FontId, color: C) -> Rect {
        self.p.text(at, anchor, t, face, color)
    }
    pub fn left(&self, r: Rect, t: impl ToString, face: FontId, color: C) -> Rect {
        self.p
            .with_clip_rect(r)
            .text(r.left_center(), Align2::LEFT_CENTER, t, face, color)
    }
    pub fn headline(&self, r: Rect, label: &str, size: f32) {
        let fit = |size| {
            self.p
                .layout_no_wrap(label.to_owned(), display(size), self.c.text)
        };
        let mut line = fit(size);
        if line.size().x > r.width() {
            line = fit(size * r.width() / line.size().x * 0.985);
        }
        let at = Align2::LEFT_CENTER.anchor_size(r.left_center(), line.size()).min;
        self.p.with_clip_rect(r).galley(at, line, self.c.text);
    }
    // Expose the original name in a tooltip if the final glyph did not fit.
    pub fn fitted_left(&self, r: Rect, label: String, face: FontId, color: C) -> bool {
        let mut line = egui::text::LayoutJob::simple_singleline(label, face, color);
        line.wrap = egui::text::TextWrapping::truncate_at_width(r.width());
        let text = self.p.layout_job(line);
        let short = text.elided;
        let at = Align2::LEFT_CENTER.anchor_size(r.left_center(), text.size()).min;
        self.p.with_clip_rect(r).galley(at, text, color);
        short
    }
    pub fn right(&self, r: Rect, t: impl ToString, face: FontId, color: C) -> Rect {
        self.p
            .with_clip_rect(r)
            .text(r.right_center(), Align2::RIGHT_CENTER, t, face, color)
    }
    pub fn icon(&self, k: &str, at: Pos2, w: f32, c: C) {
        self.art
            .icon(&self.p, k, Rect::from_center_size(at, vec2(w, w)), c);
    }
    // The symbol belongs to the side. Paint is chosen independently in the room.
    pub fn side_mark(&self, at: Pos2, radius: f32, side: usize, paint: usize) {
        let (Some(symbol), Some(&tint)) = (SIDE_ICON.get(side), TEAM.get(paint)) else {
            return;
        };
        self.p
            .circle(at, radius, tint, Stroke::new((radius * 0.075).max(0.8), DARK));
        self.icon(symbol, at, radius * 1.48, DARK);
    }
    pub fn line(&self, a: Pos2, b: Pos2, c: C) {
        self.p.line_segment([a, b], (1., c));
    }
    pub fn label(&self, r: Rect, label: &str, c: C) {
        self.p.rect_filled(r, 4. * self.s, c.gamma_multiply(0.09));
        self.text(r.center(), Align2::CENTER_CENTER, label, bold(12.5 * self.s), c);
    }
    pub fn hit(
        &self,
        ui: &Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        r: Rect,
        enabled: bool,
    ) -> Response {
        let r = r.intersect(self.p.clip_rect());
        let res = ui.interact(
            r,
            Id::unique(id),
            if enabled { Sense::click() } else { Sense::hover() },
        );
        if enabled {
            // Custom controls bypass egui's default keyboard focus painting.
            if res.has_focus() && r.is_positive() {
                self.p.rect_stroke(
                    r.expand(self.s),
                    6. * self.s,
                    Stroke::new((1.5 * self.s).max(1.25), self.c.text),
                    StrokeKind::Outside,
                );
            }
            res.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            res
        }
    }
    pub fn list_row(&self, row: Rect, selected: bool, hot: bool) {
        let c = self.c;
        if selected || hot {
            self.p
                .rect_filled(row, 5. * self.s, if selected { c.focused } else { c.raised });
            if selected {
                let edge = box_at(
                    row.left(),
                    row.top() + 5. * self.s,
                    3. * self.s,
                    row.height() - 10. * self.s,
                );
                self.p.rect_filled(edge, self.s, c.brand);
            }
        } else {
            self.line(row.left_bottom(), row.right_bottom(), c.rule);
        }
    }
    pub fn paint_button(&self, r: Rect, k: Kind, hot: bool) {
        let c = self.c;
        let (bg, line) = match k {
            Kind::Primary => (c.brand, if hot { c.text } else { c.brand }),
            Kind::Quiet if !hot => (C::TRANSPARENT, C::TRANSPARENT),
            Kind::Active => (if hot { c.raised } else { c.focused }, c.border),
            Kind::Danger => (c.red.gamma_multiply(if hot { 0.15 } else { 0.07 }), c.red),
            Kind::Disabled => (c.field, c.rule),
            _ if hot => (c.raised, c.muted),
            _ => (c.control, c.border),
        };
        let radius = (5. * self.s).min(r.height() * 0.18);
        self.p
            .rect(r, radius, bg, Stroke::new(1., line), StrokeKind::Inside);
        if k == Kind::Active {
            let rule = box_at(
                r.left() + radius,
                r.bottom() - 3. * self.s,
                (r.width() - 2. * radius).max(0.),
                2.5 * self.s,
            );
            self.p.rect_filled(rule, 0., c.brand);
        }
    }
    pub fn ink(&self, k: Kind) -> C {
        let c = self.c;
        match k {
            Kind::Primary => c.action,
            Kind::Danger => c.red,
            Kind::Quiet => c.soft,
            Kind::Disabled => c.muted,
            Kind::Active => c.accent,
            _ => c.text,
        }
    }
    pub fn button(
        &self,
        ui: &Ui,
        id: impl std::hash::Hash + std::fmt::Debug,
        r: Rect,
        ic: &str,
        label: &str,
        k: Kind,
    ) -> bool {
        let res = self.hit(ui, id, r, k != Kind::Disabled);
        self.paint_button(r, k, res.hovered());
        let ink = self.ink(k);
        let size = (r.height() * 0.415).clamp(11.5 * self.s, 15.5 * self.s);
        if label.is_empty() {
            self.icon(ic, r.center(), size * 1.35, ink);
        } else {
            let measure = |size| self.p.layout_no_wrap(label.to_string(), bold(size), ink);
            let mut galley = measure(size);
            let factor = if ic.is_empty() { 0. } else { 1.78 };
            let limit = (r.width() - 12. * self.s).max(0.);
            let fit = (limit / (galley.size().x + factor * size).max(1.)).min(1.);
            let size = if fit < 1. {
                let smaller = (size * fit * 0.99).max(size.min(12. * self.s));
                galley = measure(smaller);
                smaller
            } else {
                size
            };
            let extra = size * factor;
            let x = (r.center().x - (galley.size().x + extra) * 0.5).max(r.left() + 6. * self.s);
            if !ic.is_empty() {
                self.icon(ic, pos2(x + size * 0.68, r.center().y), size * 1.35, ink)
            }
            if galley.size().x + extra > limit {
                let text = Rect::from_min_max(pos2(x + extra, r.top()), r.max - vec2(6. * self.s, 0.));
                self.fitted_left(text, label.to_owned(), bold(size), ink);
                res.clone().on_hover_text(label);
            } else {
                self.p.with_clip_rect(r.shrink(2.)).galley(
                    pos2(x + extra, r.center().y - galley.size().y * 0.5),
                    galley,
                    ink,
                );
            }
        }
        res.clicked() && k != Kind::Disabled
    }
    pub fn bar(&self, r: Rect, ratio: f32, color: C) {
        self.p.rect_filled(r, 1., self.c.field);
        if ratio > 0. {
            self.p.rect_filled(
                box_at(r.min.x, r.min.y, r.width() * ratio.min(1.), r.height()),
                1.,
                color,
            );
        }
    }
}

pub fn gradient(p: &Painter, r: Rect, tl: C, tr: C, bl: C, br: C) {
    let mut mesh = Mesh::default();
    for (a, c) in [
        (r.left_top(), tl),
        (r.right_top(), tr),
        (r.left_bottom(), bl),
        (r.right_bottom(), br),
    ] {
        mesh.colored_vertex(a, c);
    }
    mesh.indices.extend([0, 1, 2, 2, 1, 3]);
    p.add(Shape::mesh(mesh));
}

#[cfg(test)]
mod tests {
    use super::*;

    fn contrast(a: C, b: C) -> f32 {
        let luminance = |c: C| {
            let rgba = egui::Rgba::from(c);
            0.2126 * rgba.r() + 0.7152 * rgba.g() + 0.0722 * rgba.b()
        };
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn small_text_keeps_contrast_in_both_themes() {
        for c in [Palette::new(true), Palette::new(false)] {
            assert!(contrast(c.action, c.brand) >= 4.5);
            for surface in [c.bg, c.panel, c.field, c.control, c.raised, c.focused] {
                for ink in [c.text, c.soft, c.muted, c.accent, c.good, c.red, c.amber] {
                    assert!(contrast(ink, surface) >= 4.5, "{ink:?} on {surface:?}");
                }
            }
            assert!(!TEAM.contains(&c.brand));
        }
        for tint in TEAM {
            assert!(contrast(DARK, tint) >= 4.5);
        }
    }
}
