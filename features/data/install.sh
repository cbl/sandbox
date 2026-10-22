#!/usr/bin/env bash
# An environment for data work, apart from any project's own: a standalone
# Python installed by uv, with the packages in requirements.txt, each pinned
# by hash and resolved with a cutoff a week back. uv and the duckdb command
# are pinned by hash; uv carries the checksum of the Python it installs. It
# works on any Debian or Ubuntu image, Python or not.
set -euo pipefail
command -v curl >/dev/null || { echo "the data feature needs curl, which the base Feature installs" >&2; exit 1; }
UV_VERSION="0.12.15"
PYTHON_VERSION="3.13.15"
DUCKDB_VERSION="1.5.5"
case "$(uname -m)" in
  x86_64)
    uv_asset="uv-x86_64-unknown-linux-gnu"; uv_sha256="f97935763c04be3e692460a7aaeaaab8fc3b78fcf8b389da820b38ae7423a638"
    duckdb_asset="duckdb_cli-linux-amd64.gz"; duckdb_sha256="c61f21485e6e41d3a0c28ce9904ea18346309cf427b4cf9479bc3564348dc885" ;;
  aarch64)
    uv_asset="uv-aarch64-unknown-linux-gnu"; uv_sha256="0e9a3499b0587d449c9ff684c0160da607826e4af1cee220bc87f378702d3e08"
    duckdb_asset="duckdb_cli-linux-arm64.gz"; duckdb_sha256="50c719e603a4e599d435e5321542458edc1cfc5f7eed65979fe9bc5ae4e3ba23" ;;
  *) echo "no uv or duckdb build for $(uname -m)" >&2; exit 1 ;;
esac

curl --proto '=https' --tlsv1.2 -fsSL --retry 8 --retry-all-errors -o /tmp/uv.tar.gz \
  "https://github.com/astral-sh/uv/releases/download/${UV_VERSION}/${uv_asset}.tar.gz"
echo "${uv_sha256}  /tmp/uv.tar.gz" | sha256sum -c -
mkdir -p /opt/sandbox/analysis-tools
# Kept off PATH: a project's own uv, if it has one, stays the one it finds.
tar -xzf /tmp/uv.tar.gz -C /opt/sandbox/analysis-tools --strip-components 1 "${uv_asset}/uv"
rm /tmp/uv.tar.gz
uv=/opt/sandbox/analysis-tools/uv

UV_PYTHON_INSTALL_DIR=/opt/sandbox/python "$uv" python install "${PYTHON_VERSION}"
UV_PYTHON_INSTALL_DIR=/opt/sandbox/python "$uv" venv --python "${PYTHON_VERSION}" /opt/sandbox/analysis
"$uv" pip install --python /opt/sandbox/analysis/bin/python --no-cache --only-binary :all: --require-hashes \
  -r requirements.txt
# A script, not a link: Python finds its environment next to the path it
# was started by, and a link in /usr/local/bin would hide it.
printf '#!/bin/sh\nexec /opt/sandbox/analysis/bin/python "$@"\n' > /usr/local/bin/analysis-python
chmod 0755 /usr/local/bin/analysis-python

curl --proto '=https' --tlsv1.2 -fsSL --retry 8 --retry-all-errors -o /tmp/duckdb.gz \
  "https://github.com/duckdb/duckdb/releases/download/v${DUCKDB_VERSION}/${duckdb_asset}"
echo "${duckdb_sha256}  /tmp/duckdb.gz" | sha256sum -c -
gunzip -c /tmp/duckdb.gz > /usr/local/bin/duckdb
chmod 0755 /usr/local/bin/duckdb
rm /tmp/duckdb.gz

# The agent runs as another user than the one that built this.
chmod -R a+rX /opt/sandbox
