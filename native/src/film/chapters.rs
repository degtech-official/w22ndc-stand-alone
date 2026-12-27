//! Jump between two tracks with the same frame clock. A short table of
//! packet sizes makes the jump independent of the position in the file.
use super::{CHAPTER, Film, MAX_FRAME, NIGHT, NIGHT_CHAPTERS, chapter, decode, track};
use anyhow::{Context, Result, ensure};
use egui::ColorImage;
use std::{
    fs::File,
    io::{BufReader, Read},
    path::Path,
    time::Duration,
};
fn index(path: &Path, chapters: usize) -> Result<Vec<u8>> {
    let expected = chapters * CHAPTER * 4;
    let mut bytes = Vec::with_capacity(expected);
    File::open(path.with_extension("index.bin"))?
        .take((expected + 1) as u64)
        .read_to_end(&mut bytes)?;
    ensure!(bytes.len() == expected, "Invalid studio index");
    Ok(bytes)
}
fn offsets(table: &[u8], length: u64) -> Result<Vec<u64>> {
    ensure!(table.len() == CHAPTER * 4, "Missing studio packet");
    let mut offsets = Vec::with_capacity(CHAPTER + 1);
    offsets.push(0);
    let mut cursor = 0;
    for chunk in table.as_chunks::<4>().0 {
        let size = u64::from(u32::from_le_bytes(*chunk));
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
        // Single-file local replacements without an index can still stream.
        // The shipping tracks are indexed for instant seeks after resizing.
        if !night && !path.with_extension("index.bin").try_exists()? {
            return Ok(Self {
                sources: vec![Film::open(path)?],
            });
        }
        let chapters = if night { NIGHT_CHAPTERS } else { 1 };
        let mut sources = Vec::with_capacity(chapters);
        let name = path
            .file_stem()
            .and_then(|n| n.to_str())
            .context("Studio file name")?;
        let table = index(path, chapters)?;
        for (i, sizes) in table.as_chunks::<{ CHAPTER * 4 }>().0.iter().enumerate() {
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
    pub(super) fn inspect(&mut self) -> Result<(usize, [usize; 2])> {
        let first = decode(self.packet(0)?)?.resolution();
        let mut total = 0;
        for film in &mut self.sources {
            while film.offsets.last() != Some(&film.length) {
                film.next_packet()?;
            }
            let count = film.offsets.len() - 1;
            ensure!(count == CHAPTER, "Studio frame count");
            for i in [0, count / 2, count - 1] {
                let jpeg = film.packet(i as u64)?;
                ensure!(decode(jpeg)?.resolution() == first, "Film changed size");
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
    compact: Loop,
    night_cost: Option<Cost>,
}
impl Tracks {
    pub(super) fn open(root: &Path, name: &str) -> Result<Self> {
        let night = name == NIGHT;
        Ok(Self {
            normal: Loop::open(&track(root, name, false), night)?,
            compact: Loop::open(&track(root, name, true), night)?,
            night_cost: night.then(Cost::default),
        })
    }
    pub(super) fn read(&mut self, n: u64, half: bool, hz: u16) -> Result<ColorImage> {
        // The short loops use the UI's measured presentation rate. Only the
        // 60 Hz film also reacts to a pair of slow decodes on this thread.
        let use_small = self.night_cost.as_mut().is_some_and(|cost| cost.compact(hz)) || half;
        let jpeg = if use_small {
            self.compact.packet(n)?
        } else {
            self.normal.packet(n)?
        };
        let now = std::time::Instant::now();
        let image = decode(jpeg)?;
        if let Some(cost) = &mut self.night_cost {
            cost.observe(use_small, now.elapsed());
        }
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
