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
    time::{Duration, Instant},
};
use zune_jpeg::{
    JpegDecoder,
    zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions},
};

pub const NIGHT_FPS: usize = 60;
pub const NIGHT: &str = "night";
pub const NIGHT_FRAMES: usize = NIGHT_FPS * 36;
const NIGHT_STILL: u64 = 4 * CHAPTER as u64;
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

fn decode(jpeg: &[u8]) -> Result<ColorImage> {
    let opts = DecoderOptions::default()
        .set_max_width(4096)
        .set_max_height(2304)
        .jpeg_set_out_colorspace(ColorSpace::RGBA);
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

/// One ten-second hangar loop or four seconds of the 60 Hz night film.
/// Both tracks use the same frame clock. No seek on the UI thread.
const CHAPTER: usize = 4 * NIGHT_FPS;
const NIGHT_CHAPTERS: usize = NIGHT_FRAMES / CHAPTER;
const _: () = assert!(NIGHT_CHAPTERS * CHAPTER == NIGHT_FRAMES);

fn chapter(frame: u64) -> (usize, u64) {
    let n = frame % NIGHT_FRAMES as u64;
    ((n / CHAPTER as u64) as usize, n % CHAPTER as u64)
}

fn output_hz(night: bool, still: bool, refresh: u16) -> u16 {
    if !night {
        24
    } else if still {
        NIGHT_FPS as u16
    } else {
        refresh.clamp(1, NIGHT_FPS as u16)
    }
}

fn due_slot(hz: u16, night: bool, elapsed: Duration) -> u64 {
    // At 60 Hz a slightly early wake can otherwise repeat the last frame
    // and skip the next one. Allow a quarter-period for the upcoming
    // presentation, always relative to the original audio epoch.
    const SECOND: u128 = 1_000_000_000;
    let lead = if night { SECOND / 4 } else { 0 };
    ((elapsed.as_nanos() * u128::from(hz) + lead) / SECOND) as u64
}

mod chapters;
use chapters::{Loop, Tracks};

fn track(root: &Path, name: &str, small: bool) -> PathBuf {
    let suffix = if small { "-compact" } else { "" };
    root.join("menu").join(format!("{name}{suffix}.mjpeg"))
}

pub fn inspect(root: &Path, name: &str) -> Result<usize> {
    let night = name == NIGHT;
    let total = if night { NIGHT_FRAMES } else { CHAPTER };
    for (small, dims) in [(false, [1920, 1080]), (true, [960, 540])] {
        let path = track(root, name, small);
        ensure!(
            Loop::open(&path, night)?.inspect()? == (total, dims),
            "Studio tracks do not match: {name}"
        );
    }
    Ok(total)
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    slot: u64,
    hz: u16,
    half: bool,
}
impl Request {
    // Round absolute presentation time to the nearest source frame. No
    // cumulative drift on displays whose refresh rate does not divide 60.
    fn frame(self, night: bool) -> u64 {
        if !night {
            return self.slot;
        }
        let hz = u64::from(self.hz);
        (self.slot * NIGHT_FPS as u64 + hz / 2) / hz
    }
}
fn player(root: PathBuf, name: &str, requests: Receiver<Request>, send: Sender<Result<ColorImage>>) {
    let play = || -> Result<()> {
        let mut film = Tracks::open(&root, name)?;
        while let Ok(req) = requests.recv() {
            #[cfg(debug_assertions)]
            let began = Instant::now();
            let frame = req.frame(name == NIGHT);
            let image = film.read(frame, req.half, req.hz)?;
            #[cfg(debug_assertions)]
            if std::env::var_os("W22_TEST_TIMING").is_some() {
                eprintln!("decode {} {}", frame, began.elapsed().as_micros());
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
    fn sample(&mut self, due: u64, req: Request) {
        let fps = u64::from(req.hz);
        if self.half != req.half {
            return;
        }
        let Some(start) = self.start else {
            self.start = Some(due);
            return;
        };
        let duration = due.saturating_sub(start);
        self.delivered += 1;
        self.late += u64::from(req.slot + 1 < due);
        if duration < 2 * fps {
            return;
        }
        if duration <= 3 * fps {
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
    mode: (bool, bool, u16),
    load: PlaybackLoad,
    shown: Option<Request>,
    pub texture: Option<TextureHandle>,
    pub error: Option<String>,
}

impl Reel {
    pub fn open(root: &Path, name: &'static str) -> Result<Self> {
        let root = root.to_owned();
        let (want, requests) = bounded(BUFFER);
        let (output, frames) = bounded(BUFFER);
        thread::Builder::new()
            .name("Studio".into())
            .spawn(move || player(root, name, requests, output))?;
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
            mode: (false, false, 0),
            load: PlaybackLoad::default(),
            shown: None,
            texture: None,
            error: None,
        }
    }
    pub fn ready(&self) -> bool {
        self.shown.is_some()
    }
    // The UI can paint the compact opening frame while the worker opens both tracks.
    fn show_cover(&mut self, ctx: &UiContext, still: bool) {
        let bytes: &[u8] = match self.name {
            NIGHT if still => include_bytes!(concat!(env!("OUT_DIR"), "/night-compact-05.jpg")),
            NIGHT => include_bytes!(concat!(env!("OUT_DIR"), "/night-compact.jpg")),
            "orbit" => include_bytes!(concat!(env!("OUT_DIR"), "/orbit-compact.jpg")),
            "hero" => include_bytes!(concat!(env!("OUT_DIR"), "/hero-compact.jpg")),
            "result" => include_bytes!(concat!(env!("OUT_DIR"), "/result-compact.jpg")),
            _ => return,
        };
        if let Ok(cover) = decode(bytes) {
            self.texture = Some(ctx.load_texture(self.name, cover, TextureOptions::LINEAR));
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
        self.texture = None;
    }
    pub fn poll(&mut self, ctx: &UiContext, still: bool, half: bool, refresh: u16) {
        self.poll_at(ctx, still, half, refresh, Instant::now());
        if self.texture.is_none() && self.error.is_none() {
            self.show_cover(ctx, still)
        }
    }
    fn poll_at(&mut self, ctx: &UiContext, still: bool, half: bool, refresh: u16, now: Instant) {
        if self.error.is_some() {
            return;
        }
        if let Some(paused) = self.paused.take()
            && let Some(epoch) = &mut self.epoch
        {
            *epoch += now - paused;
        }
        let night = self.name == NIGHT;
        let hz = output_hz(night, still, refresh);
        if self.mode != (still, half, hz) {
            if self.mode.0 != still {
                self.texture = None;
            }
            self.abandon();
            self.mode = (still, half, hz);
        }
        if still {
            self.epoch = None;
        }
        let due = if still {
            if night { NIGHT_STILL } else { 0 }
        } else {
            self.epoch.map_or(0, |t| due_slot(hz, night, now - t))
        };
        // Present only the most recent image due on the audio timeline.
        // Never block on a late frame or upload a burst of stale textures.
        let mut ready = None;
        while let Some(&next) = self.pending.front() {
            if next.is_some_and(|req| req.slot > due) {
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
                    self.load.sample(due, request);
                }
            }
            #[cfg(debug_assertions)]
            if std::env::var_os("W22_TEST_TIMING").is_some() {
                eprintln!(
                    "film {} {} {} {}",
                    request.frame(night),
                    Request { slot: due, ..request }.frame(night),
                    image.resolution()[0] <= 960,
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
        let mut wanted = last.map_or(due, |r| (due + 1).max(r.slot + 1));
        while self.pending.len() < BUFFER && (!still || wanted == due) {
            let req = Request {
                slot: wanted,
                hz,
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
                load.sample(
                    n,
                    Request {
                        hz: 24,
                        slot: n,
                        half: false,
                    },
                );
            }
        }
        assert!(!load.half);
        for n in (98..=144).step_by(2) {
            load.sample(
                n,
                Request {
                    hz: 24,
                    slot: n,
                    half: false,
                },
            );
        }
        assert!(load.half);
        for n in 145..=432 {
            assert!(load.half);
            load.sample(
                n,
                Request {
                    hz: 24,
                    slot: n,
                    half: true,
                },
            );
        }
        assert!(!load.half);
        for n in 433..=480 {
            load.sample(
                n,
                Request {
                    hz: 24,
                    slot: n - 3,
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
            assert_eq!(req.frame(true), frame);
            assert_eq!(req.half, half);
            send.try_send(Ok(ColorImage::filled([3, 3], Color32::WHITE)))
                .unwrap();
        };
        let ms = |n| start + std::time::Duration::from_millis(n);
        reel.poll_at(&ctx, false, false, 60, start);
        submit(0, false);
        submit(1, false);
        assert!(reel.epoch.is_none());
        reel.poll_at(&ctx, false, false, 60, ms(10));
        assert_eq!(reel.epoch(), Some(ms(10)));
        submit(2, false);
        reel.poll_at(&ctx, false, false, 60, ms(22));
        assert!(requests.is_empty());
        reel.poll_at(&ctx, false, false, 60, ms(28));
        assert_eq!(reel.shown.unwrap().frame(true), 1);
        submit(3, false);
        reel.paused = Some(ms(35));
        reel.poll_at(&ctx, false, false, 60, ms(535));
        assert!(requests.is_empty());
        assert_eq!(reel.epoch(), Some(ms(510)));
        reel.poll_at(&ctx, false, false, 60, ms(620));
        assert_eq!(reel.shown.unwrap().frame(true), 3);
        submit(7, false);
        submit(8, false);
        reel.restart();
        assert!(reel.texture.is_none());
        reel.poll_at(&ctx, false, true, 60, ms(810));
        assert_eq!(reel.epoch(), None);
        submit(0, true);
        submit(1, true);
        reel.poll_at(&ctx, false, true, 60, ms(820));
        submit(2, true);
        reel.poll_at(&ctx, true, true, 60, ms(830));
        assert!(reel.texture.is_none());
        submit(NIGHT_STILL, true);
        reel.poll_at(&ctx, true, true, 60, ms(840));
        assert!(requests.is_empty());
        assert!(reel.epoch.is_none());
        assert!(reel.texture.is_some());
        assert!(reel.error.is_none());
        assert_eq!(reel.shown.unwrap().frame(true), NIGHT_STILL);
    }
    #[test]
    fn only_visible_frames_are_requested_on_slow_displays() {
        for hz in [23u16, 24, 30, 50, 59, 60] {
            let ctx = UiContext::default();
            let (want, requests) = bounded(BUFFER);
            let (send, frames) = bounded(BUFFER);
            let mut reel = Reel::new(NIGHT, want, frames);
            let start = Instant::now();
            let total = 36 * u64::from(hz);
            let mut count = 0;
            let mut last = None;
            let mut decode = || {
                while let Ok(req) = requests.try_recv() {
                    let source = req.frame(true);
                    assert!(!req.half);
                    assert_eq!(req.slot, count);
                    assert!(last.is_none_or(|old| old < source));
                    assert!((source * u64::from(hz)).abs_diff(count * 60) <= u64::from(hz) / 2);
                    last = Some(source);
                    count += 1;
                    send.try_send(Ok(ColorImage::filled([1, 1], Color32::WHITE)))
                        .unwrap();
                }
            };
            reel.poll_at(&ctx, false, false, hz, start);
            decode();
            for n in 0..=total {
                let t = start + Duration::from_nanos(n * 1_000_000_000 / u64::from(hz));
                reel.poll_at(&ctx, false, false, hz, t);
                assert_eq!(reel.shown.unwrap().slot, n);
                decode();
            }
            assert_eq!(count, total + 1 + BUFFER as u64);
            assert_eq!(chapter(reel.shown.unwrap().frame(true)), (0, 0));
            assert_eq!(reel.epoch(), Some(start));
        }
    }

    #[test]
    fn moving_between_displays_keeps_time_and_discards_old_reads() {
        let ctx = UiContext::default();
        let start = Instant::now();
        let (want, requests) = bounded(BUFFER);
        let (send, frames) = bounded(BUFFER);
        let mut reel = Reel::new(NIGHT, want, frames);
        let complete = |expected| {
            assert_eq!(requests.try_recv().unwrap().frame(true), expected);
            send.try_send(Ok(ColorImage::filled([1, 1], Color32::WHITE)))
                .unwrap();
        };
        reel.poll_at(&ctx, false, false, 60, start);
        complete(0);
        complete(1);
        reel.poll_at(&ctx, false, false, 60, start);
        complete(2);
        let next = start + Duration::from_secs(17);
        reel.poll_at(&ctx, false, false, 30, next);
        assert!(reel.shown.is_none());
        assert!(reel.texture.is_some());
        complete(1020);
        complete(1022);
        reel.poll_at(&ctx, false, false, 30, next);
        assert_eq!(reel.shown.unwrap().frame(true), 1020);
        assert_eq!(reel.epoch(), Some(start));
    }

    #[test]
    fn presentation_jitter_does_not_duplicate_frames_at_60_hz() {
        let jitter = Duration::from_millis(3);
        for n in 1..=2 * NIGHT_FRAMES as u64 {
            let at = Duration::from_nanos(n * 1_000_000_000 / NIGHT_FPS as u64);
            for t in [at - jitter, at, at + jitter] {
                assert_eq!(due_slot(60, true, t), n)
            }
        }
        assert_eq!(due_slot(60, true, Duration::from_millis(12)), 0);
        assert_eq!(due_slot(60, true, Duration::from_millis(50)), 3);
        assert_eq!(due_slot(24, false, Duration::from_millis(40)), 0);
        assert_eq!(due_slot(24, false, Duration::from_millis(42)), 1);
    }
    #[test]
    fn chapter_boundaries_do_not_skip_a_frame_or_duplicate_the_last_one() {
        for frame in 0..3 * NIGHT_FRAMES as u64 {
            let (i, offset) = chapter(frame);
            assert!(offset < CHAPTER as u64 && i < NIGHT_CHAPTERS);
            assert_eq!(i * CHAPTER + offset as usize, frame as usize % NIGHT_FRAMES)
        }
        let mut load = PlaybackLoad::default();
        for n in (0..120).step_by(2) {
            load.sample(
                n,
                Request {
                    hz: 60,
                    slot: n,
                    half: false,
                },
            );
        }
        assert!(!load.half);
        load.sample(
            120,
            Request {
                hz: 60,
                slot: 120,
                half: false,
            },
        );
        assert!(load.half);
        assert_eq!(output_hz(true, false, 144), 60);
        assert_eq!(output_hz(false, false, 48), 24);
        assert_eq!(output_hz(true, true, 30), 60);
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
            for half in [false, true] {
                let mut film = Loop::open(&track(&path, name, half), name == NIGHT).unwrap();
                let mut times = Vec::with_capacity(count);
                let mut size = None;
                for i in 0..count {
                    let start = Instant::now();
                    let data = film.packet(i as u64).unwrap();
                    let image = decode(data).unwrap();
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
                assert_eq!(
                    film.sources.iter().map(|f| f.offsets.len() - 1).sum::<usize>(),
                    count
                );
            }
        }
    }
    #[test]
    fn studio_loops_decode_at_both_sizes() {
        let assets = Path::new(env!("CARGO_MANIFEST_DIR")).join("../assets");
        for name in ["hero", "orbit", "result"] {
            assert_eq!(inspect(&assets, name).unwrap(), 240, "{name}");
            for small in [false, true] {
                let film = Loop::open(&track(&assets, name, small), false).unwrap();
                assert_eq!(film.sources[0].offsets.len(), 241, "{name} index");
            }
            // Start away from frame zero, resize while playing and wrap around.
            let mut tracks = Tracks::open(&assets, name).unwrap();
            let end = tracks.read(239, true, 24).unwrap();
            let first = tracks.read(240, false, 24).unwrap();
            assert_eq!(end.resolution(), [960, 540]);
            assert_eq!(first.resolution(), [1920, 1080]);
            assert_eq!(tracks.read(479, true, 24).unwrap().pixels(), end.pixels());
            assert_eq!(tracks.read(480, false, 24).unwrap().pixels(), first.pixels());
        }
    }
}
