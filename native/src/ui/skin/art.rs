//! Filter HUD strokes at the size the monitor will actually display.
//! Keep all resolutions in one texture so adjacent icons still batch.
use super::{C, Context, Painter, Rect, TextureHandle, TextureOptions, bitmap, box_at, vec2};
use anyhow::Result;
use egui::ColorImage;
use std::collections::BTreeMap;

pub struct Art {
    logo: Sheet,
    symbols: Sheet,
    parts: Sheet,
}

impl Art {
    pub fn new(ctx: &Context) -> Result<Self> {
        Ok(Self {
            logo: Sheet::new(
                ctx,
                "W22NDC",
                include_bytes!("../../../../assets/menu/mark.png"),
                "mark",
                [1, 1],
                false,
            )?,
            symbols: Sheet::new(
                ctx,
                "Symbols",
                include_bytes!("../../../../assets/ui/icons.png"),
                include_str!("../../../../assets/ui/icons.txt"),
                [10, 9],
                true,
            )?,
            parts: Sheet::new(
                ctx,
                "Stock",
                include_bytes!("../../../../assets/ui/parts.png"),
                include_str!("../../../../assets/ui/parts.txt"),
                [8, 7],
                false,
            )?,
        })
    }

    pub fn logo(&self, p: &Painter, r: Rect) {
        self.logo.draw(p, "mark", r, C::WHITE);
    }

    pub fn icon(&self, p: &Painter, key: &str, r: Rect, tint: C) {
        self.symbols.draw(p, key, r, tint);
    }

    pub fn part(&self, p: &Painter, key: &str, r: Rect) {
        let height = r.height().min(r.width() * 96. / 136.);
        let frame = Rect::from_center_size(r.center(), vec2(height * 136. / 96., height));
        self.parts.draw(p, key, frame, C::WHITE);
    }
}

struct Sheet {
    texture: TextureHandle,
    height: f32,
    uv: BTreeMap<&'static str, [Rect; 4]>,
}

impl Sheet {
    fn new(
        ctx: &Context,
        name: &str,
        bytes: &[u8],
        keys: &'static str,
        grid: [usize; 2],
        line_art: bool,
    ) -> Result<Self> {
        let original = bitmap(bytes)?;
        let [w, h] = original.resolution();
        let [cols, rows] = grid;
        // Exact 2:1 box averages never sample across a cell boundary.
        anyhow::ensure!(w % (cols * 8) == 0 && h % (rows * 8) == 0 && keys.lines().count() <= rows * cols);
        let texture = ctx.load_texture(name, pack(&original, line_art), TextureOptions::LINEAR);
        let uv = keys
            .lines()
            .enumerate()
            .map(|(i, key)| {
                let frame = std::array::from_fn(|level| {
                    let (x, y) = origin(w, h, level);
                    let width = (w / cols) >> level;
                    let height = (h / rows) >> level;
                    box_at(
                        (x + (i % cols) * width) as f32 / (w + w / 2) as f32,
                        (y + (i / cols) * height) as f32 / h as f32,
                        width as f32 / (w + w / 2) as f32,
                        height as f32 / h as f32,
                    )
                });
                (key, frame)
            })
            .collect();
        Ok(Self {
            texture,
            height: (h / rows) as f32,
            uv,
        })
    }

    fn draw(&self, p: &Painter, key: &str, r: Rect, tint: C) {
        let Some(frames) = self.uv.get(key) else { return };
        let density = p.pixels_per_point();
        let pixels = vec2((r.width() * density).round(), (r.height() * density).round());
        if pixels.x < 1. || pixels.y < 1. {
            return;
        }
        let level = if self.height > pixels.y * 6. {
            3
        } else if self.height > pixels.y * 3. {
            2
        } else if self.height > pixels.y * 1.5 {
            1
        } else {
            0
        };
        let x = (r.left() * density).round() / density;
        let y = (r.top() * density).round() / density;
        let shape = Rect::from_min_size(egui::pos2(x, y), pixels / density);
        p.image(self.texture.id(), shape, frames[level], tint);
    }
}

// Full sheet on the left. The right column holds 1/2, 1/4 and 1/8.
fn origin(w: usize, h: usize, level: usize) -> (usize, usize) {
    if level == 0 {
        (0, 0)
    } else {
        (w, h - (h >> (level - 1)))
    }
}

fn pack(original: &ColorImage, line_art: bool) -> ColorImage {
    let [w, h] = original.resolution();
    let stride = w + w / 2;
    let mut atlas = ColorImage::filled([stride, h], C::TRANSPARENT);
    // Filter premultiplied colours so transparent edges stay clean.
    let mut sheet = image::RgbaImage::from_raw(w as u32, h as u32, original.as_raw().to_vec()).unwrap();
    for level in 0..4 {
        let (x, y) = origin(w, h, level);
        // A 6 px stroke is only 3/4 of a pixel at this level. Restore
        // one pixel of coverage for the white mask, without changing photos.
        if line_art && level == 3 {
            let bytes: &mut [u8] = sheet.as_mut();
            for channel in bytes {
                *channel = channel.saturating_add(*channel / 3);
            }
        }
        let width = sheet.width() as usize;
        let dest = atlas.as_raw_mut().chunks_exact_mut(4 * stride).skip(y);
        for (row, src) in dest.zip(sheet.as_raw().chunks_exact(4 * width)) {
            row[4 * x..4 * (x + width)].copy_from_slice(src);
        }
        if level < 3 {
            sheet = image::imageops::thumbnail(&sheet, sheet.width() / 2, sheet.height() / 2);
        }
    }
    atlas
}
