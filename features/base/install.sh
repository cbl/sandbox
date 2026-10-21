#!/usr/bin/env bash
# The system packages every container needs, and the agent's home. procps and
# psmisc: `ps` to see a server the agent left running, `fuser` to stop it by
# its port. The container runs as the host user's UID, which the image does
# not know, so the home and the folders the volumes cover are open to every
# user; a new volume takes its permissions from the folder it covers.
set -euo pipefail
command -v apt-get >/dev/null || { echo "the base feature needs a Debian or Ubuntu image (apt-get)" >&2; exit 1; }
apt-get update
apt-get install -y --no-install-recommends ca-certificates curl less procps psmisc ripgrep unzip
rm -rf /var/lib/apt/lists/*
mkdir -p "$SANDBOX_HOME/.claude" "$SANDBOX_HOME/.cache"
chmod 1777 "$SANDBOX_HOME" "$SANDBOX_HOME/.claude" "$SANDBOX_HOME/.cache"

# Every container starts through this. Claude Code asks its first-run
# questions unless its state says they were answered; the state lives in the
# project's volume, so a new project starts with it seeded.
cat > /usr/local/bin/sandbox-start <<'START'
#!/bin/sh
state="${CLAUDE_CONFIG_DIR:-$HOME/.claude}/.claude.json"
[ -s "$state" ] || echo '{"hasCompletedOnboarding": true}' > "$state"
exec "$@"
START
chmod 0755 /usr/local/bin/sandbox-start
