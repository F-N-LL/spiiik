# spiiik

[English](README.md) · **Español**

Mini reproductor oscuro y minimalista: pegas una URL de YouTube o Spotify y suena por la salida que elijas (p. ej. el altavoz BT), mientras el resto del sistema sigue por los altavoces normales.

<p align="center">
  <img src="docs/screenshot.png" width="300" alt="spiiik como columna estrecha de niri, reproduciendo Big Buck Bunny con Recientes">
  <br><sub>Contenido de la captura: películas abiertas de la Blender Foundation (CC BY).</sub>
</p>

## De un vistazo

```mermaid
flowchart TD
  LINK["Enlace de YouTube o Spotify"] --> SRC["sources.rs"]
  SRC -->|"YouTube y otras webs"| YT["yt-dlp<br/>audio, título, capítulos"]
  SRC -->|"Spotify"| SP["Página pública de Spotify<br/>título, artista, portada"]
  SP -->|"busca la canción"| YT
  YT --> MPV["mpv + spiiik.lua<br/>suena en la salida elegida"]
  MPV --> OUT["Altavoz Bluetooth<br/>o cualquier salida"]
  UI["Ventana egui<br/>controles, Recientes, Historial, Favoritos, Cola"] <-->|"socket IPC"| MPV
  UI --> LIB[("Biblioteca<br/>historial, favoritos, posiciones")]
  WB["spiiik --waybar<br/>botón play/pausa"] <-->|"socket IPC"| MPV
```

## Requisitos

`mpv` y `yt-dlp` (mantenlo al día: YouTube cambia a menudo).

Fedora: `sudo dnf install mpv yt-dlp` · Debian/Ubuntu: `sudo apt install mpv yt-dlp` (el `yt-dlp` de Ubuntu suele estar viejo; `pipx install yt-dlp` trae el actual) · Arch: `sudo pacman -S mpv yt-dlp`.

## Instalar

Un solo comando lo instala todo (mpv, un yt-dlp al día, Deno para YouTube y spiiik; pide sudo para los paquetes):

```bash
curl -fsSL https://raw.githubusercontent.com/F-N-LL/spiiik/main/install.sh | bash
```

Funciona con dnf, apt, pacman y zypper. Vuelve a lanzarlo para actualizar; añadiendo `-s -- --uninstall` tras `bash` se quita spiiik (el historial se queda).

### Instalación manual (binario)

Cada [release](https://github.com/F-N-LL/spiiik/releases/latest) trae un binario para Linux x86_64 (Ubuntu 22.04+, Debian 12+, Fedora, Arch…: glibc 2.31+ y mpv 0.34+):

```bash
curl -L https://github.com/F-N-LL/spiiik/releases/latest/download/spiiik-x86_64-linux.tar.gz | tar -xz
install -Dm755 spiiik ~/.local/bin/spiiik
spiiik
```

## Compilar desde el código

Hace falta Rust (`cargo`) y un enlazador de C (Fedora: `sudo dnf install cargo gcc`).

```bash
git clone https://github.com/F-N-LL/spiiik.git
cd spiiik
cargo build --release && install -Dm755 target/release/spiiik ~/.local/bin/spiiik
```

## Uso

- Pega la URL y pulsa Enter (reproduce ya) o **+** (añade a la cola).
- **Salida** (abajo a la izquierda): elige el altavoz BT. Se recuerda en `~/.config/spiiik/device`.
- **♡**: marca como favorita la URL que está sonando.
- **⤨** (junto al corazón): aleatorio. Baraja la cola sin cortar la canción que suena, que pasa a ser la primera; al quitarlo la cola vuelve a su orden y sigue desde la misma canción. Se queda activado para lo siguiente que pongas y se recuerda.
- **⌄**: despliega *Recientes* (los enlaces que pegas), *Historial*, *Favoritos* y *Cola*. Clic en una entrada para reproducirla; clic derecho para quitarla de la lista.
- **Historial**: cada canción que escuchas al menos 10 s (las que saltas antes no cuentan), la última arriba y con cuándo la oíste, también con la ventana minimizada. Clic para volver a escucharla.
- Pasa el ratón por la barra de progreso para ver a qué minuto (y capítulo) saltarías.
- **⏮ ⏭**: si el vídeo tiene capítulos (mixes, álbumes enteros) saltan entre capítulos; si no, entre canciones. ⏮ con más de 3 s reproducidos vuelve al principio del capítulo o canción; ⏭ se apaga si no hay nada después. El capítulo actual se ve bajo el título y como cortes en la barra.
- Recuerda por dónde ibas en cada canción: se guarda **solo al pausar o al cerrar** spiiik (saltar de canción no guarda nada). Al volver a ponerla sigue desde ahí; si la canción termina, la próxima vez empieza desde el principio. Las posiciones están en `~/.local/state/spiiik/watch_later/`.
- Arrastra desde cualquier hueco para mover la ventana.
- **—** o **Esc**: minimiza. La ventana se cierra pero la música sigue; vuelve desde Waybar o abriendo spiiik otra vez (recupera la cola).
- Cerrar la ventana con Mod+Q para la música del todo.
- Desde terminal: `spiiik [--expanded] [URL]`.

## Waybar

`spiiik --waybar` es un módulo custom: un botón play/pausa (oculto si no hay nada cargado) con el título de la canción al pasar el ratón.

```jsonc
"custom/spiiik": {
    "exec": "$HOME/.local/bin/spiiik --waybar",
    "return-type": "json",
    "escape": false,
    "tooltip": true,
    "on-click": "$HOME/.local/bin/spiiik --pause",         // play/pausa
    "on-click-right": "$HOME/.local/bin/spiiik --toggle",  // mostrar u ocultar la ventana
    "on-click-middle": "$HOME/.local/bin/spiiik --quit"    // cerrar todo
}
```

Estilo: `#custom-spiiik { font-family: "Font Awesome 6 Free"; font-weight: 900; }`.

Otros comandos: `spiiik --next`, `spiiik --prev` (capítulo o canción, igual que los botones).

La sesión en curso (socket de mpv, cola, pid de la ventana y `mpv.log`, útil para reportar fallos) vive en `$XDG_RUNTIME_DIR/spiiik/`.

Recientes, favoritos e historial: `~/.config/spiiik/library.json` (una entrada por URL pegada, con sus pistas, así que volver a reproducirla es instantáneo, y las canciones escuchadas).

## Fuentes

- YouTube: vídeos y playlists (y cualquier web que soporte yt-dlp).
- Spotify: canciones, álbumes y playlists. Lee título, artista y portada de la página pública de Spotify y busca cada canción en YouTube (sin cuenta). A veces puede elegir otra versión.
- Carga rápida: solo audio en calidad media/alta (normalmente Opus ~130 kbps). Si es un vídeo suelto, mpv usa el stream que yt-dlp ya encontró al leer la URL (no lo extrae dos veces), y mientras suena una canción se preparan las dos siguientes, así que saltar es casi instantáneo.
- Si YouTube deja de funcionar: `sudo dnf upgrade yt-dlp`.

## Niri

Regla en `~/.config/niri/config.kdl` para que abra como columna estrecha junto a las demás ventanas (a toda altura, las listas se ven siempre):

```kdl
window-rule {
    match app-id=r#"^spiiik$"#
    default-column-width { fixed 380; }
    geometry-corner-radius 14
    clip-to-geometry true
}
```

Si la prefieres flotante y pequeña en una esquina, usa `open-floating true` y `default-floating-position x=24 y=24 relative-to="top-right"`: abre compacta y crece hacia abajo al desplegar.

## Licencia

[MIT](LICENSE)
