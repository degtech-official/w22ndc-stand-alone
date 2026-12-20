//! The menu plays a 24 fps Motion JPEG plate. Only the visible plate has
//! a decoder. Slow frames are skipped instead of delaying input or the match.
use anyhow::{Context, Result, bail};
use crossbeam_channel::{Receiver, Sender, bounded};
use egui::{ColorImage, Context as UiContext, TextureHandle, TextureOptions};
use image::ImageFormat;
use std::{
    fs,
    path::{Path, PathBuf},
    thread,
    time::Instant,
};

pub const FPS: f64 = 24.0;

pub struct Reel {
    pub name: &'static str,
    want: Sender<u64>,
    frames: Receiver<Result<ColorImage>>,
    epoch: Option<Instant>,
    pending: bool,
    last: u64,
    pub texture: Option<TextureHandle>,
    pub error: Option<String>,
}

fn index(bytes: &[u8]) -> Result<Vec<&[u8]>> {
    let mut frames = Vec::new();
    let mut start = 0;
    for (i, pair) in bytes.windows(2).enumerate() {
        if pair == [0xff, 0xd9] {
            let frame = &bytes[start..i + 2];
            if !frame.starts_with(&[0xff, 0xd8]) {
                bail!("Invalid studio film")
            }
            frames.push(frame);
            start = i + 2;
        }
    }
    if frames.is_empty() || start != bytes.len() {
        bail!("Incomplete studio film")
    }
    Ok(frames)
}

fn player(path: PathBuf, requests: Receiver<u64>, send: Sender<Result<ColorImage>>) {
    let play = || -> Result<()> {
        let bytes = fs::read(&path).with_context(|| path.display().to_string())?;
        let frames = index(&bytes)?;
        while let Ok(n) = requests.recv() {
            let jpeg = frames[n as usize % frames.len()];
            let frame = image::load_from_memory_with_format(jpeg, ImageFormat::Jpeg)?.into_rgba8();
            let size = [frame.width() as usize, frame.height() as usize];
            if send
                .send(Ok(ColorImage::from_rgba_unmultiplied(size, &frame)))
                .is_err()
            {
                break;
            }
        }
        Ok(())
    };
    if let Err(e) = play() {
        let _ = send.send(Err(e));
    }
}

impl Reel {
    pub fn open(root: &Path, name: &'static str) -> Result<Self> {
        let path = root.join("menu").join(format!("{name}.mjpeg"));
        let (want, requests) = bounded(1);
        let (output, frames) = bounded(1);
        thread::Builder::new()
            .name("Studio".into())
            .spawn(move || player(path, requests, output))?;
        let _ = want.send(0);
        Ok(Self {
            name,
            want,
            frames,
            epoch: None,
            pending: true,
            last: 0,
            texture: None,
            error: None,
        })
    }
    pub fn poll(&mut self, ctx: &UiContext, still: bool) {
        if let Ok(frame) = self.frames.try_recv() {
            self.pending = false;
            match frame {
                Err(e) => self.error = Some(e.to_string()),
                Ok(image) => {
                    self.epoch.get_or_insert_with(Instant::now);
                    if let Some(texture) = self.texture.as_mut() {
                        texture.set(image, TextureOptions::LINEAR);
                    } else {
                        self.texture = Some(ctx.load_texture(self.name, image, TextureOptions::LINEAR));
                    }
                }
            }
        }
        if self.pending || self.error.is_some() || still {
            return;
        }
        if let Some(epoch) = self.epoch {
            let frame = (epoch.elapsed().as_secs_f64() * FPS).floor() as u64;
            if frame != self.last && self.want.try_send(frame).is_ok() {
                self.last = frame;
                self.pending = true;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    #[test]
    fn rejects_truncated_frames() {
        assert!(super::index(&[255, 216, 255]).is_err());
        let img = [255, 216, 255, 217, 255, 216, 255, 217];
        assert_eq!(super::index(&img).unwrap().len(), 2);
    }
}
