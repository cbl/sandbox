#!/usr/bin/env bash
# rust-analyzer, which an agent's runtime starts to report a file's errors
# after each edit. It reads the project through the image's own cargo.
# Pinned by hash, a release older than a week.
set -euo pipefail
command -v cargo >/dev/null || { echo "the lsp-rust feature needs an image with Rust and cargo" >&2; exit 1; }
VERSION="2026-09-14"
case "$(uname -m)" in
  x86_64) asset="rust-analyzer-x86_64-unknown-linux-gnu.gz"; sha256="7609ba53f85cd80a3bde77a4b2e94e304d0f94650e4f4cffc061b9bca454ba75" ;;
  aarch64) asset="rust-analyzer-aarch64-unknown-linux-gnu.gz"; sha256="3d32c50aebf9288c2fd11b559813441bdff2aa57fbbb7177ad0ffe5ac4e9ad3d" ;;
  *) echo "no rust-analyzer build for $(uname -m)" >&2; exit 1 ;;
esac
curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-all-errors -o /tmp/rust-analyzer.gz \
  "https://github.com/rust-lang/rust-analyzer/releases/download/${VERSION}/${asset}"
echo "${sha256}  /tmp/rust-analyzer.gz" | sha256sum -c -
gunzip -c /tmp/rust-analyzer.gz > /usr/local/bin/rust-analyzer
chmod 0755 /usr/local/bin/rust-analyzer
rm /tmp/rust-analyzer.gz
