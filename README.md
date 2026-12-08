# spiiik

**English** · [Español](README.es.md)

A tiny, dark mini-player for Linux. Paste a YouTube or Spotify link and it plays through the audio output you choose — say, a Bluetooth speaker — while the rest of your system keeps using your normal speakers.

No browser tab, no Spotify account. Under the hood it's [mpv](https://mpv.io) and [yt-dlp](https://github.com/yt-dlp/yt-dlp) with a small [egui](https://github.com/emilk/egui) window on top.

> The interface is in Spanish.

<p align="center">
  <img src="docs/screenshot.png" width="300" alt="spiiik as a narrow niri column, playing Big Buck Bunny with the Recent list">
  <br><sub>Content shown: Blender Foundation open movies (CC BY).</sub>
</p>

## At a glance

```mermaid
flowchart TD
  LINK["YouTube or Spotify link"] --> SRC["sources.rs"]
  SRC -->|"YouTube and other sites"| YT["yt-dlp<br/>audio stream, title, chapters"]
  SRC -->|"Spotify"| SP["Spotify public page<br/>title, artist, cover"]
  SP -->|"search the song"| YT
  YT --> MPV["mpv + spiiik.lua<br/>plays on the chosen output"]
  MPV --> OUT["Bluetooth speaker<br/>or any audio output"]
  UI["egui window<br/>controls, Recent, History, Favourites, Queue"] <-->|"IPC socket"| MPV
  UI --> LIB[("library<br/>history, favourites, positions")]
  WB["spiiik --waybar<br/>play/pause button"] <-->|"IPC socket"| MPV
```

## Features

- **Per-app audio output.** Pick the output inside spiiik; only spiiik's sound goes there. The choice is remembered.
- **YouTube and Spotify.** Videos and playlists from YouTube (and any site yt-dlp supports). Spotify tracks, albums and playlists work without an account: spiiik reads the title, artist and cover from Spotify's public page and plays each song from YouTube.
- **Compact window.** Opens at 380×202 with cover, title, controls, progress and volume. A drawer below expands it to show **Recent**, **History**, **Favourites** and **Queue**. Tiled at full height (e.g. as a narrow niri column), the lists are always shown.
- **Recent and favourites.** Every link you paste is saved with its tracks, so replaying it is instant. Heart anything to keep it in Favourites.
- **History.** Every song you actually listen to (at least 10 s, skips don't count) is listed newest first with when you heard it, also while the window is minimized. Click one to hear it again.
- **Minimize to the background.** The music keeps playing with the window closed; reopen spiiik (or click the Waybar button) and the queue comes back where it was.
- **Remembers where you left off.** Pausing or closing saves the song's position; play it again later and it continues from there. Skipping doesn't save anything, and songs that finish start from the beginning next time.
- **Shuffle.** Shuffles the queue without interrupting the current song, which moves to the top; turning it off puts the queue back in order and carries on from the same song. It stays on for what you play next, and is remembered.
- **Hover the progress bar** to see the time you'd jump to (and its chapter).
- **Chapters.** Long videos with chapters (mixes, full albums) show the current chapter under the title and as cuts on the bar; previous/next jump between chapters.
- **Waybar module.** A play/pause button with the song title as tooltip, hidden when nothing is loaded.
- Full Unicode titles (Japanese, Korean, emoji…) using your system fonts.

## Requirements

- Linux (Wayland or X11). Developed and tested on Fedora with the [niri](https://github.com/YaLTeR/niri) compositor.
- `mpv` built with Lua support (the standard packages are).
- `yt-dlp`. Keep it up to date: YouTube changes often.
- `fontconfig` (`fc-list`). Optional fonts: Adwaita Sans (main font) and Noto Sans Symbols / Noto Emoji / Noto Sans CJK for symbols, emoji and CJK titles.

Fedora: `sudo dnf install mpv yt-dlp` · Debian/Ubuntu: `sudo apt install mpv yt-dlp` (Ubuntu's `yt-dlp` package is often too old for YouTube; `pipx install yt-dlp` gets the current one) · Arch: `sudo pacman -S mpv yt-dlp`.

## Install

One command installs everything (mpv, an up-to-date yt-dlp, Deno for YouTube, and spiiik itself; asks for sudo for the packages):

```bash
curl -fsSL https://raw.githubusercontent.com/F-N-LL/spiiik/main/install.sh | bash
```

It supports dnf, apt, pacman and zypper. Run it again to update; adding `-s -- --uninstall` after `bash` removes spiiik (your history stays).

### Manual install (prebuilt binary)

A binary for x86_64 Linux (Ubuntu 22.04+, Debian 12+, Fedora, Arch… anything with glibc 2.31+ and mpv 0.34+) is attached to each [release](https://github.com/F-N-LL/spiiik/releases/latest):

```bash
curl -L https://github.com/F-N-LL/spiiik/releases/latest/download/spiiik-x86_64-linux.tar.gz | tar -xz
install -Dm755 spiiik ~/.local/bin/spiiik
spiiik
```

## Build from source

Needs a Rust toolchain (`cargo`) and a C linker (Fedora: `sudo dnf install cargo gcc`).

```bash
git clone https://github.com/F-N-LL/spiiik.git
cd spiiik
cargo build --release
install -Dm755 target/release/spiiik ~/.local/bin/spiiik
```

Optionally add a launcher entry at `~/.local/share/applications/spiiik.desktop`:

```ini
[Desktop Entry]
Type=Application
Name=spiiik
Exec=spiiik
Icon=audio-speakers
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=spiiik
```

## Usage

| Action | How |
|---|---|
| Play a link now | Paste it and press **Enter** |
| Add to the queue | **+** inside the URL field |
| Choose the audio output | Output name, bottom left |
| Favourite what's playing | **♡** |
| Shuffle on/off | **⤨**, next to the heart |
| Recent / History / Favourites / Queue | **⌄**, bottom right. Click an entry to play it, right-click to remove it from the list |
| Previous / next | **⏮ ⏭**: by chapter if the video has chapters, otherwise by song. ⏮ after 3 s restarts the chapter or song; ⏭ is dimmed when there's nothing after |
| Jump to a time | Click or drag the progress bar |
| Minimize (keeps playing) | **—** or **Esc** |
| Quit (stops the music) | Close the window (e.g. Mod+Q) |
| Move the window | Drag any empty area |

There is a single window: launching spiiik again brings the existing one to the front (on niri) instead of opening a second one.

### Command line

```text
spiiik [--expanded] [URL]   open the window (optionally expanded / playing URL)
spiiik --toggle             show the window, or hide it if it's open (music keeps playing)
spiiik --pause              play/pause
spiiik --next | --prev      next / previous (chapter or track)
spiiik --quit               save the position and stop everything
spiiik --waybar             Waybar module (JSON lines)
```

## Waybar

```jsonc
"custom/spiiik": {
    "exec": "$HOME/.local/bin/spiiik --waybar",
    "return-type": "json",
    "escape": false,
    "tooltip": true,
    "on-click": "$HOME/.local/bin/spiiik --pause",         // play/pause
    "on-click-right": "$HOME/.local/bin/spiiik --toggle",  // show/hide the window
    "on-click-middle": "$HOME/.local/bin/spiiik --quit"    // quit
}
```

Add `"custom/spiiik"` to one of your `modules-*` lists. The icons come from Font Awesome 6 Free:

```css
#custom-spiiik { font-family: "Font Awesome 6 Free"; font-weight: 900; font-size: 12px; }
#custom-spiiik.paused { opacity: 0.6; }
```

The module outputs nothing (and Waybar hides it) while nothing is loaded. It listens to mpv's events, so there's no polling.

## niri

To give spiiik a narrow column of its own next to your other windows (at full height the lists are always visible):

```kdl
window-rule {
    match app-id=r#"^spiiik$"#
    default-column-width { fixed 380; }
    geometry-corner-radius 14
    clip-to-geometry true
}
```

The window has no title bar. If you prefer it floating, small in a corner, use `open-floating true` and `default-floating-position x=24 y=24 relative-to="top-right"` instead: it then opens compact and grows downwards when you open the drawer.

## How it works

- The window is a client of an **mpv** process that it starts with `--idle` and talks to over mpv's JSON IPC socket. mpv runs in its own process group, which is why it keeps playing after the window closes; the next window reconnects to the same socket.
- Links are resolved with **yt-dlp** (`-J --flat-playlist`). For **Spotify**, spiiik reads the metadata embedded in Spotify's public embed page and queues `ytdl://ytsearch1:<artist> - <title>` for each track, so occasionally it may pick a different version of a song.
- **Fast starts.** Resolving a YouTube stream with yt-dlp takes ~2 s, opening it ~0.2 s. For a single video, the stream yt-dlp already found while reading the link is handed to mpv, so it isn't extracted twice; while a song plays, the next two are resolved in the background, so skipping is near-instant. Audio only, medium/high quality (`ba[abr<=192]`, usually Opus ~130 kbps).
- The **History** is written by the same Lua script: once a song has played for 10 s it appends a line to `$XDG_RUNTIME_DIR/spiiik/played.log`, which the window moves into `library.json` (so songs heard while minimized count too).
- Positions use mpv's *watch later* (position only) driven by a small Lua script (`src/spiiik.lua`).

Files:

| Path | Contents |
|---|---|
| `~/.config/spiiik/library.json` | Recent links, favourites and the history of songs heard |
| `~/.config/spiiik/device` | Chosen audio output |
| `~/.config/spiiik/shuffle` | Present while shuffle is on |
| `~/.local/state/spiiik/watch_later/` | Saved positions |
| `$XDG_RUNTIME_DIR/spiiik/` | Current session: mpv socket, queue, window pid, `mpv.log` (useful when reporting a bug) |

## License

[MIT](LICENSE)
