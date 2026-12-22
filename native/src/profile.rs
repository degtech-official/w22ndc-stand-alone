use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};
use w22_protocol::{
    catalog::{Blueprint, defaults},
    orders::clean,
    release::limited,
    user,
};

pub const LEVELS: [&str; 3] = ["Экономный", "Сбалансированный", "Высокий"];
#[derive(Copy, Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct Quality {
    pub models: u8,
    pub materials: u8,
    pub shadows: u8,
    pub lights: u8,
    pub effects: u8,
    pub distance: u8,
    pub scale: u8,
}
impl Default for Quality {
    fn default() -> Self {
        Self::level(1)
    }
}
impl Quality {
    pub fn level(n: u8) -> Self {
        Self {
            models: n,
            materials: n,
            shadows: n,
            lights: n,
            effects: n,
            distance: n,
            scale: if n == 0 { 80 } else { 100 },
        }
    }
    pub fn preset(&self) -> Option<u8> {
        (0..3).find(|&n| Self::level(n) == *self)
    }
    pub fn valid(&self) -> bool {
        [
            self.models,
            self.materials,
            self.shadows,
            self.lights,
            self.effects,
            self.distance,
        ]
        .iter()
        .all(|n| *n <= 2)
            && (50..=100).contains(&self.scale)
    }
}

pub fn assignable(key: egui::Key) -> bool {
    let name = key.name();
    (name.len() == 1 && name.as_bytes()[0].is_ascii_uppercase())
        || matches!(key, egui::Key::Tab | egui::Key::Space)
        || name
            .strip_prefix('F')
            .is_some_and(|n| n.parse::<u8>().is_ok_and(|v| (1..=12).contains(&v)))
}
fn valid_key(name: &str) -> bool {
    egui::Key::from_name(name).is_some_and(|k| k.name() == name && assignable(k))
}
pub const KEYS: [(&str, &str, &str); 22] = [
    ("move", "Перемещение", "M"),
    ("attack", "Атака", "A"),
    ("guard", "Охрана", "D"),
    ("patrol", "Патруль", "P"),
    ("hold", "Удерживать", "H"),
    ("stop", "Стоп", "X"),
    ("auto", "Автосбор или преследование", "G"),
    ("workshop", "Открыть цех", "B"),
    ("overview", "Тактический обзор", "Tab"),
    ("focus", "К выделению", "Space"),
    ("collect", "Сбор", "C"),
    ("scan", "Сканирование", "R"),
    ("inspect", "Осмотр", "I"),
    ("filter", "Фильтр", "F"),
    ("deliver", "Разгрузить", "U"),
    ("return", "На базу", "V"),
    ("reload", "Сменить магазин", "L"),
    ("formation", "Строй отряда", "Z"),
    ("advance", "Двигаться и атаковать", "T"),
    ("idle", "Свободная машина", "N"),
    ("alarm", "Место последней атаки", "F1"),
    ("stock", "Детали проекта на поле", "F2"),
];

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub light: bool,
    pub scale: u16,
    pub fps: u16,
    pub volume: u8,
    pub music: u8,
    pub muted: bool,
    pub fullscreen: bool,
    pub invert: bool,
    pub scroll_speed: u16,
    pub edge: bool,
    pub reduced: bool,
    pub studio_day: bool,
    pub quality: Quality,
    pub projects: Vec<Blueprint>,
    pub keys: BTreeMap<String, String>,
    pub port: u16,
    pub control_click: bool,
    pub subtitles: bool,
    pub auto_quality: bool,
}
impl Default for Profile {
    fn default() -> Self {
        Self {
            name: "Север".into(),
            light: false,
            scale: 100,
            fps: 60,
            volume: 65,
            music: 36,
            muted: false,
            fullscreen: false,
            invert: false,
            scroll_speed: 100,
            edge: false,
            reduced: false,
            studio_day: false,
            quality: Quality::default(),
            projects: defaults(),
            keys: BTreeMap::new(),
            port: w22_protocol::wire::DEFAULT_PORT,
            control_click: cfg!(target_os = "macos"),
            subtitles: true,
            auto_quality: true,
        }
    }
}
pub fn atomic(dir: &Path, file: &str, data: &[u8]) -> Result<()> {
    fs::create_dir_all(dir)?;
    let tmp = dir.join(format!(".{file}.{}.tmp", std::process::id()));
    let mut stream = fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(true)
        .open(&tmp)?;
    stream.write_all(data)?;
    stream.sync_all()?;
    drop(stream);
    fs::rename(tmp, dir.join(file))?;
    Ok(())
}
impl Profile {
    pub fn folder() -> Result<PathBuf> {
        Ok(user::profiles()?.join("Local"))
    }
    pub fn load() -> Self {
        let read = || -> Result<Self> {
            let path = Self::folder()?.join("desktop.json");
            let mut s: Self = serde_json::from_slice(&limited(&path, 512 * 1024)?)?;
            if !s.quality.valid() {
                s.quality = Quality::default()
            }
            if !clean(&s.name, 24) {
                s.name = Self::default().name
            }
            if ![30, 60, 90, 120, 144].contains(&s.fps) {
                s.fps = 60
            }
            s.scale = s.scale.clamp(80, 130);
            s.scroll_speed = s.scroll_speed.clamp(40, 200);
            s.volume = s.volume.min(100);
            s.music = s.music.min(100);
            let mut ids = std::collections::BTreeSet::new();
            s.projects.retain(|b| {
                b.parts.len() <= 58 && clean(&b.name, 40) && clean(&b.id, 64) && ids.insert(b.id.clone())
            });
            s.projects.truncate(128);
            for b in defaults() {
                if !s.projects.iter().any(|v| v.id == b.id) {
                    s.projects.push(b)
                }
            }
            s.keys
                .retain(|k, v| KEYS.iter().any(|a| a.0 == k) && valid_key(v));
            let mut active = std::collections::BTreeSet::new();
            if !KEYS.iter().all(|(name, _, _)| active.insert(s.key(name))) {
                s.keys.clear()
            }
            if s.port == 0 {
                s.port = w22_protocol::wire::DEFAULT_PORT
            }
            Ok(s)
        };
        read().unwrap_or_default()
    }
    pub fn save(&self) -> Result<()> {
        ensure!(clean(&self.name, 24), "NAME");
        atomic(
            &Self::folder()?,
            "desktop.json",
            &serde_json::to_vec_pretty(self)?,
        )
    }
    pub fn key(&self, action: &str) -> &str {
        self.keys
            .get(action)
            .map(String::as_str)
            .or_else(|| KEYS.iter().find(|k| k.0 == action).map(|k| k.2))
            .unwrap_or_default()
    }
    pub fn bind(&mut self, action: &str, key: &str) -> Result<(), String> {
        if !KEYS.iter().any(|a| a.0 == action) || !valid_key(key) {
            return Err("Системная клавиша".to_owned());
        }
        if let Some((_, name, _)) = KEYS.iter().find(|k| k.0 != action && self.key(k.0) == key) {
            return Err(name.to_string());
        }
        self.keys.insert(action.to_string(), key.to_string());
        Ok(())
    }
}
