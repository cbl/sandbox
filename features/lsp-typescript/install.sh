#!/usr/bin/env bash
# typescript-language-server, which an agent's runtime starts to report a
# file's errors after each edit. It runs the project's own TypeScript, so it
# needs Node and nothing else. Pinned by the registry's own checksum, a
# release older than a week.
set -euo pipefail
command -v npm >/dev/null || { echo "the lsp-typescript feature needs an image with Node and npm" >&2; exit 1; }
VERSION="6.0.0"
SHA512="2d7b7363751919f821580e5e454ebf4f98f5f98886460cb5e2647718e2b24ca944d68a754d82909cb571c01b269d77838462eebf3672207040aafade90021361"
curl --proto '=https' --tlsv1.2 -fsSL --retry 5 --retry-all-errors -o /tmp/tls.tgz \
  "https://registry.npmjs.org/typescript-language-server/-/typescript-language-server-${VERSION}.tgz"
echo "${SHA512}  /tmp/tls.tgz" | sha512sum -c -
npm install --global --ignore-scripts --no-audit --no-fund /tmp/tls.tgz
rm /tmp/tls.tgz
