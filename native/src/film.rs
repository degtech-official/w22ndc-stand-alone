//! One studio loop at a time. Two frames of lookahead hide decode jitter.
//! Disk access and decompression stay off the UI thread.
use anyhow::{Context, Result, ensure};
use crossbeam_channel::{Receiver, Sender, bounded};
use egui::{Color32, ColorImage, Context as UiContext, TextureHandle, TextureOptions};
use std::{
    collections::VecDeque,
    fs::File,
    io::{BufRead, BufReader, Read, Seek, SeekFrom},
    path::{Path, PathBuf},
    thread,
    time::Instant,
};
use zune_jpeg::{
    JpegDecoder, JpegScale,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

pub const FPS: f64 = 24.0;
pub const NIGHT: &str = "night";
pub const NIGHT_FRAMES: usize = 408;
const BUFFER: usize = 2;
const MAX_FRAME: u64 = 5 * 1024 * 1024;
const MAX_COUNT: usize = 24 * 180;

struct Film<R> {
    reader: R,
    length: u64,
    offsets: Vec<u64>,
    packet: Vec<u8>,
    cursor: u64,
}

impl Film<BufReader<File>> {
    fn open(path: &Path) -> Result<Self> {
        let f = File::open(path).with_context(|| path.display().to_string())?;
        let length = f.metadata()?.len();
        ensure!((4..=512 * 1024 * 1024).contains(&length), "Invalid film length");
        Ok(Self::new(BufReader::with_capacity(256 * 1024, f), length))
    }
}
impl<R: BufRead + Seek> Film<R> {
    fn new(reader: R, length: u64) -> Self {
        Self {
            reader,
            length,
            offsets: vec![0],
            packet: Vec::new(),
            cursor: 0,
        }
    }
    fn seek(&mut self, offset: u64) -> Result<()> {
        if self.cursor != offset {
            self.reader.seek(SeekFrom::Start(offset))?;
            self.cursor = offset;
        }
        self.packet.clear();
        Ok(())
    }
    fn next_packet(&mut self) -> Result<()> {
        ensure!(self.offsets.len() <= MAX_COUNT, "Film too long");
        self.seek(*self.offsets.last().unwrap())?;
        // Studio JPEGs have no embedded thumbnails. 0xff inside the entropy
        // stream is escaped, so a bare 0xd9 must not terminate the packet.
        let mut r = self.reader.by_ref().take(MAX_FRAME);
        loop {
            let count = r.read_until(0xd9, &mut self.packet)?;
            ensure!(count > 0, "Incomplete studio film");
            self.cursor += count as u64;
            if self.packet.ends_with(&[0xff, 0xd9]) {
                break;
            }
        }
        ensure!(
            self.packet.starts_with(&[0xff, 0xd8]) && self.cursor <= self.length,
            "Invalid studio film"
        );
        self.offsets.push(self.cursor);
        Ok(())
    }
    fn packet(&mut self, frame: u64) -> Result<&[u8]> {
        while self.offsets.last() != Some(&self.length) {
            let next = self.offsets.len() - 1;
            if frame < next as u64 {
                break;
            }
            self.next_packet()?;
            if next as u64 == frame {
                return Ok(&self.packet);
            }
        }
        let count = self.offsets.len() - 1;
        ensure!(count > 0, "Empty studio film");
        let i = (frame % count as u64) as usize;
        let begin = self.offsets[i];
        let end = self.offsets[i + 1];
        self.seek(begin)?;
        self.packet.resize((end - begin) as usize, 0);
        self.reader.read_exact(&mut self.packet)?;
        self.cursor = end;
        Ok(&self.packet)
    }
}

fn decode(jpeg: &[u8], half: bool) -> Result<ColorImage> {
    let opts = DecoderOptions::default()
        .set_max_width(4096)
        .set_max_height(2304)
        .jpeg_set_out_colorspace(ColorSpace::RGBA)
        .jpeg_set_scale(half.then_some(JpegScale::Half));
    let mut decoder = JpegDecoder::new_with_options(ZCursor::new(jpeg), opts);
    decoder.decode_headers()?;
    let (w, h) = decoder.output_dimensions().context("Film dimensions")?;
    ensure!(
        (1..=4096).contains(&w)
            && (1..=2304).contains(&h)
            && decoder.output_colorspace() == Some(ColorSpace::RGBA),
        "Invalid film format"
    );
    let mut pixels = vec![Color32::TRANSPARENT; w * h];
    decoder.decode_into(bytemuck::cast_slice_mut(&mut pixels))?;
    Ok(ColorImage::new([w, h], pixels))
}

pub fn inspect(root: &Path, name: &str) -> Result<usize> {
    let mut film = Film::open(&root.join("menu").join(format!("{name}.mjpeg")))?;
    let first = decode(film.packet(0)?, false)?.resolution();
    while film.offsets.last() != Some(&film.length) {
        film.next_packet()?;
    }
    let count = film.offsets.len() - 1;
    ensure!(
        count >= 2 && (name != NIGHT || count == NIGHT_FRAMES),
        "Film frame count: {name}"
    );
    for i in [count / 2, count - 1] {
        let jpeg = film.packet(i as u64)?;
        ensure!(decode(jpeg, false)?.resolution() == first, "Film changed size");
        ensure!(
            decode(jpeg, true)?.resolution() == first.map(|s| s.div_ceil(2)),
            "Film preview size"
        );
    }
    Ok(count)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    frame: u64,
    half: bool,
}
fn player(path: PathBuf, requests: Receiver<Request>, send: Sender<Result<ColorImage>>) {
    let play = || -> Result<()> {
        let mut film = Film::open(&path)?;
        while let Ok(req) = requests.recv() {
            #[cfg(debug_assertions)]
            let began = Instant::now();
            let image = decode(film.packet(req.frame)?, req.half)?;
            #[cfg(debug_assertions)]
            if std::env::var_os("W22_TEST_TIMING").is_some() {
                eprintln!("decode {} {}", req.frame, began.elapsed().as_micros());
            }
            if send.send(Ok(image)).is_err() {
                break;
            }
        }
        Ok(())
    };
    if let Err(e) = play() {
        let _ = send.send(Err(e));
    }
}

/// Use the same recording and time base at both sizes. A two-second
/// sample rejects sporadic stalls. Require longer headroom to promote.
#[derive(Default)]
struct PlaybackLoad {
    start: Option<u64>,
    delivered: u64,
    late: u64,
    stable: u8,
    half: bool,
}
impl PlaybackLoad {
    fn present(&mut self, due: u64, req: Request) {
        if self.half != req.half {
            return;
        }
        let Some(start) = self.start else {
            self.start = Some(due);
            return;
        };
        let duration = due.saturating_sub(start);
        self.delivered += 1;
        self.late += u64::from(req.frame + 1 < due);
        if duration < 48 {
            return;
        }
        if duration <= 72 {
            if !self.half {
                self.half = self.delivered * 100 < duration * 88 || self.late * 5 > self.delivered;
            } else if self.delivered * 100 >= duration * 96 && self.late <= 1 {
                self.stable += 1;
                if self.stable >= 6 {
                    self.half = false;
                    self.stable = 0;
                }
            } else {
                self.stable = 0;
            }
        }
        self.start = Some(due);
        self.delivered = 0;
        self.late = 0;
    }
}

pub struct Reel {
    pub name: &'static str,
    want: Sender<Request>,
    frames: Receiver<Result<ColorImage>>,
    epoch: Option<Instant>,
    paused: Option<Instant>,
    pending: VecDeque<Option<Request>>,
    mode: (bool, bool),
    load: PlaybackLoad,
    shown: Option<Request>,
    pub texture: Option<TextureHandle>,
    pub error: Option<String>,
}

impl Reel {
    pub fn open(root: &Path, name: &'static str) -> Result<Self> {
        let path = root.join("menu").join(format!("{name}.mjpeg"));
        let (want, requests) = bounded(BUFFER);
        let (output, frames) = bounded(BUFFER);
        thread::Builder::new()
            .name("Studio".into())
            .spawn(move || player(path, requests, output))?;
        Ok(Self::new(name, want, frames))
    }
    fn new(name: &'static str, want: Sender<Request>, frames: Receiver<Result<ColorImage>>) -> Self {
        Self {
            name,
            want,
            frames,
            epoch: None,
            paused: None,
            pending: VecDeque::with_capacity(BUFFER),
            mode: (false, false),
            load: PlaybackLoad::default(),
            shown: None,
            texture: None,
            error: None,
        }
    }
    pub fn epoch(&self) -> Option<Instant> {
        self.epoch
    }
    pub fn suspend(&mut self) {
        if self.epoch.is_some() {
            self.paused.get_or_insert_with(Instant::now);
        }
    }
    fn abandon(&mut self) {
        // Keep the slots until their outstanding reads complete. Stale
        // responses after restart, resizing or reduced motion are discarded.
        for req in &mut self.pending {
            *req = None;
        }
        self.shown = None;
        self.load = PlaybackLoad::default();
    }
    pub fn restart(&mut self) {
        self.epoch = None;
        self.paused = None;
        self.abandon();
    }
    pub fn poll(&mut self, ctx: &UiContext, still: bool, half: bool) {
        self.poll_at(ctx, still, half, Instant::now());
    }
    fn poll_at(&mut self, ctx: &UiContext, still: bool, half: bool, now: Instant) {
        if self.error.is_some() {
            return;
        }
        if let Some(paused) = self.paused.take()
            && let Some(epoch) = &mut self.epoch
        {
            *epoch += now - paused;
        }
        if self.mode != (still, half) {
            self.abandon();
            self.mode = (still, half);
        }
        if still {
            self.epoch = None;
        }
        let frame = if still {
            if self.name == NIGHT { 91 } else { 0 }
        } else {
            self.epoch.map_or(0, |t| ((now - t).as_secs_f64() * FPS) as u64)
        };
        // Present only the most recent image due on the audio timeline.
        // Never block on a late frame or upload a burst of stale textures.
        let mut ready = None;
        while let Some(&next) = self.pending.front() {
            if next.is_some_and(|req| req.frame > frame) {
                break;
            }
            match self.frames.try_recv() {
                Ok(Ok(image)) => {
                    self.pending.pop_front();
                    if let Some(req) = next {
                        ready = Some((req, image));
                    }
                }
                Ok(Err(e)) => {
                    self.error = Some(e.to_string());
                    return;
                }
                Err(crossbeam_channel::TryRecvError::Disconnected) => {
                    self.error = Some("Studio stopped".into());
                    return;
                }
                Err(crossbeam_channel::TryRecvError::Empty) => break,
            }
        }
        if let Some((request, image)) = ready {
            if !still {
                self.epoch.get_or_insert(now);
                if !half {
                    self.load.present(frame, request);
                }
            }
            #[cfg(debug_assertions)]
            if std::env::var_os("W22_TEST_TIMING").is_some() {
                eprintln!(
                    "film {} {} {} {}",
                    request.frame,
                    frame,
                    request.half,
                    self.epoch.map_or(0, |t| (now - t).as_micros())
                );
            }
            self.shown = Some(request);
            if let Some(texture) = self.texture.as_mut() {
                // Updating the existing allocation also reuses the GPU bind
                // group. Only the resolution change needs a new texture.
                if texture.resolution() == image.resolution() {
                    texture.set_partial([0, 0], image, TextureOptions::LINEAR);
                } else {
                    texture.set(image, TextureOptions::LINEAR);
                }
            } else {
                self.texture = Some(ctx.load_texture(self.name, image, TextureOptions::LINEAR));
            }
        }
        let last = self.pending.back().copied().flatten().or(self.shown);
        let mut wanted = last.map_or(frame, |r| (frame + 1).max(r.frame + 1));
        while self.pending.len() < BUFFER && (!still || wanted == frame) {
            let req = Request {
                frame: wanted,
                half: half || self.load.half,
            };
            match self.want.try_send(req) {
                Ok(()) => self.pending.push_back(Some(req)),
                Err(crossbeam_channel::TrySendError::Full(_)) => break,
                Err(crossbeam_channel::TrySendError::Disconnected(_)) => {
                    self.error = Some("Studio unavailable".into());
                    break;
                }
            }
            wanted += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    #[test]
    fn short_reads_frame_skips_and_loops_keep_packet_boundaries() {
        let data = [
            255, 216, 1, 217, 2, 255, 217, 255, 216, 3, 255, 217, 255, 216, 255, 0, 217, 4, 255, 217,
        ];
        let mut f = Film::new(BufReader::with_capacity(2, Cursor::new(data)), data.len() as u64);
        assert_eq!(f.packet(0).unwrap(), &data[..7]);
        assert_eq!(f.cursor, 7);
        assert_eq!(f.packet(2).unwrap(), &data[12..]);
        assert_eq!(f.packet(4).unwrap(), &data[7..12]);
        assert_eq!(f.packet(9000).unwrap(), &data[..7]);
        assert_eq!(f.packet(1).unwrap(), &data[7..12]);
    }
    #[test]
    fn studio_adapts_to_sustained_load_and_recovers_gradually() {
        let mut load = PlaybackLoad::default();
        for n in 0..=96 {
            if n != 42 {
                load.present(
                    n,
                    Request {
                        frame: n,
                        half: false,
                    },
                );
            }
        }
        assert!(!load.half);
        for n in (98..=144).step_by(2) {
            load.present(
                n,
                Request {
                    frame: n,
                    half: false,
                },
            );
        }
        assert!(load.half);
        for n in 145..=432 {
            assert!(load.half);
            load.present(n, Request { frame: n, half: true });
        }
        assert!(!load.half);
        for n in 433..=480 {
            load.present(
                n,
                Request {
                    frame: n - 3,
                    half: false,
                },
            );
        }
        assert!(load.half);
    }
    #[test]
    fn prefetch_respects_presentation_restart_pause_and_stills() {
        let ctx = UiContext::default();
        let (want, requests) = bounded(BUFFER);
        let (send, frames) = bounded(BUFFER);
        let mut reel = Reel::new(NIGHT, want, frames);
        let start = Instant::now();
        let submit = |frame, half| {
            let req = requests.try_recv().unwrap();
            assert_eq!(req.frame, frame);
            assert_eq!(req.half, half);
            send.try_send(Ok(ColorImage::filled([3, 3], Color32::WHITE)))
                .unwrap();
        };
        let ms = |n| start + std::time::Duration::from_millis(n);
        reel.poll_at(&ctx, false, false, start);
        submit(0, false);
        submit(1, false);
        assert!(reel.epoch.is_none());
        reel.poll_at(&ctx, false, false, ms(10));
        assert_eq!(reel.epoch(), Some(ms(10)));
        submit(2, false);
        reel.poll_at(&ctx, false, false, ms(35));
        assert!(requests.is_empty());
        reel.poll_at(&ctx, false, false, ms(53));
        assert_eq!(reel.shown.unwrap().frame, 1);
        submit(3, false);
        reel.paused = Some(ms(65));
        reel.poll_at(&ctx, false, false, ms(565));
        assert!(requests.is_empty());
        assert_eq!(reel.epoch(), Some(ms(510)));
        reel.poll_at(&ctx, false, false, ms(800));
        assert_eq!(reel.shown.unwrap().frame, 3);
        submit(7, false);
        submit(8, false);
        reel.restart();
        reel.poll_at(&ctx, false, true, ms(810));
        assert_eq!(reel.epoch(), None);
        submit(0, true);
        submit(1, true);
        reel.poll_at(&ctx, false, true, ms(820));
        submit(2, true);
        reel.poll_at(&ctx, true, true, ms(830));
        submit(91, true);
        reel.poll_at(&ctx, true, true, ms(840));
        assert!(requests.is_empty());
        assert!(reel.epoch.is_none());
        assert!(reel.texture.is_some());
        assert!(reel.error.is_none());
        assert_eq!(reel.shown.unwrap().frame, 91);
    }
    #[test]
    fn rejects_truncated_frames() {
        for data in [
            vec![255, 216, 5],
            vec![255, 0, 255, 217],
            vec![255, 216, 0, 217],
            vec![],
        ] {
            let mut film = Film::new(Cursor::new(&data), data.len() as u64);
            assert!(film.packet(0).is_err());
        }
    }
    #[test]
    #[ignore = "Decode every frame before packaging"]
    fn check_studio_frames() {
        let path = std::env::var_os("W22_STUDIO_TEST_ROOT")
            .map(PathBuf::from)
            .unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets"));
        for name in [NIGHT, "hero", "orbit", "result"] {
            let count = inspect(&path, name).unwrap();
            let mut film = Film::open(&path.join("menu").join(format!("{name}.mjpeg"))).unwrap();
            for half in [false, true] {
                let mut times = Vec::with_capacity(count);
                let mut size = None;
                for i in 0..count {
                    let start = Instant::now();
                    let data = film.packet(i as u64).unwrap();
                    let image = decode(data, half).unwrap();
                    assert_eq!(*size.get_or_insert(image.resolution()), image.resolution());
                    assert!(image.pixels().iter().step_by(1013).all(|c| c.a() == 255));
                    times.push(start.elapsed().as_micros() as u64);
                }
                times.sort_unstable();
                eprintln!(
                    "{name} {:?} {count} frames, decode μs p50 {} p95 {} max {}",
                    size.unwrap(),
                    times[count / 2],
                    times[count * 95 / 100],
                    times[count - 1]
                );
                assert_eq!(film.offsets.len(), count + 1);
            }
        }
    }
    #[test]
    fn studio_loops_decode_at_both_sizes() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        for name in ["hero", "orbit", "result"] {
            assert!(inspect(&assets, name).unwrap() >= 24);
        }
    }
}
