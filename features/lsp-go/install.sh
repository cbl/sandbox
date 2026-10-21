#!/usr/bin/env bash
# gopls, which an agent's runtime starts to report a file's errors after each
# edit. Built by the image's own Go, which checks every module it fetches
# against Go's checksum database; a release older than a week. It needs Go
# 1.26 or newer; the image's Go is used as it is, never a newer one
# downloaded behind its back.
set -euo pipefail
command -v go >/dev/null || { echo "the lsp-go feature needs an image with Go 1.26 or newer" >&2; exit 1; }
GOTOOLCHAIN=local GOBIN=/usr/local/bin go install golang.org/x/tools/gopls@v0.23.0
go clean -modcache
