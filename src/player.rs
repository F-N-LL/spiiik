//! Controla un proceso `mpv` en segundo plano a través de su socket IPC (JSON).

use eframe::egui;
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

#[derive(Clone, Default)]
pub struct Device {
    pub name: String,
    pub desc: String,
}

#[derive(Clone, Default)]
pub struct State {
    pub pos: i64,
    pub paused: bool,
    pub time: f64,
    pub duration: f64,
    pub volume: f64,
    pub device: String,
    /// Salidas para el menú: ya filtradas y con nombres cortos (ver `tidy_devices`).
    pub devices: Vec<Device>,
    /// Lista tal cual la da mpv (alsa, pulse, pipewire, jack…).
    pub raw_devices: Vec<Device>,
    pub error: Option<String>,
    /// Canciones en la cola de mpv.
    pub count: i64,
    /// Capítulo actual (-1 si no hay o aún no ha empezado el primero).
    pub chapter: i64,
    /// Capítulos del archivo actual: (inicio en segundos, título).
    pub chapters: Vec<(f64, String)>,
    /// Abriendo la canción (yt-dlp resolviendo, primer buffer) hasta que suena.
    pub loading: bool,
    /// Parada esperando datos (tras saltar o con la red lenta).
    pub buffering: bool,
}

impl State {
    /// Hay algo a lo que saltar con "siguiente" (ver spiiik.lua).
    pub fn has_next(&self) -> bool {
        let next_chapter = !self.chapters.is_empty() && self.chapter < self.chapters.len() as i64 - 1;
        let next_track = self.pos >= 0 && self.pos + 1 < self.count;
        next_chapter || next_track
    }

    /// Título del capítulo en el segundo `t`, con su número: (índice, título).
    pub fn chapter_at(&self, t: f64) -> Option<(usize, &str)> {
        let i = self.chapters.iter().rposition(|(start, _)| *start <= t)?;
        Some((i, self.chapters[i].1.as_str()))
    }
}

/// Carpeta de la sesión actual (`$XDG_RUNTIME_DIR/spiiik`): socket de mpv,
/// pid de la ventana y cola. Se borra sola al cerrar sesión, igual que mpv.
pub fn runtime_dir() -> PathBuf {
    let dir = std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into());
    let dir = PathBuf::from(dir).join("spiiik");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

/// Posiciones guardadas por canción (`~/.local/state/spiiik/watch_later`).
fn watch_later_dir() -> PathBuf {
    let base = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from).unwrap_or_else(|| {
        PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| ".".into())).join(".local/state")
    });
    let dir = base.join("spiiik").join("watch_later");
    let _ = std::fs::create_dir_all(&dir);
    dir
}

pub fn socket_path() -> PathBuf {
    runtime_dir().join("mpv.sock")
}

/// Envía un comando suelto al mpv en marcha (para los comandos de Waybar).
pub fn send_once(cmd: Value) -> bool {
    match UnixStream::connect(socket_path()) {
        Ok(mut s) => writeln!(s, "{}", json!({ "command": cmd })).is_ok(),
        Err(_) => false,
    }
}

/// Cierra el mpv en marcha guardando antes la posición de la canción.
pub fn quit_saving() {
    if send_once(json!(["script-message", "spiiik-save"])) {
        thread::sleep(Duration::from_millis(150));
        send_once(json!(["quit"]));
    }
}

pub struct Player {
    /// `None` si nos conectamos a un mpv que ya sonaba.
    child: Option<Child>,
    sock: Mutex<UnixStream>,
    path: PathBuf,
    /// Al minimizar, mpv sigue sonando cuando se cierra la ventana.
    keep: bool,
    pub state: Arc<Mutex<State>>,
}

impl Player {
    /// Se conecta al mpv de spiiik si ya está sonando (devuelve `true`) o lanza uno nuevo.
    pub fn start(device: &str, ctx: egui::Context) -> Result<(Self, bool), String> {
        let path = socket_path();
        let (child, stream, reused) = match UnixStream::connect(&path) {
            Ok(s) => (None, s, true),
            Err(_) => {
                let (child, s) = spawn_mpv(&path, device)?;
                (Some(child), s, false)
            }
        };
        let reader = stream.try_clone().map_err(|e| e.to_string())?;

        let state = Arc::new(Mutex::new(State { pos: -1, chapter: -1, volume: 100.0, ..Default::default() }));
        let st = state.clone();
        thread::spawn(move || {
            for line in BufReader::new(reader).lines() {
                let Ok(line) = line else { break };
                let Ok(v) = serde_json::from_str::<Value>(&line) else { continue };
                handle_event(&v, &mut st.lock().unwrap());
                ctx.request_repaint();
            }
        });

        let player = Player { child, sock: Mutex::new(stream), path, keep: false, state };
        let props = [
            "playlist-pos",
            "pause",
            "time-pos",
            "duration",
            "volume",
            "audio-device",
            "audio-device-list",
            "playlist-count",
            "chapter",
            "chapter-list",
            "paused-for-cache",
        ];
        for (i, p) in props.iter().enumerate() {
            player.send(json!(["observe_property", i + 1, p]));
        }
        Ok((player, reused))
    }

    /// Deja mpv sonando cuando se cierre la ventana.
    pub fn detach(&mut self) {
        self.keep = true;
    }

    pub fn kept(&self) -> bool {
        self.keep
    }

    pub fn send(&self, cmd: Value) {
        let mut s = self.sock.lock().unwrap();
        let _ = writeln!(s, "{}", json!({ "command": cmd }));
    }

    pub fn set(&self, prop: &str, val: Value) {
        self.send(json!(["set_property", prop, val]));
    }

    pub fn snapshot(&self) -> State {
        self.state.lock().unwrap().clone()
    }
}

fn spawn_mpv(path: &PathBuf, device: &str) -> Result<(Child, UnixStream), String> {
    let _ = std::fs::remove_file(path);
    let mut cmd = Command::new("mpv");
    cmd.args([
        "--idle=yes",
        "--no-video",
        "--no-terminal",
        "--audio-client-name=spiiik",
        // Misma salida para todas las canciones (Opus 48 kHz o AAC 44,1 kHz):
        // así mpv no cierra y reabre el audio al cambiar, que en Bluetooth suena a corte.
        "--audio-samplerate=48000",
        "--audio-format=floatp",
        // Empezar con 1 s de audio ya descargado en vez de con lo justo.
        "--cache-pause-initial=yes",
        "--cache-pause-wait=1",
        // Ir descargando 30 s por delante en vez de la canción entera de golpe:
        // en chips WiFi+Bluetooth combinados, las ráfagas de descarga al
        // empezar cada canción cortan el audio del altavoz Bluetooth.
        "--cache-secs=30",
        "--demuxer-readahead-secs=30",
    ])
    // Registro de esta sesión de mpv, para diagnosticar cortes y saltos.
    .arg(format!("--log-file={}", runtime_dir().join("mpv.log").display()))
    .arg(format!("--ytdl-format={}", crate::sources::FORMAT))
    .arg(format!("--input-ipc-server={}", path.display()));
    if !device.is_empty() {
        cmd.arg(format!("--audio-device={device}"));
    }
    // Script propio: recordar posiciones y anterior/siguiente por capítulos (ver spiiik.lua).
    let script = runtime_dir().join("spiiik.lua");
    let _ = std::fs::write(&script, include_str!("spiiik.lua"));
    cmd.args(["--resume-playback=yes", "--watch-later-options=start"])
        .arg(format!("--watch-later-directory={}", watch_later_dir().display()))
        .arg(format!("--script={}", script.display()));
    // Grupo de procesos propio: si se cierra la terminal o la ventana, mpv sigue.
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0);
    let child = cmd
        .spawn()
        .map_err(|e| format!("No se pudo lanzar mpv ({e}). ¿Está instalado?"))?;
    for _ in 0..50 {
        if let Ok(s) = UnixStream::connect(path) {
            return Ok((child, s));
        }
        thread::sleep(Duration::from_millis(100));
    }
    Err("mpv no respondió".into())
}

fn handle_event(v: &Value, s: &mut State) {
    match v["event"].as_str() {
        Some("property-change") => {
            let d = &v["data"];
            match v["name"].as_str().unwrap_or("") {
                "playlist-pos" => s.pos = d.as_i64().unwrap_or(-1),
                "pause" => s.paused = d.as_bool().unwrap_or(false),
                "time-pos" => s.time = d.as_f64().unwrap_or(0.0),
                "duration" => s.duration = d.as_f64().unwrap_or(0.0),
                "playlist-count" => s.count = d.as_i64().unwrap_or(0),
                "chapter" => s.chapter = d.as_i64().unwrap_or(-1),
                "chapter-list" => {
                    s.chapters = d
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|c| (c["time"].as_f64().unwrap_or(0.0), c["title"].as_str().unwrap_or("").to_string()))
                                .collect()
                        })
                        .unwrap_or_default()
                }
                "paused-for-cache" => s.buffering = d.as_bool().unwrap_or(false),
                "volume" => s.volume = d.as_f64().unwrap_or(100.0),
                "audio-device" => s.device = d.as_str().unwrap_or("").to_string(),
                "audio-device-list" => {
                    s.raw_devices = d
                        .as_array()
                        .map(|a| {
                            a.iter()
                                .map(|x| Device {
                                    name: x["name"].as_str().unwrap_or("").into(),
                                    desc: x["description"].as_str().unwrap_or("").into(),
                                })
                                .collect()
                        })
                        .unwrap_or_default();
                    s.devices = tidy_devices(&s.raw_devices);
                }
                _ => {}
            }
        }
        Some("start-file") => s.loading = true,
        // playback-restart: ya suena (tras cargar o tras un salto).
        Some("playback-restart") => s.loading = false,
        Some("end-file") => {
            s.loading = false;
            if v["reason"] == "error" {
                s.error = Some(format!(
                    "No se pudo reproducir: {}",
                    v["file_error"].as_str().unwrap_or("error desconocido")
                ));
            }
        }
        Some("file-loaded") => s.error = None,
        _ => {}
    }
}

/// Estado de cada salida según PipeWire (vía `pactl`): nombre del sink → disponible.
/// Los HDMI sin pantalla conectada salen como "no disponible".
fn sink_availability() -> std::collections::HashMap<String, bool> {
    let out = Command::new("pactl")
        .args(["-f", "json", "list", "sinks"])
        .env("LC_ALL", "C")
        .stderr(Stdio::null())
        .output();
    let Ok(out) = out else { return Default::default() };
    let Ok(Value::Array(sinks)) = serde_json::from_slice::<Value>(&out.stdout) else { return Default::default() };
    sinks
        .iter()
        .filter_map(|s| {
            let name = s["name"].as_str()?.to_string();
            let active = s["active_port"].as_str();
            let port = s["ports"].as_array().and_then(|ps| ps.iter().find(|p| p["name"].as_str() == active));
            let available = port.map_or(true, |p| p["availability"] != "not available");
            Some((name, available))
        })
        .collect()
}

/// Nombre corto: "Core Ultra … HD Audio Speaker" → "Altavoces internos",
/// "… HDMI / DisplayPort 1 Output (Stereo)" → "HDMI / DisplayPort 1", etc.
fn short_name(sink: &str, desc: &str) -> String {
    if sink.starts_with("bluez") {
        return desc.to_string();
    }
    if let Some(i) = desc.find("HDMI") {
        return desc[i..].replace(" Output", "").replace(" (Stereo)", "").trim().to_string();
    }
    let lower = desc.to_lowercase();
    if lower.ends_with("speaker") {
        return "Altavoces internos".into();
    }
    if lower.ends_with("headphones") {
        return "Auriculares".into();
    }
    let mut d = desc.to_string();
    for suffix in [" Estéreo analógico", " Analog Stereo", " Estéreo digital (IEC958)", " Digital Stereo (IEC958)"] {
        if let Some(stripped) = d.strip_suffix(suffix) {
            d = stripped.to_string();
        }
    }
    d
}

/// mpv ofrece cada salida varias veces (pipewire, pulse, alsa con todas sus
/// variantes surround…). Nos quedamos con "Predeterminada" y una entrada por
/// sink de PipeWire, sin los que no están conectados, Bluetooth primero.
fn tidy_devices(raw: &[Device]) -> Vec<Device> {
    let prefix = if raw.iter().any(|d| d.name.starts_with("pipewire/")) { "pipewire/" } else { "pulse/" };
    let avail = sink_availability();
    let mut list: Vec<Device> = raw
        .iter()
        .filter_map(|d| {
            let sink = d.name.strip_prefix(prefix)?;
            if avail.get(sink) == Some(&false) {
                return None;
            }
            Some(Device { name: d.name.clone(), desc: short_name(sink, &d.desc) })
        })
        .collect();
    list.sort_by_key(|d| !d.name.contains("bluez"));
    list.insert(0, Device { name: "auto".into(), desc: "Predeterminada".into() });
    list
}

/// Vuelve a mirar qué salidas están disponibles (al abrir el menú).
pub fn refresh_devices(state: &Mutex<State>) {
    let raw = state.lock().unwrap().raw_devices.clone();
    let devices = tidy_devices(&raw);
    state.lock().unwrap().devices = devices;
}

impl Drop for Player {
    fn drop(&mut self) {
        if self.keep {
            return;
        }
        // Cerrar guarda la posición (spiiik.lua); el script corre en su propio
        // hilo dentro de mpv, así que le damos un momento antes de salir.
        self.send(json!(["script-message", "spiiik-save"]));
        thread::sleep(Duration::from_millis(150));
        self.send(json!(["quit"]));
        thread::sleep(Duration::from_millis(100));
        if let Some(child) = &mut self.child {
            let _ = child.kill();
            let _ = child.wait();
        }
        let _ = std::fs::remove_file(&self.path);
    }
}
