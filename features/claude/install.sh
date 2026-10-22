#!/usr/bin/env bash
# Claude Code, one binary, from its release bucket, the one its own installer
# downloads from. Not through claude.ai/install.sh, which is rate limited from
# shared addresses. Pinned by hash, from the release's manifest; a release
# older than a week. For glibc images, such as Debian and Ubuntu.
set -euo pipefail
CLAUDE_CODE_VERSION="2.1.293"
case "$(uname -m)" in
  x86_64) platform="linux-x64"; sha256="8968405e26db478af44eabc4635ab5ca557057b702a54460a59c13e1b253e978" ;;
  aarch64) platform="linux-arm64"; sha256="a43629e888f0a7d96c5e8de62abf44852433a7ff2481574688db3e5b6399491f" ;;
  *) echo "no Claude Code build for $(uname -m)" >&2; exit 1 ;;
esac
bucket="https://storage.googleapis.com/claude-code-dist-86c565f3-f756-42ad-8dfa-d59b1c096819/claude-code-releases"
curl --proto '=https' --tlsv1.2 -fsSL --retry 8 --retry-all-errors -o /tmp/claude \
  "${bucket}/${CLAUDE_CODE_VERSION}/${platform}/claude"
echo "${sha256}  /tmp/claude" | sha256sum -c -
install -m 0755 /tmp/claude /usr/local/bin/claude
rm /tmp/claude
