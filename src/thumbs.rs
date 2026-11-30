//! Descarga miniaturas en segundo plano y las guarda como texturas de egui.

use eframe::egui;
use std::collections::HashMap;
use std::io::Read;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::thread;

type Done = (String, Option<egui::ColorImage>);

pub struct Thumbs {
    /// `None` = cargando o fallida.
    cache: HashMap<String, Option<egui::TextureHandle>>,
    req: Sender<String>,
    done: Receiver<Done>,
}

impl Thumbs {
    pub fn new(ctx: egui::Context) -> Self {
        let (req, req_rx) = channel::<String>();
        let (done_tx, done) = channel::<Done>();
        let req_rx = Arc::new(Mutex::new(req_rx));
        for _ in 0..4 {
            let (rx, tx, ctx) = (req_rx.clone(), done_tx.clone(), ctx.clone());
            thread::spawn(move || loop {
                let Ok(url) = rx.lock().unwrap().recv() else { break };
                let img = fetch(&url);
                if tx.send((url, img)).is_err() {
                    break;
                }
                ctx.request_repaint();
            });
        }
        Thumbs { cache: HashMap::new(), req, done }
    }

    pub fn get(&mut self, ctx: &egui::Context, url: &str) -> Option<egui::TextureId> {
        while let Ok((u, img)) = self.done.try_recv() {
            let tex = img.map(|i| ctx.load_texture(&u, i, egui::TextureOptions::LINEAR));
            self.cache.insert(u, tex);
        }
        match self.cache.get(url) {
            Some(t) => t.as_ref().map(|t| t.id()),
            None => {
                self.cache.insert(url.to_string(), None);
                let _ = self.req.send(url.to_string());
                None
            }
        }
    }
}

fn fetch(url: &str) -> Option<egui::ColorImage> {
    // Canciones de playlists de Spotify: la portada de su álbum sale del oEmbed.
    let oembed;
    let url = if url.starts_with("https://open.spotify.com/oembed") {
        let v: serde_json::Value = serde_json::from_str(&ureq::get(url).call().ok()?.into_string().ok()?).ok()?;
        oembed = v["thumbnail_url"].as_str()?.to_string();
        oembed.as_str()
    } else {
        url
    };
    let mut buf = Vec::new();
    ureq::get(url)
        .call()
        .ok()?
        .into_reader()
        .take(10_000_000)
        .read_to_end(&mut buf)
        .ok()?;
    let img = square(image::load_from_memory(&buf).ok()?).thumbnail(160, 160).to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    Some(egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw()))
}

/// Recorta al centro en cuadrado. Si la imagen no es cuadrada (miniaturas de
/// YouTube), quita antes las franjas negras de arriba y abajo.
fn square(img: image::DynamicImage) -> image::DynamicImage {
    let (w, h) = (img.width(), img.height());
    if w == 0 || h == 0 || w == h {
        return img;
    }
    let rgba = img.to_rgba8();
    let dark_row = |y: u32| {
        (0..w).step_by(4).all(|x| {
            let p = rgba.get_pixel(x, y);
            (p[0] as u32 + p[1] as u32 + p[2] as u32) < 60
        })
    };
    let mut top = 0;
    while top < h / 4 && dark_row(top) {
        top += 1;
    }
    let mut bottom = h;
    while bottom > h * 3 / 4 && dark_row(bottom - 1) {
        bottom -= 1;
    }
    let content_h = bottom - top;
    let side = w.min(content_h);
    img.crop_imm((w - side) / 2, top + (content_h - side) / 2, side, side)
}
