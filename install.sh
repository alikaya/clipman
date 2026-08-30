#!/usr/bin/env bash
set -euo pipefail

APP_NAME="clipman"
BINARY_NAME="clipman"
DESKTOP_FILE="${APP_NAME}.desktop"
INSTALL_BIN="/usr/bin/${BINARY_NAME}"
INSTALL_DESKTOP="/usr/share/applications/${DESKTOP_FILE}"

# ── Colors ────────────────────────────────────────────────────────────────────
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BOLD='\033[1m'
NC='\033[0m'

info()    { echo -e "${BOLD}[*]${NC} $*"; }
success() { echo -e "${GREEN}[✓]${NC} $*"; }
warn()    { echo -e "${YELLOW}[!]${NC} $*"; }
error()   { echo -e "${RED}[✗]${NC} $*" >&2; exit 1; }

# ── Checks ────────────────────────────────────────────────────────────────────
[[ -f "Cargo.toml" ]] || error "Bu script proje kök dizininde çalıştırılmalıdır."

command -v cargo &>/dev/null || error "cargo bulunamadı. Rust kurulu mu?"

# ── Build ─────────────────────────────────────────────────────────────────────
info "Release build alınıyor..."
cargo build --release 2>&1

BUILT_BIN="target/release/${BINARY_NAME}"
[[ -f "${BUILT_BIN}" ]] || error "Build çıktısı bulunamadı: ${BUILT_BIN}"
success "Build tamamlandı → ${BUILT_BIN}"

# ── Install binary ────────────────────────────────────────────────────────────
info "Binary kopyalanıyor → ${INSTALL_BIN}"
sudo install -Dm755 "${BUILT_BIN}" "${INSTALL_BIN}"
success "Binary kuruldu: ${INSTALL_BIN}"

# ── İkonlar ───────────────────────────────────────────────────────────────────
info "İkonlar kuruluyor..."

ICON_THEME_DIR="/usr/share/icons/hicolor"
for SIZE in 16 22 24 32 48 64 128 256; do
    ICON_SRC="assets/${APP_NAME}-${SIZE}.png"
    [[ -f "${ICON_SRC}" ]] || { warn "Atlandı (yok): ${ICON_SRC}"; continue; }
    sudo install -Dm644 "${ICON_SRC}" \
        "${ICON_THEME_DIR}/${SIZE}x${SIZE}/apps/${APP_NAME}.png"
done

if [[ -f "assets/${APP_NAME}.svg" ]]; then
    sudo install -Dm644 "assets/${APP_NAME}.svg" \
        "${ICON_THEME_DIR}/scalable/apps/${APP_NAME}.svg"
fi

if command -v gtk-update-icon-cache &>/dev/null; then
    sudo gtk-update-icon-cache -f -t "${ICON_THEME_DIR}" &>/dev/null || true
fi
success "İkonlar kuruldu: ${ICON_THEME_DIR}/*/apps/${APP_NAME}.*"

# ── .desktop dosyası ──────────────────────────────────────────────────────────
info ".desktop dosyası oluşturuluyor..."

DESKTOP_CONTENT="[Desktop Entry]
Name=ClipMan
GenericName=Clipboard Manager
Comment=Floating clipboard history panel
Exec=${BINARY_NAME}
Icon=${APP_NAME}
Terminal=false
Type=Application
Categories=Utility;
Keywords=clipboard;copy;paste;history;
StartupNotify=false
X-GNOME-Autostart-enabled=true"

echo "${DESKTOP_CONTENT}" | sudo tee "${INSTALL_DESKTOP}" > /dev/null
success ".desktop kuruldu: ${INSTALL_DESKTOP}"

# ── Autostart (opsiyonel) ─────────────────────────────────────────────────────
AUTOSTART_DIR="${HOME}/.config/autostart"
AUTOSTART_FILE="${AUTOSTART_DIR}/${DESKTOP_FILE}"

read -rp "$(echo -e "${BOLD}[?]${NC} Oturum açılışında otomatik başlasın mı? [e/H] ")" AUTOSTART
if [[ "${AUTOSTART,,}" == "e" ]]; then
    mkdir -p "${AUTOSTART_DIR}"
    cp "${INSTALL_DESKTOP}" "${AUTOSTART_FILE}"
    success "Autostart eklendi: ${AUTOSTART_FILE}"
else
    warn "Autostart atlandı."
fi

# ── Özet ──────────────────────────────────────────────────────────────────────
echo ""
echo -e "${GREEN}${BOLD}Kurulum tamamlandı!${NC}"
echo -e "  Binary   : ${INSTALL_BIN}"
echo -e "  Desktop  : ${INSTALL_DESKTOP}"
echo -e "  İkonlar  : ${ICON_THEME_DIR}/*/apps/${APP_NAME}.*"
echo -e "  Çalıştır : ${BINARY_NAME}"
