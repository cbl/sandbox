#!/usr/bin/env bash
# Installs the latest sandbox release:
#   curl -fsSL https://raw.githubusercontent.com/OWNER/sandbox/main/install.sh | bash
# Into ~/.local/bin, or SANDBOX_INSTALL_DIR. SANDBOX_VERSION picks a release,
# such as v0.1.0. The download is checked against the release's checksum.
set -euo pipefail

REPO="OWNER/sandbox"
DIR="${SANDBOX_INSTALL_DIR:-$HOME/.local/bin}"
VERSION="${SANDBOX_VERSION:-latest}"

case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) target="x86_64-unknown-linux-musl" ;;
  Linux-aarch64 | Linux-arm64) target="aarch64-unknown-linux-musl" ;;
  Darwin-arm64) target="aarch64-apple-darwin" ;;
  Darwin-x86_64) target="x86_64-apple-darwin" ;;
  *) echo "no sandbox build for $(uname -s) $(uname -m)" >&2; exit 1 ;;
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

case ":$PATH:" in
  *":$DIR:"*) ;;
  *) echo "add $DIR to your PATH, for example: echo 'export PATH=\"$DIR:\$PATH\"' >> ~/.bashrc" ;;
esac
command -v docker >/dev/null || echo "sandbox needs Docker or Podman (as docker); none found"
