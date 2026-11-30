//! Convierte una URL (YouTube, Spotify o cualquier web que soporte yt-dlp)
//! en una lista de pistas con título, artista, miniatura y qué debe reproducir mpv.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::process::Command;

#[derive(Clone, Serialize, Deserialize)]
pub struct Track {
    pub title: String,
    pub artist: String,
    pub thumb: Option<String>,
    /// Lo que se le pasa a mpv: una URL, o `ytdl://ytsearch1:...` para Spotify.
    pub target: String,
    /// Stream de audio ya resuelto (JSON para spiiik.lua: url, título, capítulos,
    /// cabeceras). Caduca en unas horas, por eso no se guarda en disco.
    #[serde(skip)]
    pub direct: Option<String>,
}

/// Audio de calidad media/alta y nada de vídeo: en YouTube suele ser Opus a
/// ~130 kbps. Lo mismo que usa mpv (`--ytdl-format`) y spiiik.lua.
pub const FORMAT: &str = "ba[abr<=192]/ba/b";

/// Lo que sale de una URL: nombre y portada de la colección (si es un álbum o
/// una playlist) y sus pistas.
pub struct Resolved {
    pub name: String,
    pub cover: Option<String>,
    pub tracks: Vec<Track>,
}

pub fn resolve(url: &str) -> Result<Resolved, String> {
    let url = url.trim();
    if url.is_empty() {
        return Err("Pega una URL primero".into());
    }
    if url.contains("spotify.com") {
        spotify(url)
    } else {
        ytdlp(url)
    }
}

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").replace('\u{a0}', " ")
}

fn ytdlp(url: &str) -> Result<Resolved, String> {
    let out = Command::new("yt-dlp")
        .args(["-J", "--flat-playlist", "--no-warnings", "-f", FORMAT, url])
        .output()
        .map_err(|e| format!("No se pudo lanzar yt-dlp ({e}). ¿Está instalado?"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(err.lines().last().unwrap_or("yt-dlp falló").to_string());
    }
    let v: Value = serde_json::from_slice(&out.stdout).map_err(|e| e.to_string())?;

    let artist = |e: &Value| {
        ["artist", "channel", "uploader"]
            .iter()
            .map(|k| s(&e[*k]))
            .find(|x| !x.is_empty())
            .unwrap_or_default()
    };
    let thumb = |e: &Value| {
        e["thumbnail"].as_str().map(String::from).or_else(|| {
            e["thumbnails"].as_array()?.last()?["url"].as_str().map(String::from)
        })
    };

    let tracks: Vec<Track> = match v["entries"].as_array() {
        Some(entries) => entries
            .iter()
            .filter_map(|e| {
                let target = e["url"].as_str().or(e["webpage_url"].as_str())?.to_string();
                Some(Track { title: s(&e["title"]), artist: artist(e), thumb: thumb(e), target, direct: None })
            })
            .collect(),
        None => vec![Track {
            title: s(&v["title"]),
            artist: artist(&v),
            thumb: thumb(&v),
            target: v["webpage_url"].as_str().unwrap_or(url).to_string(),
            // yt-dlp ya ha sacado el stream: se lo pasamos a mpv para que no
            // vuelva a extraerlo (unos 2 s menos al empezar).
            direct: v["url"].is_string().then(|| {
                serde_json::json!({
                    "url": v["url"],
                    "title": v["title"],
                    "chapters": v["chapters"],
                    "http_headers": v["http_headers"],
                })
                .to_string()
            }),
        }],
    };

    if tracks.is_empty() {
        return Err("No se encontró nada que reproducir".into());
    }
    let name = if v["entries"].is_array() { s(&v["title"]) } else { String::new() };
    Ok(Resolved { name, cover: None, tracks })
}

/// Spotify no deja reproducir su audio sin Premium, así que leemos los datos
/// públicos de su página "embed" (título, artista, portada) y buscamos cada
/// canción en YouTube.
fn spotify(url: &str) -> Result<Resolved, String> {
    let (kind, id) = ["track", "album", "playlist"]
        .iter()
        .find_map(|k| {
            let pat = format!("/{k}/");
            let i = url.find(&pat)? + pat.len();
            let id: String = url[i..].chars().take_while(|c| c.is_ascii_alphanumeric()).collect();
            (!id.is_empty()).then(|| (*k, id))
        })
        .ok_or("URL de Spotify no reconocida (usa una canción, álbum o playlist)")?;

    let html = ureq::get(&format!("https://open.spotify.com/embed/{kind}/{id}"))
        .set("User-Agent", "Mozilla/5.0")
        .call()
        .map_err(|e| format!("Spotify no respondió: {e}"))?
        .into_string()
        .map_err(|e| e.to_string())?;

    let tag = r#"<script id="__NEXT_DATA__" type="application/json">"#;
    let i = html.find(tag).ok_or("Spotify cambió su página; no encuentro los datos")? + tag.len();
    let j = html[i..].find("</script>").ok_or("Datos de Spotify incompletos")? + i;
    let v: Value = serde_json::from_str(&html[i..j]).map_err(|e| e.to_string())?;
    let e = &v["props"]["pageProps"]["state"]["data"]["entity"];

    let cover = e["visualIdentity"]["image"].as_array().and_then(|imgs| {
        imgs.iter()
            .find(|x| x["maxWidth"] == 300)
            .or(imgs.first())
            .and_then(|x| x["url"].as_str())
            .map(String::from)
    });
    // En un álbum todas las canciones llevan su portada. En una playlist cada
    // canción es de un álbum distinto, pero la página no trae esas portadas:
    // se piden luego, al pintar la miniatura (ver thumbs.rs, oEmbed).
    let make = |title: String, artist: String, uri: Option<&str>| Track {
        target: format!("ytdl://ytsearch1:{artist} - {title}"),
        title,
        artist,
        thumb: match (kind, uri) {
            ("playlist", Some(uri)) => Some(format!("https://open.spotify.com/oembed?url={uri}")),
            _ => cover.clone(),
        },
        direct: None,
    };

    let name = s(&e["name"]);
    let tracks: Vec<Track> = match e["trackList"].as_array() {
        Some(list) => list.iter().map(|t| make(s(&t["title"]), s(&t["subtitle"]), t["uri"].as_str())).collect(),
        None => {
            let artist = e["artists"]
                .as_array()
                .map(|a| a.iter().filter_map(|x| x["name"].as_str()).collect::<Vec<_>>().join(", "))
                .unwrap_or_default();
            vec![make(name.clone(), artist, None)]
        }
    };
    if tracks.is_empty() {
        return Err("Esa URL de Spotify no tiene canciones".into());
    }
    let name = if kind == "track" { String::new() } else { name };
    Ok(Resolved { name, cover, tracks })
}
