#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
SYSTEMD_DIR="${HOME}/.config/systemd/user"
ENABLE_SYSTEMD=0
UNINSTALL=0

for arg in "$@"; do
    case "$arg" in
        --systemd) ENABLE_SYSTEMD=1 ;;
        --uninstall) UNINSTALL=1 ;;
        -h|--help)
            echo "Usage: $0 [--systemd] [--uninstall]"
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            exit 1
            ;;
    esac
done

if [[ "$UNINSTALL" -eq 1 ]]; then
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user disable --now linux-perch.service >/dev/null 2>&1 || true
    fi
    rm -f "${BIN_DIR}/linux-perch"
    rm -f "${APP_DIR}/linux-perch.desktop"
    rm -f "${SYSTEMD_DIR}/linux-perch.service"
    echo "Uninstalled linux-perch from ${BIN_DIR}."
    exit 0
fi

BIN_SRC="${ROOT_DIR}/target/release/linux-perch"
if [[ ! -x "$BIN_SRC" ]]; then
    echo "Building linux-perch release binary..."
    (cd "$ROOT_DIR" && cargo build --release)
fi

mkdir -p "$BIN_DIR" "$APP_DIR"
install -m 755 "$BIN_SRC" "${BIN_DIR}/linux-perch"
install -m 644 "${ROOT_DIR}/packaging/linux-perch.desktop" "${APP_DIR}/linux-perch.desktop"

if [[ "$ENABLE_SYSTEMD" -eq 1 ]]; then
    mkdir -p "$SYSTEMD_DIR"
    install -m 644 "${ROOT_DIR}/packaging/linux-perch.service" "${SYSTEMD_DIR}/linux-perch.service"
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user daemon-reload
        systemctl --user enable --now linux-perch.service || true
    fi
fi

echo "Installed linux-perch to ${BIN_DIR}/linux-perch"
echo "Make sure ${BIN_DIR} is in your PATH."
