mod library;
mod player;
mod sources;
mod thumbs;
mod ui;
mod waybar;

use eframe::egui::{self, pos2, vec2, Align, Layout, Rect, RichText, Sense, Vec2, ViewportCommand};
use library::{Entry, Library, Played, Session};
use player::{Device, Player, State};
use serde_json::json;
use sources::Track;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread;
use std::time::{Duration, Instant};
use thumbs::Thumbs;
use ui::{Icon, ERROR, MUTED, TEXT};

const WIDTH: f32 = 380.0;
const COMPACT_H: f32 = 202.0;
const EXPANDED_H: f32 = 580.0;

/// (añadir a la cola, url, resultado)
type Resolved = (bool, String, Result<sources::Resolved, String>);

fn gui_pid_file() -> PathBuf {
    player::runtime_dir().join("gui.pid")
}

/// Pid de la ventana de spiiik, si está abierta.
fn running_gui() -> Option<u32> {
    let pid: u32 = std::fs::read_to_string(gui_pid_file()).ok()?.trim().parse().ok()?;
    if pid == std::process::id() {
        return None;
    }
    let cmdline = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
    let cmdline = String::from_utf8_lossy(&cmdline);
    (cmdline.contains("spiiik") && !cmdline.contains("--waybar")).then_some(pid)
}

/// Cierra la ventana; mpv sigue sonando (tiene su propio grupo de procesos)
/// y la cola ya está guardada en la sesión.
fn close_gui(pid: u32) {
    let _ = Command::new("kill").args(["-TERM", &pid.to_string()]).status();
    let _ = std::fs::remove_file(gui_pid_file());
}

/// Trae la ventana abierta al frente (Niri).
fn focus_gui(pid: u32) {
    let Ok(out) = Command::new("niri").args(["msg", "-j", "windows"]).output() else { return };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&out.stdout) else { return };
    let id = v.as_array().into_iter().flatten().find(|w| w["pid"] == pid).and_then(|w| w["id"].as_u64());
    if let Some(id) = id {
        let _ = Command::new("niri").args(["msg", "action", "focus-window", "--id", &id.to_string()]).status();
    }
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|a| a == flag);

    // Comandos para Waybar / terminal.
    if has("--waybar") {
        waybar::run();
    }
    for (flag, cmd) in [
        ("--pause", json!(["cycle", "pause"])),
        ("--next", json!(["script-message", "spiiik-next"])),
        ("--prev", json!(["script-message", "spiiik-prev"])),
    ] {
        if has(flag) {
            player::send_once(cmd);
            return Ok(());
        }
    }
    if has("--quit") {
        if let Some(pid) = running_gui() {
            close_gui(pid);
        }
        player::quit_saving();
        Session::clear();
        return Ok(());
    }
    // Una sola ventana: `--toggle` la oculta si está abierta; si no, la trae al frente.
    if let Some(pid) = running_gui() {
        if has("--toggle") {
            close_gui(pid);
        } else {
            focus_gui(pid);
        }
        return Ok(());
    }

    let expanded = has("--expanded");
    let url = args.iter().find(|a| !a.starts_with("--")).cloned();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("spiiik")
            .with_app_id("spiiik")
            .with_decorations(false)
            .with_inner_size([WIDTH, if expanded { EXPANDED_H } else { COMPACT_H }])
            .with_min_inner_size([300.0, COMPACT_H]),
        ..Default::default()
    };
    eframe::run_native(
        "spiiik",
        options,
        Box::new(move |cc| Ok(Box::new(App::new(cc, expanded, url)))),
    )
}

#[derive(Clone, Copy, PartialEq)]
enum Tab {
    Recent,
    History,
    Favs,
    Queue,
}

struct App {
    player: Result<Player, String>,
    thumbs: Thumbs,
    library: Library,
    url: String,
    tracks: Vec<Track>,
    current_url: Option<String>,
    loading: bool,
    status: Option<(String, bool, Instant)>,
    seek: Option<f64>,
    expanded: bool,
    tab: Tab,
    /// Aleatorio activado (se recuerda en `~/.config/spiiik/shuffle`).
    shuffle: bool,
    /// Posición original de cada pista de `tracks`: con aleatorio `tracks`
    /// (y la cola de mpv) va barajada, y esto permite volver al orden normal.
    order: Vec<usize>,
    last_played_check: Instant,
    tx: Sender<Resolved>,
    rx: Receiver<Resolved>,
}

fn device_file() -> std::path::PathBuf {
    library::config_dir().join("device")
}

fn shuffle_file() -> std::path::PathBuf {
    library::config_dir().join("shuffle")
}

/// Permutación aleatoria de 0..n (Fisher-Yates con un xorshift sembrado
/// con el reloj: para barajar canciones basta).
fn shuffled(n: usize) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.as_nanos() as u64);
    let mut x = nanos | 1;
    for i in (1..n).rev() {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        v.swap(i, (x % (i as u64 + 1)) as usize);
    }
    v
}

/// Reordena la cola de mpv sin cortar lo que suena: `perm[i]` es el índice
/// actual de la pista que debe quedar en la posición i.
fn reorder_mpv(player: &Player, perm: &[usize]) {
    let mut sim: Vec<usize> = (0..perm.len()).collect();
    for (i, want) in perm.iter().enumerate() {
        let Some(j) = sim.iter().position(|x| x == want) else { continue };
        if j != i {
            player.send(json!(["playlist-move", j, i]));
            let x = sim.remove(j);
            sim.insert(i, x);
        }
    }
}

fn device_name(d: &Device) -> String {
    if d.name.contains("bluez") {
        format!("Bluetooth · {}", d.desc)
    } else {
        d.desc.clone()
    }
}

fn fmt_time(secs: f64) -> String {
    let s = secs.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

/// "hace 5 min", "ayer"… para el historial.
fn ago(at: u64) -> String {
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    let m = now.saturating_sub(at) / 60;
    match m {
        0 => "ahora".into(),
        1..=59 => format!("hace {m} min"),
        60..=1439 => format!("hace {} h", m / 60),
        1440..=2879 => "ayer".into(),
        _ => format!("hace {} días", m / 1440),
    }
}

/// Carga pistas en mpv: reemplazando la cola o añadiéndolas al final.
fn load(player: &Player, tracks: &[Track], append: bool) {
    if !append {
        player.send(json!(["playlist-clear"]));
    }
    for (i, t) in tracks.iter().enumerate() {
        if let Some(d) = &t.direct {
            player.send(json!(["script-message", "spiiik-direct", t.target, d]));
        }
        let mode = if append { "append-play" } else if i == 0 { "replace" } else { "append" };
        player.send(json!(["loadfile", t.target, mode]));
    }
    if !append {
        player.set("pause", json!(false));
    }
}

impl App {
    fn new(cc: &eframe::CreationContext, expanded: bool, url: Option<String>) -> Self {
        ui::setup_fonts(&cc.egui_ctx);
        ui::setup_style(&cc.egui_ctx);
        let saved = std::fs::read_to_string(device_file()).unwrap_or_default();
        let (tx, rx) = channel();
        // Si mpv ya sonaba (ventana minimizada), recuperamos su cola.
        let (player, session) = match Player::start(saved.trim(), cc.egui_ctx.clone()) {
            Ok((p, true)) => (Ok(p), Session::load()),
            Ok((p, false)) => {
                Session::clear();
                (Ok(p), Session::default())
            }
            Err(e) => (Err(e), Session::default()),
        };
        let _ = std::fs::write(gui_pid_file(), std::process::id().to_string());
        let mut app = App {
            player,
            thumbs: Thumbs::new(cc.egui_ctx.clone()),
            library: Library::load(),
            url: url.unwrap_or_default(),
            order: if session.order.len() == session.tracks.len() {
                session.order
            } else {
                (0..session.tracks.len()).collect()
            },
            tracks: session.tracks,
            current_url: session.current_url,
            loading: false,
            status: None,
            seek: None,
            expanded,
            tab: Tab::Recent,
            shuffle: shuffle_file().exists(),
            last_played_check: Instant::now(),
            tx,
            rx,
        };
        app.collect_played();
        if !app.url.is_empty() {
            app.open(&cc.egui_ctx, false);
        }
        app
    }

    fn set_status(&mut self, ctx: &egui::Context, msg: impl Into<String>, error: bool) {
        self.status = Some((msg.into(), error, Instant::now()));
        ctx.request_repaint_after(Duration::from_secs(5));
    }

    fn open(&mut self, ctx: &egui::Context, append: bool) {
        if self.loading || self.url.trim().is_empty() {
            return;
        }
        self.loading = true;
        let (url, tx, ctx) = (self.url.trim().to_string(), self.tx.clone(), ctx.clone());
        thread::spawn(move || {
            let res = sources::resolve(&url);
            let _ = tx.send((append, url, res));
            ctx.request_repaint();
        });
    }

    fn on_resolved(&mut self, ctx: &egui::Context, append: bool, url: String, res: Result<sources::Resolved, String>) {
        self.loading = false;
        let Ok(player) = &self.player else { return };
        match res {
            Err(e) => self.set_status(ctx, e, true),
            Ok(sources::Resolved { name, cover, tracks }) => {
                self.library.touch(Entry::new(&url, &name, cover.as_deref(), &tracks));
                let append = append && !self.tracks.is_empty();
                // Con aleatorio, lo nuevo entra ya barajado.
                let perm = if self.shuffle { shuffled(tracks.len()) } else { (0..tracks.len()).collect() };
                let tracks: Vec<Track> = perm.iter().map(|&i| tracks[i].clone()).collect();
                load(player, &tracks, append);
                if append {
                    let n = tracks.len();
                    let base = self.order.len();
                    self.order.extend(perm.iter().map(|i| base + i));
                    self.tracks.extend(tracks);
                    self.set_status(ctx, format!("{n} añadida(s) a la cola"), false);
                } else {
                    self.tracks = tracks;
                    self.order = perm;
                    self.current_url = Some(url);
                    self.status = None;
                }
                self.save_session();
                self.url.clear();
            }
        }
    }

    fn save_session(&self) {
        Session::save(&self.current_url, &self.tracks, &self.order);
    }

    /// Activa o quita el aleatorio sin cortar lo que suena. Al activarlo, la
    /// canción actual pasa a ser la primera y el resto se baraja detrás; al
    /// quitarlo, la cola vuelve a su orden y sigue desde la actual.
    fn set_shuffle(&mut self, on: bool, pos: i64) {
        self.shuffle = on;
        let _ = std::fs::create_dir_all(library::config_dir());
        if on {
            let _ = std::fs::write(shuffle_file(), "");
        } else {
            let _ = std::fs::remove_file(shuffle_file());
        }
        let Ok(player) = &self.player else { return };
        let n = self.tracks.len();
        let perm: Vec<usize> = if on {
            let cur = usize::try_from(pos).ok().filter(|&p| p < n);
            let rest: Vec<usize> = (0..n).filter(|&i| Some(i) != cur).collect();
            cur.into_iter().chain(shuffled(rest.len()).into_iter().map(|k| rest[k])).collect()
        } else {
            let mut p: Vec<usize> = (0..n).collect();
            p.sort_by_key(|&i| self.order[i]);
            p
        };
        reorder_mpv(player, &perm);
        player.send(json!(["script-message", "spiiik-prefetch"]));
        self.tracks = perm.iter().map(|&i| self.tracks[i].clone()).collect();
        self.order = perm.iter().map(|&i| self.order[i]).collect();
        self.save_session();
    }

    /// Pasa al historial lo que spiiik.lua ha apuntado como escuchado
    /// (`played.log`), también lo que sonó con la ventana cerrada.
    fn collect_played(&mut self) {
        self.last_played_check = Instant::now();
        let log = player::runtime_dir().join("played.log");
        // Se renombra antes de leer: si mpv apunta otra a la vez, va a un
        // played.log nuevo y no se pierde.
        let taken = log.with_extension(format!("log.{}", std::process::id()));
        if std::fs::rename(&log, &taken).is_err() {
            return;
        }
        let text = std::fs::read_to_string(&taken).unwrap_or_default();
        let _ = std::fs::remove_file(&taken);
        #[derive(serde::Deserialize)]
        struct Line {
            target: String,
            at: u64,
        }
        let played: Vec<Played> = text
            .lines()
            .filter_map(|l| serde_json::from_str::<Line>(l).ok())
            .filter_map(|l| {
                let track = self.tracks.iter().find(|t| t.target == l.target).or_else(|| self.library.find_track(&l.target))?;
                Some(Played { track: track.clone(), at: l.at })
            })
            .collect();
        self.library.add_played(played);
    }

    /// Vuelve a poner una canción del historial (sustituye la cola).
    fn play_track(&mut self, track: Track) {
        let Ok(player) = &self.player else { return };
        load(player, std::slice::from_ref(&track), false);
        self.tracks = vec![track];
        self.order = vec![0];
        self.current_url = None;
        self.status = None;
        self.save_session();
    }

    fn play_entry(&mut self, entry: Entry) {
        let Ok(player) = &self.player else { return };
        let perm = if self.shuffle { shuffled(entry.tracks.len()) } else { (0..entry.tracks.len()).collect() };
        self.tracks = perm.iter().map(|&i| entry.tracks[i].clone()).collect();
        self.order = perm;
        load(player, &self.tracks, false);
        self.current_url = Some(entry.url.clone());
        self.status = None;
        self.save_session();
        self.library.touch(entry);
    }

    /// Línea de estado que sustituye al artista: buscando, errores, avisos.
    fn status_line(&self, st: &State) -> Option<(String, bool)> {
        if self.loading {
            return Some(("Buscando…".into(), false));
        }
        if st.loading || st.buffering {
            return Some(("Cargando…".into(), false));
        }
        if let Some((m, err, t)) = &self.status {
            if t.elapsed() < Duration::from_secs(5) {
                return Some((m.clone(), *err));
            }
        }
        st.error.clone().map(|e| (e, true))
    }
}

impl eframe::App for App {
    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        ui::BG.to_normalized_gamma_f32()
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        while let Ok((append, url, res)) = self.rx.try_recv() {
            self.on_resolved(ctx, append, url, res);
        }
        if self.last_played_check.elapsed() > Duration::from_secs(3) {
            self.collect_played();
        }

        // Acciones que necesitan `&mut self` se aplican tras pintar.
        let mut go: Option<bool> = None;
        let mut play: Option<Entry> = None;
        let mut replay: Option<Track> = None;
        let mut forget: Option<String> = None;
        let mut fav: Option<String> = None;
        let mut remove: Option<String> = None;
        let mut jump: Option<usize> = None;
        let mut device: Option<String> = None;
        let mut toggle = false;
        let mut shuffle_click = false;
        // Esc minimiza (salvo mientras se escribe en el campo de URL).
        let mut minimize =
            ctx.input(|i| i.key_pressed(egui::Key::Escape)) && ctx.memory(|m| m.focused().is_none());

        let frame =egui::Frame::none().fill(ui::BG).inner_margin(egui::Margin::same(14.0));
        // En mosaico (columna de niri a toda altura) el compositor decide el
        // tamaño: el historial se ve siempre y sobra el botón de desplegar.
        let tiled = ctx.screen_rect().height() > EXPANDED_H + 20.0;
        egui::CentralPanel::default().frame(frame).show(ctx, |ui| {
            // Arrastrar desde un hueco mueve la ventana (no hay barra de título).
            // Con Sense::click_and_drag el arrastre solo empieza tras mover el
            // ratón unos píxeles; con solo `drag` empezaba al pulsar, también
            // sobre los botones, y el compositor se quedaba el clic (⏭ "no iba").
            // En mosaico no hace falta: la columna se mueve con el compositor.
            let bg = ui.interact(ctx.screen_rect(), ui.id().with("drag"), Sense::click_and_drag());
            if bg.drag_started() && !tiled {
                ctx.send_viewport_cmd(ViewportCommand::StartDrag);
            }

            let player = match &self.player {
                Ok(p) => p,
                Err(e) => {
                    ui.centered_and_justified(|ui| ui.label(RichText::new(e).color(ERROR)));
                    return;
                }
            };
            let st = player.snapshot();

            // --- URL ---
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                // El "+" va dentro del campo (hueco de 34 px a la derecha) y fuera
                // queda minimizar. desired_width no incluye el margen interior.
                let margin = egui::Margin { left: 10.0, right: 34.0, top: 8.0, bottom: 8.0 };
                let r = ui.add(
                    egui::TextEdit::singleline(&mut self.url)
                        .hint_text(RichText::new("Pega una URL de YouTube o Spotify").color(MUTED))
                        .desired_width(ui.available_width() - 36.0 - margin.left - margin.right)
                        .margin(margin),
                );
                if r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = Some(false);
                }
                // egui 0.29 devuelve el rect interior (sin margen); el "+" va en el
                // hueco del margen derecho, fuera de la zona del texto.
                let outer = Rect::from_min_max(
                    r.rect.min - vec2(margin.left, margin.top),
                    r.rect.max + vec2(margin.right, margin.bottom),
                );
                // Sin foco, una URL larga se funde antes del "+" en vez de cortarse en seco.
                if !r.has_focus() {
                    ui::fade_right(ui, outer.shrink(1.0), margin.right - 1.0, 16.0, 9.0);
                }
                let plus = Rect::from_center_size(pos2(outer.right() - 18.0, outer.center().y), Vec2::splat(26.0));
                if ui::icon_at(ui, plus, ui.id().with("plus"), Icon::Plus).on_hover_text("Añadir a la cola").clicked() {
                    go = Some(true);
                }
                let hint = "Minimizar: sigue sonando y vuelve desde la barra (Esc)";
                if ui::icon_button(ui, Icon::Minimize, 30.0).on_hover_text(hint).clicked() {
                    minimize = true;
                }
            });

            // --- Sonando ahora ---
            ui.add_space(12.0);
            let current = usize::try_from(st.pos).ok().and_then(|i| self.tracks.get(i)).cloned();
            let status = self.status_line(&st);
            ui.horizontal(|ui| {
                let size = 52.0;
                let (r, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
                let tex = current.as_ref().and_then(|t| t.thumb.as_deref()).and_then(|u| self.thumbs.get(ctx, u));
                ui::thumb(ui, r, tex, 8.0);
                ui.add_space(2.0);

                let controls_w = 30.0 + 38.0 + 30.0 + 3.0 * 4.0;
                let text_w = (ui.available_width() - controls_w - 6.0).max(40.0);
                ui.allocate_ui_with_layout(vec2(text_w, size), Layout::top_down(Align::Min), |ui| {
                    // Ocupa todo el ancho aunque el título sea corto, para que
                    // los controles queden siempre a la derecha.
                    ui.set_min_width(text_w);
                    ui.spacing_mut().item_spacing.y = 3.0;
                    ui.add_space(8.0);
                    match &current {
                        Some(t) => ui.add(ui::text(&t.title, 14.5, TEXT)),
                        None => ui.add(ui::text("Nada sonando", 14.5, MUTED)),
                    };
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.0;
                        if self.loading || st.loading || st.buffering {
                            ui.add(egui::Spinner::new().size(11.0).color(MUTED));
                        }
                        // Con capítulos (mixes) se ve en cuál estás; si no, el artista.
                        let chapter = st
                            .chapter_at(st.time)
                            .map(|(i, name)| format!("{name} · {}/{}", i + 1, st.chapters.len()));
                        match (&status, chapter) {
                            (Some((m, err)), _) => ui.add(ui::text(m, 12.0, if *err { ERROR } else { MUTED })),
                            (None, Some(ch)) => ui.add(ui::text(&ch, 12.0, MUTED)),
                            (None, None) => ui.add(ui::text(current.as_ref().map_or("", |t| &t.artist), 12.0, MUTED)),
                        };
                    });
                });

                ui.spacing_mut().item_spacing.x = 4.0;
                // Anterior/siguiente: por capítulos si los hay, si no por canciones (spiiik.lua).
                let prev_hint = if st.chapters.is_empty() { "Anterior" } else { "Capítulo anterior" };
                if ui::icon_button_if(ui, Icon::Prev, 30.0, st.pos >= 0).on_hover_text(prev_hint).clicked() {
                    player.send(json!(["script-message", "spiiik-prev"]));
                }
                if ui::play_button(ui, st.paused || st.pos < 0, st.pos >= 0 && (st.loading || st.buffering), 38.0).clicked() {
                    player.send(json!(["cycle", "pause"]));
                }
                let next_hint = if st.chapters.is_empty() { "Siguiente" } else { "Capítulo siguiente" };
                if ui::icon_button_if(ui, Icon::Next, 30.0, st.has_next()).on_hover_text(next_hint).clicked() {
                    player.send(json!(["script-message", "spiiik-next"]));
                }
            });

            // --- Progreso ---
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let dur = st.duration;
                let t = self.seek.unwrap_or(st.time);
                ui.add_sized([34.0, 16.0], ui::text(&fmt_time(t), 11.0, MUTED));
                let w = ui.available_width() - 40.0;
                let frac = if dur > 0.0 { (t / dur) as f32 } else { 0.0 };
                // Los capítulos se marcan como cortes en la barra.
                let marks: Vec<f32> = if dur > 0.0 {
                    st.chapters.iter().map(|(start, _)| (start / dur) as f32).collect()
                } else {
                    Vec::new()
                };
                let (r, p) = ui::bar(ui, frac, w, &marks);
                if dur > 0.0 {
                    // Burbuja con el minuto bajo el ratón (o el que arrastras) y su capítulo.
                    let x = if r.dragged() { p.map(|f| r.rect.left() + r.rect.width() * f) } else { r.hover_pos().map(|h| h.x) };
                    if let Some(x) = x {
                        let x = x.clamp(r.rect.left(), r.rect.right());
                        let at = (x - r.rect.left()) as f64 / r.rect.width() as f64 * dur;
                        let label = match st.chapter_at(at) {
                            Some((_, name)) if !name.is_empty() => format!("{} · {name}", fmt_time(at)),
                            _ => fmt_time(at),
                        };
                        ui::bubble(ui, pos2(x, r.rect.top()), &label);
                    }
                    if let (true, Some(p)) = (r.dragged(), p) {
                        self.seek = Some(p as f64 * dur);
                    }
                    if r.clicked() {
                        if let Some(p) = p {
                            player.set("time-pos", json!(p as f64 * dur));
                        }
                        self.seek = None;
                    } else if r.drag_stopped() {
                        if let Some(s) = self.seek.take() {
                            player.set("time-pos", json!(s));
                        }
                    }
                }
                ui.add_sized([34.0, 16.0], ui::text(&fmt_time(dur), 11.0, MUTED));
            });

            // --- Salida, corazón, volumen, desplegar ---
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let cur = st.devices.iter().find(|d| d.name == st.device);
                let label = match cur {
                    Some(d) => device_name(d),
                    None if st.device.is_empty() || st.device == "auto" => "Predeterminada".into(),
                    None => "Salida de audio".into(),
                };
                // Más estrecho si la ventana lo es, para no pisar los botones.
                let label_w = (ui.available_width() - 175.0).clamp(110.0, 180.0);
                let (rect, resp) = ui.allocate_exact_size(vec2(label_w, 26.0), Sense::click());
                if resp.hovered() {
                    ui.painter().rect_filled(rect, 8.0, ui::SURFACE);
                }
                let icon_r = Rect::from_center_size(rect.left_center() + vec2(14.0, 0.0), Vec2::splat(12.0));
                ui::paint_icon(ui.painter(), icon_r, Icon::Speaker, MUTED);
                let text_r = Rect::from_min_max(rect.min + vec2(28.0, 5.0), rect.max - vec2(6.0, 4.0));
                ui::put_left(ui, text_r, ui::text(&label, 12.0, if resp.hovered() { TEXT } else { MUTED }));
                let resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
                let popup = ui.make_persistent_id("devices");
                if resp.clicked() {
                    if !ui.memory(|m| m.is_popup_open(popup)) {
                        player::refresh_devices(&player.state);
                    }
                    ui.memory_mut(|m| m.toggle_popup(popup));
                }
                // Hacia arriba: debajo de esta fila no queda ventana en el modo compacto.
                egui::popup::popup_above_or_below_widget(
                    ui,
                    popup,
                    &resp,
                    egui::AboveOrBelow::Above,
                    egui::PopupCloseBehavior::CloseOnClick,
                    |ui| {
                        ui.set_min_width(280.0);
                        let devices = player.state.lock().unwrap().devices.clone();
                        egui::ScrollArea::vertical().max_height(130.0).show(ui, |ui| {
                            for d in &devices {
                                let sel = d.name == st.device;
                                let txt = RichText::new(device_name(d)).size(13.0).color(if sel { TEXT } else { MUTED });
                                if ui.selectable_label(sel, txt).clicked() {
                                    device = Some(d.name.clone());
                                }
                            }
                        });
                    },
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 4.0;
                    if !tiled {
                        let chevron = if self.expanded { Icon::ChevronUp } else { Icon::ChevronDown };
                        let hint = if self.expanded { "Ocultar" } else { "Recientes, historial y favoritos" };
                        if ui::icon_button(ui, chevron, 26.0).on_hover_text(hint).clicked() {
                            toggle = true;
                        }
                        ui.add_space(4.0);
                    }
                    let (r, p) = ui::bar(ui, (st.volume / 100.0) as f32, 64.0, &[]);
                    if r.dragged() || r.clicked() {
                        if let Some(p) = p {
                            player.set("volume", json!((p * 100.0).round()));
                        }
                    }
                    ui.add_space(4.0);
                    let hint = if self.shuffle { "Aleatorio: activado" } else { "Aleatorio" };
                    if ui::icon_button(ui, Icon::Shuffle(self.shuffle), 26.0).on_hover_text(hint).clicked() {
                        shuffle_click = true;
                    }
                    if let Some(u) = &self.current_url {
                        let is_fav = self.library.is_fav(u);
                        let hint = if is_fav { "Quitar de favoritos" } else { "Añadir a favoritos" };
                        if ui::icon_button(ui, Icon::Heart(is_fav), 26.0).on_hover_text(hint).clicked() {
                            fav = Some(u.clone());
                        }
                    }
                });
            });

            if !self.expanded && !tiled {
                return;
            }

            // --- Recientes / Favoritos / Cola ---
            ui.add_space(14.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 16.0;
                ui.add_space(4.0);
                for (t, name) in
                    [(Tab::Recent, "Recientes"), (Tab::History, "Historial"), (Tab::Favs, "Favoritos"), (Tab::Queue, "Cola")]
                {
                    if ui::tab(ui, name, self.tab == t).clicked() {
                        self.tab = t;
                    }
                }
            });
            ui.add_space(10.0);
            ui.spacing_mut().item_spacing.y = 2.0;

            let empty = |ui: &mut egui::Ui, msg: &str| {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| ui.label(RichText::new(msg).size(12.5).color(MUTED)));
            };
            match self.tab {
                Tab::Queue => {
                    if self.tracks.is_empty() {
                        return empty(ui, "La cola está vacía");
                    }
                    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ui::ROW_H, self.tracks.len(), |ui, range| {
                        for i in range {
                            let t = &self.tracks[i];
                            let tex = t.thumb.as_deref().and_then(|u| self.thumbs.get(ctx, u));
                            let id = ui.id().with(("q", i));
                            if ui::row(ui, id, tex, &t.title, &t.artist, i as i64 == st.pos, None, None).clicked {
                                jump = Some(i);
                            }
                        }
                    });
                }
                Tab::History => {
                    let history = &self.library.history;
                    if history.is_empty() {
                        return empty(ui, "Las canciones que escuches aparecerán aquí");
                    }
                    let playing = current.as_ref().map(|t| t.target.as_str());
                    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ui::ROW_H, history.len(), |ui, range| {
                        for h in &history[range] {
                            let t = &h.track;
                            let tex = t.thumb.as_deref().and_then(|u| self.thumbs.get(ctx, u));
                            let sub = if t.artist.is_empty() { ago(h.at) } else { format!("{} · {}", t.artist, ago(h.at)) };
                            let id = ui.id().with(("h", &t.target));
                            let out = ui::row(ui, id, tex, &t.title, &sub, playing == Some(t.target.as_str()), None, Some("Quitar del historial"));
                            if out.remove {
                                forget = Some(t.target.clone());
                            } else if out.clicked {
                                replay = Some(t.clone());
                            }
                        }
                    });
                }
                Tab::Recent | Tab::Favs => {
                    let only_favs = self.tab == Tab::Favs;
                    let items: Vec<&Entry> = self.library.entries.iter().filter(|e| !only_favs || e.fav).collect();
                    if items.is_empty() {
                        let msg = if only_favs {
                            "Marca algo con el corazón y aparecerá aquí"
                        } else {
                            "Lo que reproduzcas aparecerá aquí"
                        };
                        return empty(ui, msg);
                    }
                    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, ui::ROW_H, items.len(), |ui, range| {
                        for e in &items[range] {
                            let tex = e.thumb.as_deref().and_then(|u| self.thumbs.get(ctx, u));
                            let active = self.current_url.as_deref() == Some(e.url.as_str());
                            let id = ui.id().with(("e", &e.url));
                            let out = ui::row(ui, id, tex, &e.title, &e.subtitle, active, Some(e.fav), Some("Quitar de Recientes"));
                            if out.heart {
                                fav = Some(e.url.clone());
                            } else if out.remove {
                                remove = Some(e.url.clone());
                            } else if out.clicked {
                                play = Some((*e).clone());
                            }
                        }
                    });
                }
            }
        });

        if let Some(append) = go {
            self.open(ctx, append);
        }
        if let Some(e) = play {
            self.play_entry(e);
        }
        if let Some(t) = replay {
            self.play_track(t);
        }
        if let Some(t) = forget {
            self.library.forget_played(&t);
        }
        if let Some(u) = fav {
            self.library.toggle_fav(&u);
        }
        if let Some(u) = remove {
            self.library.remove(&u);
        }
        if let (Some(i), Ok(p)) = (jump, &self.player) {
            p.set("playlist-pos", json!(i));
            p.set("pause", json!(false));
        }
        if let (Some(d), Ok(p)) = (device, &self.player) {
            p.set("audio-device", json!(d));
            let _ = std::fs::create_dir_all(library::config_dir());
            let _ = std::fs::write(device_file(), d);
        }
        if shuffle_click {
            let pos = match &self.player {
                Ok(p) => p.snapshot().pos,
                Err(_) => -1,
            };
            self.set_shuffle(!self.shuffle, pos);
        }
        if toggle {
            self.expanded = !self.expanded;
            let w = ctx.screen_rect().width();
            let h = if self.expanded { EXPANDED_H } else { COMPACT_H };
            ctx.send_viewport_cmd(ViewportCommand::InnerSize(vec2(w, h)));
        }
        if minimize {
            // Sin nada cargado no hay nada que dejar sonando: se cierra del todo.
            if let Ok(p) = &mut self.player {
                if !self.tracks.is_empty() {
                    p.detach();
                }
            }
            ctx.send_viewport_cmd(ViewportCommand::Close);
        }
    }
}

impl Drop for App {
    fn drop(&mut self) {
        self.collect_played();
        let mine = std::fs::read_to_string(gui_pid_file()).is_ok_and(|s| s.trim() == std::process::id().to_string());
        if mine {
            let _ = std::fs::remove_file(gui_pid_file());
        }
        // Cerrar de verdad (Mod+Q) para mpv y olvida la cola; minimizar la conserva.
        if !matches!(&self.player, Ok(p) if p.kept()) {
            Session::clear();
        }
    }
}
