#!/usr/bin/env bash
# spiiik installer: dependencies + latest release, in one go.
#
#   curl -fsSL https://raw.githubusercontent.com/F-N-LL/spiiik/main/install.sh | bash
#
# What it does:
#   1. Installs mpv with your package manager (dnf, apt, pacman or zypper).
#   2. Makes sure yt-dlp is current. Distro packages that lag behind (Debian,
#      Ubuntu) get the official standalone build in /usr/local/bin instead.
#   3. Installs Deno, the JavaScript runtime yt-dlp uses for YouTube
#      (skip with --no-deno).
#   4. Puts the latest spiiik binary in ~/.local/bin and adds a launcher entry.
#
# Options: --no-deno, --uninstall. Package installs need sudo.

set -euo pipefail

REPO="F-N-LL/spiiik"
BIN_DIR="$HOME/.local/bin"
APP_DIR="$HOME/.local/share/applications"
WITH_DENO=1
UNINSTALL=0

for arg in "$@"; do
    case "$arg" in
        --no-deno) WITH_DENO=0 ;;
        --uninstall) UNINSTALL=1 ;;
        -h|--help) sed -n '2,17p' "$0" 2>/dev/null || true; exit 0 ;;
        *) echo "Unknown option: $arg" >&2; exit 2 ;;
    esac
done

bold() { printf '\033[1m%s\033[0m\n' "$*"; }
info() { printf '  %s\n' "$*"; }
die() { printf '\033[31merror:\033[0m %s\n' "$*" >&2; exit 1; }

if [ "$UNINSTALL" = 1 ]; then
    "$BIN_DIR/spiiik" --quit 2>/dev/null || true
    rm -f "$BIN_DIR/spiiik" "$APP_DIR/spiiik.desktop"
    bold "spiiik removed."
    info "Kept: your history (~/.config/spiiik), saved positions (~/.local/state/spiiik),"
    info "and mpv / yt-dlp / Deno, which other programs may use."
    exit 0
fi

[ "$(uname -s)" = Linux ] || die "spiiik only runs on Linux."
[ "$(uname -m)" = x86_64 ] || die "Prebuilt binaries are x86_64 only. Build from source: https://github.com/$REPO#build-from-source"

if [ "$(id -u)" = 0 ]; then
    SUDO=""
elif command -v sudo >/dev/null; then
    SUDO="sudo"
else
    die "Installing packages needs root or sudo."
fi

TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

download() { curl -fL --retry 3 --progress-bar -o "$2" "$1"; }

# ------------------------------------------------------------------ packages
bold "1/4  mpv"
if command -v dnf >/dev/null; then
    PM=dnf
    $SUDO dnf install -y mpv yt-dlp curl tar unzip fontconfig
elif command -v apt-get >/dev/null; then
    PM=apt
    $SUDO apt-get update -qq
    $SUDO apt-get install -y mpv curl tar unzip fontconfig ca-certificates
elif command -v pacman >/dev/null; then
    PM=pacman
    $SUDO pacman -S --needed --noconfirm mpv yt-dlp curl tar unzip fontconfig
elif command -v zypper >/dev/null; then
    PM=zypper
    $SUDO zypper --non-interactive install mpv yt-dlp curl tar unzip fontconfig
else
    die "Unsupported package manager. Install mpv, yt-dlp, curl and unzip yourself, then rerun."
fi

# spiiik uses mpv options and script hooks from mpv 0.34 (2021).
MPV_VER="$(mpv --version 2>/dev/null | head -1 | grep -oE '[0-9]+\.[0-9]+' | head -1 || true)"
if [ -n "$MPV_VER" ] && [ "${MPV_VER%%.*}" = 0 ] && [ "${MPV_VER#*.}" -lt 34 ]; then
    die "mpv $MPV_VER is too old (spiiik needs 0.34+, e.g. Ubuntu 22.04 or Debian 12 and newer)."
fi
info "mpv $MPV_VER"

# ------------------------------------------------------------------ yt-dlp
bold "2/4  yt-dlp"
# Days since this yt-dlp was released (its version is the date: 2026.10.21).
ytdlp_age() {
    local v d
    v="$(yt-dlp --version 2>/dev/null)" || return 1
    d="$(date -d "$(echo "$v" | cut -d. -f1-3 | tr . -)" +%s 2>/dev/null)" || return 1
    echo $(( ($(date +%s) - d) / 86400 ))
}
install_standalone_ytdlp() {
    info "Installing the official standalone yt-dlp to /usr/local/bin"
    download "https://github.com/yt-dlp/yt-dlp/releases/latest/download/yt-dlp_linux" "$TMP/yt-dlp"
    $SUDO install -Dm755 "$TMP/yt-dlp" /usr/local/bin/yt-dlp
    hash -r
}
if [ "$PM" = apt ]; then
    # Debian/Ubuntu ship yt-dlp versions too old for YouTube.
    if [ "$(ytdlp_age || echo 9999)" -gt 60 ]; then install_standalone_ytdlp; fi
elif [ "$(ytdlp_age || echo 9999)" -gt 90 ]; then
    install_standalone_ytdlp
fi
info "yt-dlp $(yt-dlp --version) ($(command -v yt-dlp))"

# ------------------------------------------------------------------ Deno
bold "3/4  Deno (JavaScript runtime for yt-dlp)"
if [ "$WITH_DENO" = 0 ]; then
    info "Skipped (--no-deno). YouTube may offer fewer formats."
elif command -v deno >/dev/null; then
    info "Already installed: $(deno --version | head -1)"
else
    download "https://github.com/denoland/deno/releases/latest/download/deno-x86_64-unknown-linux-gnu.zip" "$TMP/deno.zip"
    unzip -q -o "$TMP/deno.zip" -d "$TMP"
    $SUDO install -Dm755 "$TMP/deno" /usr/local/bin/deno
    info "$(/usr/local/bin/deno --version | head -1)"
fi

# ------------------------------------------------------------------ spiiik
bold "4/4  spiiik"
download "https://github.com/$REPO/releases/latest/download/spiiik-x86_64-linux.tar.gz" "$TMP/spiiik.tar.gz"
tar -xzf "$TMP/spiiik.tar.gz" -C "$TMP"
# Close a running spiiik first so the new version is the one that opens next.
if [ -x "$BIN_DIR/spiiik" ]; then "$BIN_DIR/spiiik" --quit 2>/dev/null || true; fi
install -Dm755 "$TMP/spiiik" "$BIN_DIR/spiiik"
mkdir -p "$APP_DIR"
cat > "$APP_DIR/spiiik.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=spiiik
Comment=Play YouTube and Spotify links on the audio output you choose
Exec=$BIN_DIR/spiiik
Icon=audio-speakers
Terminal=false
Categories=AudioVideo;Audio;Player;
StartupWMClass=spiiik
EOF
command -v update-desktop-database >/dev/null && update-desktop-database "$APP_DIR" 2>/dev/null || true

echo
bold "Done. Open spiiik from your app launcher, or run: $BIN_DIR/spiiik"
case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) info "Tip: add $BIN_DIR to your PATH to run plain 'spiiik' from a terminal." ;;
esac
info "Waybar module and niri window rule: https://github.com/$REPO#waybar"
