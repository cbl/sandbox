#!/usr/bin/env bash
# Claude Code, one binary. The installer checks it against the release's
# manifest and puts it under a home only its owner can enter; it is moved to
# where any user can run it, since the container runs as the host user's UID.
# A release older than a week.
set -euo pipefail
CLAUDE_CODE_VERSION="2.1.293"
export HOME=/tmp/claude-install
curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-all-errors https://claude.ai/install.sh | bash -s "${CLAUDE_CODE_VERSION}"
install -m 0755 "$(readlink -f "$HOME/.local/bin/claude")" /usr/local/bin/claude
rm -rf "$HOME"
