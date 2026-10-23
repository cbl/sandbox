#!/usr/bin/env bash
# Installs the latest sandbox release:
#   curl -fsSL https://raw.githubusercontent.com/cbl/sandbox/main/install.sh | bash
# Into ~/.local/bin, or SANDBOX_INSTALL_DIR. SANDBOX_VERSION picks a release,
# such as v0.1.0. The download is checked against the release's checksum.
set -euo pipefail

REPO="cbl/sandbox"
DIR="${SANDBOX_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${SANDBOX_VERSION:-latest}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target="x86_64-unknown-linux-musl" ;;
  Linux-aarch64 | Linux-arm64) target="aarch64-unknown-linux-musl" ;;
  Darwin-x86_64) target="x86_64-apple-darwin" ;;
  Darwin-arm64) target="aarch64-apple-darwin" ;;
  *) echo "no sandbox build for $(uname -s) $(uname -m); try cargo install --git https://github.com/cbl/sandbox" >&2; exit 1 ;;
esac

if [ "$VERSION" = latest ]; then
  base="https://github.com/$REPO/releases/latest/download"
else
  base="https://github.com/$REPO/releases/download/$VERSION"
fi
asset="sandbox-$target.tar.gz"

tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
echo "downloading $asset"
curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/$asset" "$base/$asset"
curl --proto '=https' --tlsv1.2 -fsSL -o "$tmp/$asset.sha256" "$base/$asset.sha256"
expected="$(cut -d ' ' -f 1 < "$tmp/$asset.sha256")"
if command -v sha256sum >/dev/null; then
  actual="$(sha256sum "$tmp/$asset" | cut -d ' ' -f 1)"
else
  actual="$(shasum -a 256 "$tmp/$asset" | cut -d ' ' -f 1)"
fi
if [ "$expected" != "$actual" ]; then
  echo "checksum mismatch for $asset: expected $expected, got $actual" >&2
  exit 1
fi

tar -xzf "$tmp/$asset" -C "$tmp"
mkdir -p "$DIR"
install -m 0755 "$tmp/sandbox" "$DIR/sandbox"
echo "installed $("$DIR/sandbox" --version) to $DIR/sandbox"

case "${SHELL##*/}" in
  zsh) rc="~/.zshrc" ;;
  *) rc="~/.bashrc" ;;
esac
case ":$PATH:" in
  *":$DIR:"*) ;;
  *) echo "add $DIR to your PATH, for example: echo 'export PATH=\"$DIR:\$PATH\"' >> $rc" ;;
esac
if ! command -v docker >/dev/null; then
  case "$(uname -s)" in
    Darwin) echo "sandbox needs Docker Desktop, OrbStack, or Colima; none found" ;;
    *) echo "sandbox needs Docker or Podman (as docker); none found" ;;
  esac
fi
