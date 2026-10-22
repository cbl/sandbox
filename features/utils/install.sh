#!/usr/bin/env bash
# fd finds files by name, as ripgrep finds text. ast-grep searches and
# rewrites code by its syntax tree rather than its text. Pinned by hash, a
# release older than a week. Only `ast-grep` is installed: the release's
# `sg` alias is the name of a system command.
set -euo pipefail
command -v apt-get >/dev/null || { echo "the utils feature needs a Debian or Ubuntu image (apt-get)" >&2; exit 1; }
apt-get update
apt-get install -y --no-install-recommends fd-find file jq patch sqlite3 tree xz-utils
# Debian names the binary `fdfind`; agents know it as `fd`.
ln -sf "$(command -v fdfind)" /usr/local/bin/fd
rm -rf /var/lib/apt/lists/*

AST_GREP_VERSION="0.45.3"
case "$(uname -m)" in
  x86_64) asset="app-x86_64-unknown-linux-gnu.zip"; sha256="f8ac830881339d1edee6b2652f54798c0f4da5a827f2db38a08ee31117783ce8" ;;
  aarch64) asset="app-aarch64-unknown-linux-gnu.zip"; sha256="b39cfbc58da4b869a88b8a4bc57bd5deb0d24541e704cf7c257da7b53ec81c8f" ;;
  *) echo "no ast-grep build for $(uname -m)" >&2; exit 1 ;;
esac
curl --proto '=https' --tlsv1.2 -fsSL --retry 8 --retry-all-errors -o /tmp/ast-grep.zip \
  "https://github.com/ast-grep/ast-grep/releases/download/${AST_GREP_VERSION}/${asset}"
echo "${sha256}  /tmp/ast-grep.zip" | sha256sum -c -
unzip -o -q /tmp/ast-grep.zip ast-grep -d /usr/local/bin
chmod 0755 /usr/local/bin/ast-grep
rm /tmp/ast-grep.zip
