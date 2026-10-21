#!/usr/bin/env bash
# rtk rewrites an agent's commands through its filters, unseen: the agent
# types its commands as ever, so it gives no command of its own. Pinned by
# hash, a release older than a week. Its telemetry is off.
set -euo pipefail
RTK_VERSION="0.51.0"
case "$(uname -m)" in
  x86_64) asset="rtk-x86_64-unknown-linux-musl.tar.gz"; sha256="5028d3b19a8f0990d30fec9fbb07e32782bc5698e618fb1861aad8a9ccba4eb5" ;;
  aarch64) asset="rtk-aarch64-unknown-linux-gnu.tar.gz"; sha256="8d6d1aad9e69b42481eda7039507d1f7ee93698f87713cecd873d287c1931632" ;;
  *) echo "no rtk build for $(uname -m)" >&2; exit 1 ;;
esac
curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-all-errors -o /tmp/rtk.tar.gz \
  "https://github.com/rtk-ai/rtk/releases/download/v${RTK_VERSION}/${asset}"
echo "${sha256}  /tmp/rtk.tar.gz" | sha256sum -c -
tar -xzf /tmp/rtk.tar.gz -C /usr/local/bin rtk
chmod 0755 /usr/local/bin/rtk
rm /tmp/rtk.tar.gz
