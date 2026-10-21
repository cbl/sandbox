#!/usr/bin/env bash
# basedpyright, the open build of Pyright, which an agent's runtime starts to
# report a file's errors after each edit. It finds the project's packages
# through the first `python` on PATH. Its wheel carries the language server
# and depends on a wheel carrying Node, so nothing is fetched when it runs.
# Both pinned by hash, releases older than a week.
set -euo pipefail
command -v python3 >/dev/null || { echo "the lsp-python feature needs an image with Python 3.10 or newer" >&2; exit 1; }
python3 -m venv /opt/sandbox/basedpyright
cat > /tmp/basedpyright.txt <<'REQUIREMENTS'
basedpyright==1.40.1 --hash=sha256:222dc0382caf9816eb23a27cb7059fa96356ddc500b3b7b306072848fd650244
nodejs-wheel-binaries==24.17.0 \
  --hash=sha256:5b3574a05decd4f53d2cc49bbce05735dec52d3a3aad0a1837f5217d039822ce \
  --hash=sha256:f4a561747b105835b6e7f1dcd66f65b22eb68c4f500c7e94f6906185f42befb6 \
  --hash=sha256:f56eaddba93dde07bac61c4015afaa41864dbd165b40dd15a9ad377011ea8d96 \
  --hash=sha256:125b8bfc0cd2a6fb1b396d7b69d9f5ec6dd26d01486c9a9240e99266a6105d81
REQUIREMENTS
/opt/sandbox/basedpyright/bin/pip install --no-cache-dir --only-binary :all: --require-hashes -r /tmp/basedpyright.txt
ln -s /opt/sandbox/basedpyright/bin/basedpyright-langserver /usr/local/bin/basedpyright-langserver
rm /tmp/basedpyright.txt
