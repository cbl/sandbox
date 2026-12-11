#!/usr/bin/env bash
# git, from the image's own packages, so its version is the one the rest of
# the image's toolchain was built against. `--no-install-recommends` leaves
# out the documentation and GUI helpers that no agent reads.
set -euo pipefail
command -v apt-get >/dev/null || { echo "the git feature needs a Debian or Ubuntu image (apt-get)" >&2; exit 1; }
apt-get update
apt-get install -y --no-install-recommends git
rm -rf /var/lib/apt/lists/*
# make sure that the /workspace directory is considered safe by git
git config --system --add safe.directory /workspace
