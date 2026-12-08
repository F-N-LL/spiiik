//! Historial de URLs reproducidas y favoritos, guardado en
//! `~/.config/spiiik/library.json`.

use crate::sources::Track;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// Cuántas entradas no favoritas se guardan como máximo.
const MAX_RECENT: usize = 60;
/// Cuántas canciones guarda el historial.
const MAX_HISTORY: usize = 300;

#[derive(Clone, Serialize, Deserialize)]
pub struct Entry {
    pub url: String,
    pub title: String,
    pub subtitle: String,
    pub thumb: Option<String>,
    #[serde(default)]
    pub fav: bool,
    /// Se guardan las pistas para que volver a reproducir sea instantáneo.
    pub tracks: Vec<Track>,
}

impl Entry {
    /// `cover`: portada del álbum o playlist; si no hay, la de la primera pista.
    pub fn new(url: &str, collection: &str, cover: Option<&str>, tracks: &[Track]) -> Self {
        let first = &tracks[0];
        let (title, subtitle) = if tracks.len() > 1 {
            let name = if collection.is_empty() { first.title.clone() } else { collection.to_string() };
            (name, format!("{} canciones", tracks.len()))
        } else {
            (first.title.clone(), first.artist.clone())
        };
        Entry {
            url: url.trim().to_string(),
            title,
            subtitle,
            thumb: cover.map(String::from).or_else(|| first.thumb.clone()),
            fav: false,
            tracks: tracks.to_vec(),
        }
    }
}

/// Cola actual, para restaurarla al reabrir la ventana mientras mpv sigue
/// sonando. Vive en `$XDG_RUNTIME_DIR/spiiik/session.json`.
#[derive(Default, Serialize, Deserialize)]
pub struct Session {
    pub current_url: Option<String>,
    pub tracks: Vec<Track>,
    /// Posición original de cada pista (para quitar el aleatorio).
    #[serde(default)]
    pub order: Vec<usize>,
}

impl Session {
    fn path() -> PathBuf {
        crate::player::runtime_dir().join("session.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(current_url: &Option<String>, tracks: &[Track], order: &[usize]) {
        let s = Session { current_url: current_url.clone(), tracks: tracks.to_vec(), order: order.to_vec() };
        let Ok(b) = serde_json::to_vec(&s) else { return };
        // Escritura atómica: el módulo de Waybar la lee en cualquier momento.
        let tmp = Self::path().with_extension("json.tmp");
        if std::fs::write(&tmp, b).is_ok() {
            let _ = std::fs::rename(tmp, Self::path());
        }
    }

    pub fn clear() {
        let _ = std::fs::remove_file(Self::path());
    }
}

/// Una canción escuchada (al menos unos segundos) y cuándo, en segundos Unix.
#[derive(Clone, Serialize, Deserialize)]
pub struct Played {
    pub track: Track,
    pub at: u64,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Library {
    /// URLs pegadas (Recientes y Favoritos).
    pub entries: Vec<Entry>,
    /// Canciones escuchadas, la última primero, sin repetir.
    #[serde(default)]
    pub history: Vec<Played>,
}

pub fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".config"))
        .join("spiiik")
}

impl Library {
    fn path() -> PathBuf {
        config_dir().join("library.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    fn save(&self) {
        let path = Self::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(bytes) = serde_json::to_vec(self) else { return };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }

    /// Sube (o añade) la entrada arriba del todo, conservando su corazón.
    pub fn touch(&mut self, mut entry: Entry) {
        if let Some(i) = self.entries.iter().position(|e| e.url == entry.url) {
            entry.fav = self.entries.remove(i).fav;
        }
        self.entries.insert(0, entry);
        let mut recent = 0;
        self.entries.retain(|e| {
            if !e.fav {
                recent += 1;
            }
            e.fav || recent <= MAX_RECENT
        });
        self.save();
    }

    pub fn toggle_fav(&mut self, url: &str) {
        if let Some(e) = self.entries.iter_mut().find(|e| e.url == url) {
            e.fav = !e.fav;
            self.save();
        }
    }

    pub fn remove(&mut self, url: &str) {
        self.entries.retain(|e| e.url != url);
        self.save();
    }

    /// Busca una pista por lo que se le pasa a mpv en lo ya guardado.
    pub fn find_track(&self, target: &str) -> Option<&Track> {
        self.history
            .iter()
            .map(|p| &p.track)
            .chain(self.entries.iter().flat_map(|e| &e.tracks))
            .find(|t| t.target == target)
    }

    /// Apunta canciones escuchadas (en orden) y guarda una vez.
    pub fn add_played(&mut self, played: Vec<Played>) {
        if played.is_empty() {
            return;
        }
        for p in played {
            self.history.retain(|h| h.track.target != p.track.target);
            self.history.insert(0, p);
        }
        self.history.truncate(MAX_HISTORY);
        self.save();
    }

    pub fn forget_played(&mut self, target: &str) {
        self.history.retain(|h| h.track.target != target);
        self.save();
    }

    pub fn is_fav(&self, url: &str) -> bool {
        self.entries.iter().any(|e| e.url == url && e.fav)
    }
}
