//! Jump between two tracks with the same frame clock. A short table of
//! packet sizes makes the jump independent of the position in the file.
use super::{CHAPTER, Film, MAX_FRAME, NIGHT_CHAPTERS, NIGHT_FRAMES, chapter, decode};
use anyhow::{Context, Result, ensure};
use egui::ColorImage;
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
    time::Duration,
};
pub(super) const COMPACT: &str = "night-compact.mjpeg";

fn index(path: &Path) -> Result<Vec<u8>> {
    let mut bytes = Vec::with_capacity(NIGHT_FRAMES * 4);
    File::open(path.with_extension("index.bin"))?
        .take((NIGHT_FRAMES * 4 + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() == NIGHT_FRAMES * 4, "Invalid studio index");
    Ok(bytes)
}
fn offsets(table: &[u8], length: u64) -> Result<Vec<u64>> {
    ensure!(table.len() == CHAPTER * 4, "Missing studio packet");
    let mut offsets = Vec::with_capacity(CHAPTER + 1);
    offsets.push(0);
    let mut cursor = 0;
    for chunk in table.chunks_exact(4) {
        let size = u64::from(u32::from_le_bytes(chunk.try_into().unwrap()));
        ensure!((4..=MAX_FRAME).contains(&size), "Studio packet size");
        cursor += size;
        offsets.push(cursor);
    }
    ensure!(cursor == length, "Studio file size");
    Ok(offsets)
}
pub(super) struct Loop {
    pub(super) sources: Vec<Film<BufReader<File>>>,
}
impl Loop {
    pub(super) fn open(path: &Path, night: bool) -> Result<Self> {
        if !night {
            return Ok(Self {
                sources: vec![Film::open(path)?],
            });
        }
        let mut sources = Vec::with_capacity(NIGHT_CHAPTERS);
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .context("Studio file name")?;
        let table = index(path)?;
        for (i, sizes) in table.chunks_exact(CHAPTER * 4).enumerate() {
            let p = if i == 0 {
                path.to_owned()
            } else {
                path.with_file_name(format!("{name}-{:02}.mjpeg", i + 1))
            };
            let mut film = Film::open(&p)?;
            film.offsets = offsets(sizes, film.length)?;
            sources.push(film);
        }
        Ok(Self { sources })
    }
    pub(super) fn packet(&mut self, frame: u64) -> Result<&[u8]> {
        let (part, n) = if self.sources.len() == 1 {
            (0, frame)
        } else {
            chapter(frame)
        };
        let bytes = self.sources[part].packet(n)?;
        ensure!(
            bytes.starts_with(&[0xff, 0xd8]) && bytes.ends_with(&[0xff, 0xd9]),
            "Studio packet boundary"
        );
        Ok(bytes)
    }
    pub(super) fn inspect(&mut self, night: bool) -> Result<(usize, [usize; 2])> {
        let first = decode(self.packet(0)?, false)?.resolution();
        let mut total = 0;
        for film in &mut self.sources {
            while film.offsets.last() != Some(&film.length) {
                film.next_packet()?;
            }
            let count = film.offsets.len() - 1;
            ensure!(count >= 2 && (!night || count == CHAPTER), "Studio frame count");
            for i in [0, count / 2, count - 1] {
                let jpeg = film.packet(i as u64)?;
                ensure!(decode(jpeg, false)?.resolution() == first, "Film changed size");
                if !night {
                    ensure!(
                        decode(jpeg, true)?.resolution() == first.map(|s| s.div_ceil(2)),
                        "Film preview size"
                    );
                }
            }
            total += count;
        }
        Ok((total, first))
    }
}
/// Two expensive decodes in a row select the smaller track. Use the
/// decode cost alone. Disk seeks or time spent waiting for input do not
/// count. Once downscaled, avoid probing full HD every few seconds.
#[derive(Default)]
struct Cost {
    hz: u16,
    slow: u8,
    small: bool,
    fast: u16,
}
impl Cost {
    fn compact(&mut self, hz: u16) -> bool {
        if self.hz != hz {
            *self = Self {
                hz,
                ..Self::default()
            };
        }
        self.small
    }
    fn observe(&mut self, compact: bool, duration: Duration) {
        let ns = duration.as_nanos() * u128::from(self.hz);
        if compact {
            if !self.small {
                return;
            }
            if ns < 206_000_000 {
                self.fast += 1;
                if self.fast >= 6 * self.hz {
                    *self = Self {
                        hz: self.hz,
                        ..Self::default()
                    };
                }
            } else {
                self.fast = 0
            }
        } else {
            self.slow = if ns > 960_000_000 {
                self.slow.saturating_add(1)
            } else {
                0
            };
            self.small = self.slow >= 2;
        }
    }
}
pub(super) struct Tracks {
    normal: Loop,
    compact: Option<Loop>,
    cost: Cost,
}
impl Tracks {
    pub(super) fn open(path: &Path, night: bool) -> Result<Self> {
        let normal = Loop::open(path, night)?;
        let compact = night
            .then(|| Loop::open(&path.with_file_name(COMPACT), true))
            .transpose()?;
        Ok(Self {
            normal,
            compact,
            cost: Cost::default(),
        })
    }
    pub(super) fn read(&mut self, n: u64, half: bool, hz: u16) -> Result<ColorImage> {
        let Some(compact) = &mut self.compact else {
            return decode(self.normal.packet(n)?, half);
        };
        let use_small = self.cost.compact(hz) || half;
        let jpeg = if use_small {
            compact.packet(n)?
        } else {
            self.normal.packet(n)?
        };
        let now = std::time::Instant::now();
        let image = decode(jpeg, false)?;
        self.cost.observe(use_small, now.elapsed());
        Ok(image)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn packet_index_is_bounded_and_exact() {
        let mut table = 64_u32.to_le_bytes().repeat(CHAPTER);
        let length = 64 * CHAPTER as u64;
        let data = offsets(&table, length).unwrap();
        assert_eq!(data.len(), CHAPTER + 1);
        assert!(data.iter().enumerate().all(|(i, &s)| s == i as u64 * 64));
        assert!(offsets(&table, length + 1).is_err());
        assert!(offsets(&table[4..], length).is_err());
        table[4..8].copy_from_slice(&u32::MAX.to_le_bytes());
        assert!(offsets(&table, u64::from(u32::MAX) + length - 64).is_err());
    }
    #[test]
    fn slow_decoder_keeps_the_same_clock_and_stays_on_the_smaller_track() {
        let mut c = Cost::default();
        assert!(!c.compact(30));
        for _ in 0..3 {
            c.observe(false, Duration::from_millis(24));
            assert!(!c.small);
        }
        assert!(!c.compact(60));
        for n in [28, 8, 7, 18] {
            c.observe(false, Duration::from_millis(n));
            assert!(!c.small)
        }
        c.observe(false, Duration::from_millis(24));
        assert!(c.small);
        for _ in 0..800 {
            c.observe(true, Duration::from_millis(8));
            assert!(c.small)
        }
        for _ in 0..360 {
            c.observe(true, Duration::from_millis(3))
        }
        assert!(!c.small);
        c.observe(false, Duration::from_millis(28));
        c.observe(false, Duration::from_millis(28));
        assert!(c.small);
        assert!(!c.compact(30));
    }
}
