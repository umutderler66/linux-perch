#!/usr/bin/env bash
set -euo pipefail

ROOT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
BIN_DIR="${HOME}/.local/bin"
APP_DIR="${HOME}/.local/share/applications"
SYSTEMD_DIR="${HOME}/.config/systemd/user"
AUTOSTART_DIR="${HOME}/.config/autostart"

WITH_DOCK=0
ENABLE_AUTOSTART=0
ENABLE_SYSTEMD=0
UNINSTALL=0
NO_DEPS=0
NO_BUILD=0
DO_RUN=0

usage() {
    cat <<EOF
Usage: $0 [OPTIONS]

Options:
  --dock        Optional: start shortcuts/autostart/service with Glass Dock enabled (default: off; toggle anytime in Island Settings -> Dock)
  --autostart   Install XDG autostart desktop entry (~/.config/autostart/linux-perch.desktop)
  --systemd     Install and enable systemd --user service (linux-perch.service)
  --run         Launch linux-perch in the background after installation completes
  --no-deps     Skip installing OS packages and Rust toolchain check/install
  --no-build    Skip cargo build --release (install existing target/release/linux-perch)
  --uninstall   Restore native system bar, stop service, and remove installed files
  -h, --help    Show this help message and exit
EOF
}

for arg in "$@"; do
    case "$arg" in
        --dock) WITH_DOCK=1 ;;
        --autostart) ENABLE_AUTOSTART=1 ;;
        --systemd) ENABLE_SYSTEMD=1 ;;
        --run) DO_RUN=1 ;;
        --no-deps) NO_DEPS=1 ;;
        --no-build) NO_BUILD=1 ;;
        --uninstall) UNINSTALL=1 ;;
        -h|--help)
            usage
            exit 0
            ;;
        *)
            echo "Unknown option: $arg" >&2
            usage >&2
            exit 1
            ;;
    esac
done

stop_running_instance() {
    if command -v pgrep >/dev/null 2>&1 && pgrep -x linux-perch >/dev/null 2>&1; then
        echo "Stopping running linux-perch instance..."
        pkill -TERM -x linux-perch >/dev/null 2>&1 || true
        for _ in $(seq 1 20); do
            if ! pgrep -x linux-perch >/dev/null 2>&1; then
                break
            fi
            sleep 0.1
        done
    fi
}

ensure_cargo_in_path() {
    if [[ -f "${HOME}/.cargo/env" ]]; then
        # shellcheck disable=SC1091
        source "${HOME}/.cargo/env"
    fi
    if [[ -d "${HOME}/.cargo/bin" ]] && [[ ":${PATH}:" != *":${HOME}/.cargo/bin:"* ]]; then
        export PATH="${HOME}/.cargo/bin:${PATH}"
    fi
}

ensure_local_bin_in_shell_rc() {
    if [[ ":${PATH}:" != *":${BIN_DIR}:"* ]]; then
        export PATH="${BIN_DIR}:${PATH}"
    fi

    local rc_files=("${HOME}/.bashrc" "${HOME}/.profile")
    if [[ -f "${HOME}/.zshrc" ]] || [[ "${SHELL:-}" == *"zsh"* ]]; then
        rc_files+=("${HOME}/.zshrc")
    fi

    for rc in "${rc_files[@]}"; do
        if [[ -f "$rc" ]]; then
            if grep -qE '(^|[:/"=])(\$HOME|~)?/?\.local/bin' "$rc"; then
                continue
            fi
        fi
        {
            echo ""
            echo "# Added by linux-perch installer"
            echo 'export PATH="$HOME/.local/bin:$PATH"'
        } >> "$rc"
        echo "Added ~/.local/bin to PATH in ${rc}"
    done
}

install_os_deps() {
    local SUDO=""
    if [[ "${EUID:-$(id -u)}" -ne 0 ]]; then
        if command -v sudo >/dev/null 2>&1; then
            SUDO="sudo"
        else
            echo "Warning: not root and sudo not found; skipping OS package installation." >&2
            return 0
        fi
    fi

    if command -v apt-get >/dev/null 2>&1; then
        local need_apt=0
        for cmd in cc pkg-config curl xclip scrot; do
            if ! command -v "$cmd" >/dev/null 2>&1; then
                need_apt=1
            fi
        done
        if command -v pkg-config >/dev/null 2>&1; then
            pkg-config --exists xkbcommon wayland-client || need_apt=1
        else
            need_apt=1
        fi
        if [[ "$need_apt" -eq 1 ]]; then
            echo "Installing required build and runtime dependencies via apt-get..."
            $SUDO apt-get update
            $SUDO apt-get install -y \
                build-essential pkg-config libxkbcommon-dev libwayland-dev \
                curl ca-certificates xclip scrot
        fi
        # Optional runtime helpers (best-effort)
        if ! command -v brightnessctl >/dev/null 2>&1 || ! command -v zenity >/dev/null 2>&1; then
            $SUDO apt-get install -y brightnessctl zenity >/dev/null 2>&1 || true
        fi
    elif command -v dnf >/dev/null 2>&1; then
        echo "Installing required build and runtime dependencies via dnf..."
        $SUDO dnf install -y gcc gcc-c++ pkgconf-pkg-config libxkbcommon-devel wayland-devel curl xclip scrot
        $SUDO dnf install -y brightnessctl zenity >/dev/null 2>&1 || true
    elif command -v pacman >/dev/null 2>&1; then
        echo "Installing required build and runtime dependencies via pacman..."
        $SUDO pacman -Sy --needed --noconfirm base-devel pkgconf libxkbcommon wayland curl xclip scrot
        $SUDO pacman -S --needed --noconfirm brightnessctl zenity >/dev/null 2>&1 || true
    elif command -v zypper >/dev/null 2>&1; then
        echo "Installing required build and runtime dependencies via zypper..."
        $SUDO zypper install -y gcc gcc-c++ pkg-config libxkbcommon-devel wayland-devel curl xclip scrot
        $SUDO zypper install -y brightnessctl zenity >/dev/null 2>&1 || true
    else
        echo "Warning: unsupported package manager; ensure cc, pkg-config, libxkbcommon-dev, libwayland-dev, xclip, and scrot are installed." >&2
    fi
}

ensure_rust_toolchain() {
    ensure_cargo_in_path

    if ! command -v rustup >/dev/null 2>&1 && ! cargo --version >/dev/null 2>&1; then
        echo "Installing Rust toolchain via rustup..."
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain stable
        ensure_cargo_in_path
    fi

    if ! cargo --version >/dev/null 2>&1; then
        if command -v rustup >/dev/null 2>&1; then
            echo "Configuring default stable Rust toolchain..."
            rustup default stable
            ensure_cargo_in_path
        fi
    fi

    if ! cargo --version >/dev/null 2>&1; then
        echo "Error: cargo is still unavailable after toolchain setup." >&2
        exit 1
    fi
}

if [[ "$UNINSTALL" -eq 1 ]]; then
    stop_running_instance
    if [[ -x "${BIN_DIR}/linux-perch" ]]; then
        "${BIN_DIR}/linux-perch" --restore-system-bar >/dev/null 2>&1 || true
        "${BIN_DIR}/linux-perch" --restore-system-notifications >/dev/null 2>&1 || true
        "${BIN_DIR}/linux-perch" --uninstall-autostart >/dev/null 2>&1 || true
    fi
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user disable --now linux-perch.service >/dev/null 2>&1 || true
    fi
    rm -f "${BIN_DIR}/linux-perch"
    rm -f "${APP_DIR}/linux-perch.desktop"
    rm -f "${SYSTEMD_DIR}/linux-perch.service"
    rm -f "${AUTOSTART_DIR}/linux-perch.desktop"
    echo "Uninstalled linux-perch and restored native desktop bar if hidden."
    exit 0
fi

if [[ "$NO_DEPS" -eq 0 ]]; then
    install_os_deps
    ensure_rust_toolchain
else
    ensure_cargo_in_path
fi

BIN_SRC="${ROOT_DIR}/target/release/linux-perch"
if [[ "$NO_BUILD" -eq 0 ]]; then
    echo "Building linux-perch release binary..."
    (cd "$ROOT_DIR" && cargo build --release)
elif [[ ! -x "$BIN_SRC" ]]; then
    echo "Error: --no-build specified, but ${BIN_SRC} does not exist or is not executable." >&2
    exit 1
fi

stop_running_instance

mkdir -p "$BIN_DIR" "$APP_DIR"
install -m 755 "$BIN_SRC" "${BIN_DIR}/linux-perch"
install -m 644 "${ROOT_DIR}/packaging/linux-perch.desktop" "${APP_DIR}/linux-perch.desktop"

sed -i "s|^Exec=linux-perch|Exec=${BIN_DIR}/linux-perch|" "${APP_DIR}/linux-perch.desktop"
if [[ "$WITH_DOCK" -eq 1 ]]; then
    sed -E -i '/^Exec=/{/--dock/!s|$| --dock|}' "${APP_DIR}/linux-perch.desktop"
fi

ensure_local_bin_in_shell_rc

if [[ "$ENABLE_AUTOSTART" -eq 1 ]]; then
    if [[ "$WITH_DOCK" -eq 1 ]]; then
        "${BIN_DIR}/linux-perch" --install-autostart --dock
    else
        "${BIN_DIR}/linux-perch" --install-autostart
    fi
fi

if [[ "$ENABLE_SYSTEMD" -eq 1 ]]; then
    mkdir -p "$SYSTEMD_DIR"
    install -m 644 "${ROOT_DIR}/packaging/linux-perch.service" "${SYSTEMD_DIR}/linux-perch.service"
    sed -i "s|%h/.local/bin/linux-perch|${BIN_DIR}/linux-perch|g; s|^ExecStart=linux-perch|ExecStart=${BIN_DIR}/linux-perch|" "${SYSTEMD_DIR}/linux-perch.service"
    if [[ "$WITH_DOCK" -eq 1 ]]; then
        sed -E -i '/^ExecStart=/{/--dock/!s|$| --dock|}' "${SYSTEMD_DIR}/linux-perch.service"
    fi
    if command -v systemctl >/dev/null 2>&1; then
        systemctl --user daemon-reload
        systemctl --user enable --now linux-perch.service || true
    fi
fi

echo "Installed linux-perch to ${BIN_DIR}/linux-perch"
if [[ "$WITH_DOCK" -eq 1 ]]; then
    echo "Run now with: ${BIN_DIR}/linux-perch --dock"
else
    echo "Glass Dock is off by default (toggle anytime in Island Settings -> Dock, which auto-hides your native desktop bar)."
    echo "Run now with: ${BIN_DIR}/linux-perch"
fi

if [[ "$DO_RUN" -eq 1 ]]; then
    run_args=()
    if [[ "$WITH_DOCK" -eq 1 ]]; then
        run_args+=(--dock)
    fi
    nohup "${BIN_DIR}/linux-perch" "${run_args[@]}" >/tmp/linux-perch.log 2>&1 &
    echo "Started linux-perch in background (log: /tmp/linux-perch.log)."
fi
