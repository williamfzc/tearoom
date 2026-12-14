#!/bin/sh
# Install verified Tearoom CLI and macOS desktop releases from GitHub Releases.
# Outside-layer installer: fetches checksummed release artifacts without requiring Rust, Zig, or Node.
set -eu

REPO="${TEAROOM_REPO:-williamfzc/tearoom}"
VERSION="${TEAROOM_VERSION:-}"
BIN_DIR="${TEAROOM_INSTALL_DIR:-$HOME/.local/bin}"
APP_DIR="${TEAROOM_APP_DIR:-/Applications}"
BASE_URL_OVERRIDE="${TEAROOM_RELEASE_BASE_URL:-}"
INSTALL_CLI=1
INSTALL_DESKTOP=0

usage() {
    cat <<'EOF'
Usage: install.sh [options]

Install prebuilt Tearoom release artifacts with SHA-256 verification.

Options:
  --version TAG     Pin a release tag (e.g. v0.5.0). Defaults to latest GitHub release.
  --desktop         Install Tearoom.app on macOS only (bundles the tearoom CLI inside the app).
  --all             Install both the tearoom CLI and (on macOS) Tearoom.app.
  --bin-dir DIR     CLI install directory (default: $HOME/.local/bin).
  --app-dir DIR     macOS .app install directory (default: /Applications).
  -h, --help        Show this help message.

Environment:
  TEAROOM_VERSION          Same as --version
  TEAROOM_INSTALL_DIR      Same as --bin-dir
  TEAROOM_APP_DIR          Same as --app-dir
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --version)
            [ "$#" -ge 2 ] || { echo "install: --version requires a value" >&2; exit 2; }
            VERSION=$2; shift 2 ;;
        --desktop)
            INSTALL_CLI=0; INSTALL_DESKTOP=1; shift ;;
        --all)
            INSTALL_CLI=1; INSTALL_DESKTOP=1; shift ;;
        --bin-dir)
            [ "$#" -ge 2 ] || { echo "install: --bin-dir requires a value" >&2; exit 2; }
            BIN_DIR=$2; shift 2 ;;
        --app-dir)
            [ "$#" -ge 2 ] || { echo "install: --app-dir requires a value" >&2; exit 2; }
            APP_DIR=$2; shift 2 ;;
        -h|--help)
            usage; exit 0 ;;
        *)
            echo "install: unknown option: $1" >&2
            usage >&2
            exit 2 ;;
    esac
done

detect_platform() {
    case "$(uname -s)" in
        Darwin) OS=darwin ;;
        Linux) OS=linux ;;
        *) echo "install: unsupported operating system: $(uname -s)" >&2; exit 1 ;;
    esac
    case "$(uname -m)" in
        x86_64|amd64) ARCH=amd64 ;;
        arm64|aarch64) ARCH=arm64 ;;
        *) echo "install: unsupported architecture: $(uname -m)" >&2; exit 1 ;;
    esac
}

resolve_version() {
    if [ -n "$VERSION" ]; then
        return
    fi
    api_url="https://api.github.com/repos/$REPO/releases/latest"
    VERSION=$(curl -fsSL "$api_url" | sed -n 's/^[[:space:]]*"tag_name"[[:space:]]*:[[:space:]]*"\([^"]*\)".*/\1/p' | head -n 1)
    if [ -z "$VERSION" ]; then
        echo "install: could not determine latest release tag from $api_url" >&2
        echo "install: pass --version vX.Y.Z explicitly to install a specific release." >&2
        exit 1
    fi
}

verify_checksum() {
    file_name=$1
    sums_file=$2
    work_dir=$3
    expected_line=$(grep "  ${file_name}\$" "$sums_file" || true)
    if [ -z "$expected_line" ]; then
        echo "install: $file_name is missing from SHA256SUMS" >&2
        exit 1
    fi
    if command -v shasum >/dev/null 2>&1; then
        (cd "$work_dir" && printf '%s\n' "$expected_line" | shasum -a 256 --check -)
    elif command -v sha256sum >/dev/null 2>&1; then
        (cd "$work_dir" && printf '%s\n' "$expected_line" | sha256sum --check -)
    else
        echo "install: neither shasum nor sha256sum is available" >&2
        exit 1
    fi
}

download_file() {
    url=$1
    dest=$2
    curl --fail --location --silent --show-error --output "$dest" "$url"
}

detect_platform

if [ "$INSTALL_DESKTOP" -eq 1 ] && [ "$OS" != "darwin" ]; then
    if [ "$INSTALL_CLI" -eq 0 ]; then
        echo "install: prebuilt desktop DMG is currently available on macOS only" >&2
        exit 1
    fi
    echo "install: skipping desktop app on $OS (prebuilt desktop DMG is macOS-only)" >&2
    INSTALL_DESKTOP=0
fi

resolve_version

if [ -n "$BASE_URL_OVERRIDE" ]; then
    BASE_URL="${BASE_URL_OVERRIDE%/}"
else
    BASE_URL="https://github.com/$REPO/releases/download/$VERSION"
fi

WORK=$(mktemp -d "${TMPDIR:-/tmp}/tearoom-install.XXXXXX")
MOUNT_DIR=""
cleanup() {
    if [ -n "$MOUNT_DIR" ] && [ -d "$MOUNT_DIR" ]; then
        hdiutil detach "$MOUNT_DIR" -quiet >/dev/null 2>&1 || true
    fi
    rm -rf "$WORK"
}
trap cleanup EXIT HUP INT TERM

echo "Installing Tearoom $VERSION ($OS/$ARCH)..."
download_file "$BASE_URL/SHA256SUMS" "$WORK/SHA256SUMS"

if [ "$INSTALL_CLI" -eq 1 ]; then
    CLI_ARCHIVE="tearoom_${VERSION}_${OS}_${ARCH}.tar.gz"
    download_file "$BASE_URL/$CLI_ARCHIVE" "$WORK/$CLI_ARCHIVE"
    verify_checksum "$CLI_ARCHIVE" "$WORK/SHA256SUMS" "$WORK"
    mkdir -p "$WORK/cli" "$BIN_DIR"
    tar --extract --gzip --file "$WORK/$CLI_ARCHIVE" --directory "$WORK/cli"
    cp "$WORK/cli/tearoom" "$BIN_DIR/.tearoom.tmp"
    chmod 755 "$BIN_DIR/.tearoom.tmp"
    mv -f "$BIN_DIR/.tearoom.tmp" "$BIN_DIR/tearoom"
    echo "Installed CLI: $BIN_DIR/tearoom"
    case ":$PATH:" in
        *":$BIN_DIR:"*) ;;
        *) echo "Note: add $BIN_DIR to your PATH (e.g. export PATH=\"$BIN_DIR:\$PATH\")." ;;
    esac
fi

if [ "$INSTALL_DESKTOP" -eq 1 ]; then
    DMG_NAME="Tearoom_${VERSION}_darwin_${ARCH}.dmg"
    download_file "$BASE_URL/$DMG_NAME" "$WORK/$DMG_NAME"
    verify_checksum "$DMG_NAME" "$WORK/SHA256SUMS" "$WORK"
    MOUNT_DIR="$WORK/mnt"
    mkdir -p "$MOUNT_DIR" "$APP_DIR"
    hdiutil attach "$WORK/$DMG_NAME" -nobrowse -readonly -mountpoint "$MOUNT_DIR" -quiet
    if [ ! -d "$MOUNT_DIR/Tearoom.app" ]; then
        echo "install: mounted DMG does not contain Tearoom.app" >&2
        exit 1
    fi
    DEST_APP="$APP_DIR/Tearoom.app"
    rm -rf "$DEST_APP"
    cp -R "$MOUNT_DIR/Tearoom.app" "$DEST_APP"
    hdiutil detach "$MOUNT_DIR" -quiet
    MOUNT_DIR=""
    # Clear quarantine on ad-hoc signed releases so macOS Gatekeeper allows launch.
    xattr -cr "$DEST_APP" 2>/dev/null || true
    echo "Installed Desktop App: $DEST_APP (includes bundled tearoom CLI)"
fi
