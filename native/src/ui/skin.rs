use anyhow::Result;
use egui::{
    Align2, Color32 as C, Context, CursorIcon, FontData, FontDefinitions, FontFamily, FontId, Id, Mesh,
    Painter, Pos2, Rect, Response, Sense, Shape, Stroke, StrokeKind, TextureHandle, TextureOptions, Ui, pos2,
    vec2,
};
use std::collections::BTreeMap;

pub const fn rgb(v: u32) -> C {
    C::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
pub const WHITE: C = rgb(0xf6faff);
pub const BLUE: C = rgb(0x71e0ff);
pub const DARK: C = rgb(0x09234c);
pub const GREEN: C = rgb(0x6aebbb);
pub const AMBER: C = rgb(0xffc475);
pub const RED: C = rgb(0xff807b);
pub const TEAM: [C; 4] = [BLUE, RED, GREEN, AMBER];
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
        "Plex",
        FontFamily::Monospace,
        include_bytes!("../../../assets/type/IBMPlexMono-Regular.ttf"),
    );
    ctx.set_fonts(fonts);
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

pub struct Art {
    pub logo: TextureHandle,
    sheet: TextureHandle,
    parts: TextureHandle,
    labels: BTreeMap<&'static str, Rect>,
    uv: BTreeMap<&'static str, Rect>,
}
impl Art {
    pub fn new(ctx: &Context) -> Result<Self> {
        let logo = ctx.load_texture(
            "W22NDC",
            bitmap(include_bytes!("../../../assets/menu/mark.png"))?,
            TextureOptions::LINEAR,
        );
        let sheet = ctx.load_texture(
            "Symbols",
            bitmap(include_bytes!("../../../assets/ui/icons.png"))?,
            TextureOptions::LINEAR,
        );
        let uv = include_str!("../../../assets/ui/icons.txt")
            .lines()
            .enumerate()
            .map(|(i, k)| {
                let x = (i % 10) as f32 / 10.;
                let y = (i / 10) as f32 / 9.;
                (k, box_at(x, y, 0.1, 1. / 9.))
            })
            .collect();
        let parts = ctx.load_texture(
            "Stock",
            bitmap(include_bytes!("../../../assets/ui/parts.png"))?,
            TextureOptions::LINEAR,
        );
        let labels = include_str!("../../../assets/ui/parts.txt")
            .lines()
            .enumerate()
            .map(|(i, k)| {
                let x = (i % 8) as f32 / 8.;
                let y = (i / 8) as f32 / 7.;
                (k, box_at(x, y, 1. / 8., 1. / 7.))
            })
            .collect();
        Ok(Self {
            logo,
            sheet,
            uv,
            parts,
            labels,
        })
    }
    pub fn icon(&self, p: &Painter, key: &str, r: Rect, tint: C) {
        if let Some(uv) = self.uv.get(key) {
            p.image(self.sheet.id(), r, *uv, tint);
        }
    }
    pub fn part(&self, p: &Painter, key: &str, r: Rect) {
        if let Some(uv) = self.labels.get(key) {
            let height = r.height().min(r.width() * 96. / 136.);
            p.image(
                self.parts.id(),
                Rect::from_center_size(r.center(), vec2(height * 136. / 96., height)),
                *uv,
                C::WHITE,
            );
        }
    }
}

#[derive(Clone, Copy)]
pub struct Palette {
    pub bg: C,
    pub right: C,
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
                bg: rgb(0xeaf2ff),
                right: rgb(0xd0eaff),
                panel: rgb(0xfafdff),
                field: rgb(0xe7f1ff),
                control: C::WHITE,
                raised: rgb(0xdcecff),
                focused: rgb(0xcef3ff),
                border: rgb(0xa6c2e0),
                rule: rgb(0xd0dfef),
                text: rgb(0x092a55),
                soft: rgb(0x33557e),
                muted: rgb(0x516f95),
                accent: rgb(0x0c5588),
                action: WHITE,
                good: rgb(0x00715b),
                amber: rgb(0x985100),
                red: rgb(0xae1c38),
                light,
            }
        } else {
            Self {
                bg: rgb(0x0b2450),
                right: rgb(0x104580),
                panel: rgb(0x102f5e),
                field: rgb(0x081f43),
                control: rgb(0x143865),
                raised: rgb(0x224f82),
                focused: rgb(0x185076),
                border: rgb(0x39608c),
                rule: rgb(0x214874),
                text: WHITE,
                soft: rgb(0xc3d7f0),
                muted: rgb(0xa3bfdc),
                accent: BLUE,
                action: DARK,
                good: GREEN,
                amber: AMBER,
                red: RED,
                light,
            }
        }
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
            15. * self.s,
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
    // Single-line text with a complete final glyph. Callers can expose
    // the original name in a tooltip if it did not fit.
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
    pub fn line(&self, a: Pos2, b: Pos2, c: C) {
        self.p.line_segment([a, b], (1., c));
    }
    pub fn label(&self, r: Rect, label: &str, c: C) {
        self.p.rect_filled(r, r.height() * 0.5, c.gamma_multiply(0.125));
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
            res.on_hover_cursor(CursorIcon::PointingHand)
        } else {
            res
        }
    }
    pub fn paint_button(&self, r: Rect, k: Kind, hot: bool) {
        let c = self.c;
        let (bg, line) = match k {
            Kind::Primary => (
                if hot {
                    if c.light { DARK } else { rgb(0xaceeff) }
                } else {
                    c.accent
                },
                c.accent,
            ),
            Kind::Quiet if !hot => (C::TRANSPARENT, C::TRANSPARENT),
            Kind::Active => (c.focused, c.accent),
            Kind::Danger => (c.red.gamma_multiply(if hot { 0.29 } else { 0.15 }), c.red),
            Kind::Disabled => (c.field, c.rule),
            _ => {
                if hot {
                    (c.raised, c.accent)
                } else {
                    (c.control, c.border)
                }
            }
        };
        self.p
            .rect(r, r.height() * 0.5, bg, Stroke::new(1., line), StrokeKind::Inside);
    }
    pub fn ink(&self, k: Kind) -> C {
        let c = self.c;
        match k {
            Kind::Primary => c.action,
            Kind::Danger => c.red,
            Kind::Quiet => c.soft,
            Kind::Disabled => c.muted.gamma_multiply(0.63),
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
            let size = size * (fit * 0.99).max(0.78);
            if fit < 1. {
                galley = measure(size)
            }
            let extra = size * factor;
            let x = (r.center().x - (galley.size().x + extra) * 0.5).max(r.left() + 6. * self.s);
            if !ic.is_empty() {
                self.icon(ic, pos2(x + size * 0.68, r.center().y), size * 1.35, ink)
            }
            self.p.with_clip_rect(r.shrink(2.)).galley(
                pos2(x + extra, r.center().y - galley.size().y * 0.5),
                galley,
                ink,
            );
        }
        res.clicked() && k != Kind::Disabled
    }
    pub fn bar(&self, r: Rect, ratio: f32, color: C) {
        self.p.rect_filled(r, 5., self.c.field);
        if ratio > 0. {
            self.p.rect_filled(
                box_at(r.min.x, r.min.y, r.width() * ratio.min(1.), r.height()),
                5.,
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
