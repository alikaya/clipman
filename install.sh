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

# ── .desktop dosyası ──────────────────────────────────────────────────────────
info ".desktop dosyası oluşturuluyor..."

DESKTOP_CONTENT="[Desktop Entry]
Name=ClipMan
GenericName=Clipboard Manager
Comment=Floating clipboard history panel
Exec=${BINARY_NAME}
Icon=edit-paste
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
echo -e "  Çalıştır : ${BINARY_NAME}"
