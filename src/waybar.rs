//! `spiiik --waybar`: módulo custom de Waybar. Un botón play/pausa con el
//! título de la canción en el tooltip. Escribe una línea JSON cada vez que
//! cambia algo (escucha los eventos de mpv, sin sondeo). Si no hay nada
//! cargado, el texto va vacío y Waybar oculta el módulo.

use crate::library::Session;
use crate::player;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::time::Duration;

#[derive(Default)]
struct Now {
    title: String,
    paused: bool,
    pos: i64,
    count: i64,
}

pub fn run() -> ! {
    let mut last = String::new();
    loop {
        if let Ok(stream) = UnixStream::connect(player::socket_path()) {
            follow(stream, &mut last);
        }
        emit(&mut last, idle());
        std::thread::sleep(Duration::from_secs(1));
    }
}

fn follow(stream: UnixStream, last: &mut String) {
    let Ok(mut w) = stream.try_clone() else { return };
    for (i, p) in ["media-title", "pause", "playlist-pos", "playlist-count"].iter().enumerate() {
        if writeln!(w, "{}", json!({ "command": ["observe_property", i + 1, p] })).is_err() {
            return;
        }
    }
    let mut now = Now { pos: -1, ..Default::default() };
    for line in BufReader::new(stream).lines() {
        let Ok(line) = line else { return };
        let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
        if v["event"] != "property-change" {
            continue;
        }
        let d = &v["data"];
        match v["name"].as_str().unwrap_or("") {
            "media-title" => now.title = d.as_str().unwrap_or("").to_string(),
            "pause" => now.paused = d.as_bool().unwrap_or(false),
            "playlist-pos" => now.pos = d.as_i64().unwrap_or(-1),
            "playlist-count" => now.count = d.as_i64().unwrap_or(0),
            _ => continue,
        }
        emit(last, render(&now));
    }
}

fn idle() -> Value {
    json!({ "text": "", "class": "idle" })
}

fn render(now: &Now) -> Value {
    if now.count == 0 {
        return idle();
    }
    // Preferimos el título de spiiik (el de Spotify) al título de mpv.
    let session = Session::load();
    let title = match usize::try_from(now.pos).ok().and_then(|i| session.tracks.get(i)) {
        Some(t) => t.title.clone(),
        None if now.pos >= 0 && !now.title.is_empty() => now.title.clone(),
        None => "spiiik".to_string(),
    };
    let paused = now.paused || now.pos < 0;
    // Botón: sonando muestra pausa, en pausa muestra play (Font Awesome 6 Free).
    let icon = if paused { "\u{f04b}" } else { "\u{f04c}" };
    json!({ "text": icon, "tooltip": escape(&title), "class": if paused { "paused" } else { "playing" } })
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&#39;").replace('"', "&quot;")
}

fn emit(last: &mut String, v: Value) {
    let line = v.to_string();
    if line == *last {
        return;
    }
    let mut out = std::io::stdout().lock();
    if writeln!(out, "{line}").is_err() || out.flush().is_err() {
        std::process::exit(0); // Waybar cerró la tubería.
    }
    *last = line;
}
