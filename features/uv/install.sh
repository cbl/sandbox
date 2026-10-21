#!/usr/bin/env bash
# uv and uvx, pinned by hash, a release older than a week.
set -euo pipefail
UV_VERSION="0.12.15"
case "$(uname -m)" in
  x86_64) asset="uv-x86_64-unknown-linux-gnu"; sha256="f97935763c04be3e692460a7aaeaaab8fc3b78fcf8b389da820b38ae7423a638" ;;
  aarch64) asset="uv-aarch64-unknown-linux-gnu"; sha256="0e9a3499b0587d449c9ff684c0160da607826e4af1cee220bc87f378702d3e08" ;;
  *) echo "no uv build for $(uname -m)" >&2; exit 1 ;;
esac
curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-all-errors -o /tmp/uv.tar.gz \
  "https://github.com/astral-sh/uv/releases/download/${UV_VERSION}/${asset}.tar.gz"
echo "${sha256}  /tmp/uv.tar.gz" | sha256sum -c -
tar -xzf /tmp/uv.tar.gz -C /usr/local/bin --strip-components 1 "${asset}/uv" "${asset}/uvx"
rm /tmp/uv.tar.gz
