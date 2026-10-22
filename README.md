# sandbox

Runs Claude Code in a container on your project: it sees only the folders you list, cannot read or write your git history, and asks no permission for each step, because the container is the boundary.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/cbl/sandbox/main/install.sh | bash
```

This puts `sandbox` in `~/.local/bin`, checked against the release's checksum. Builds are for Linux (x86_64, arm64). Elsewhere, or from source: `cargo install --git https://github.com/cbl/sandbox`.

You need:

- Docker. Rootless Docker and Podman (as `docker`) are meant to work but not tested yet. Under rootless Docker, keep the project on a local disk: a home folder on NFS or another network filesystem cannot be written from the container, and sandbox warns at start when a mount is on one. If the agent cannot write somewhere, run `sandbox doctor` and send its report.
- A model endpoint that speaks the Anthropic Messages API, and its key in your shell:
  ```bash
  export SANDBOX_API_KEY=...
  ```
  The key is never written to a file. Until v0.2 it is passed into the container.

## Set up a project

A project is a folder with a `sandbox.toml`; the folders it lists are what the agent works on.

```bash
cd my-project
sandbox init          # writes a starter sandbox.toml
```

Then edit it:

```toml
[[mount]]
path = "app"                 # writable, at /workspace/app

[[mount]]
path = "conventions"
read-only = true

[container]
image = "python:3.12-slim-bookworm"   # any Debian or Ubuntu image
features = ["uv", "utils", "rtk", "lsp-python"]
memory = "4g"

[api]
url = "https://api.example.de"
default = "big-model"
fast = "small-model"         # titles and summaries; the default if left out

[[model]]
id = "big-model"
label = "Big"
context = "256k"

[[model]]
id = "other-model"
context = "128k"
output = "8k"                # optional
```

- `[[mount]]`: `path` is relative to `sandbox.toml`, or `~/...`. It appears at `/workspace/<path>`, or where `at` says. `.git` inside it is hidden.
- `[[model]]`: the models `/model` offers, nothing else. The session assumes the smallest `context` listed.
- Check your endpoint before the first start:
  ```bash
  sandbox api models     # what it offers
  sandbox api test       # which formats work, and whether the model calls tools
  sandbox api speed      # first token and tokens per second, per model
  ```
  Each takes `--url` and `--model`, so they also work before there is a `sandbox.toml`.

## Run

```bash
sandbox claude         # Claude Code; arguments after it are Claude Code's
sandbox                # a shell in the container
sandbox --safe claude  # with permission prompts
sandbox build          # build the image only
sandbox doctor         # check every mount can be used, and say why not
```

The first start builds the image, which takes a few minutes; later starts are immediate. It rebuilds only when `[container]` changes.

## Features

Installed on top of the image, chosen in `features`. The agent is told about exactly those installed.

| Feature | What it adds |
|---|---|
| `uv` | uv; the project's venv is kept in the cache volume |
| `utils` | fd, ast-grep, jq, tree, sqlite3 |
| `data` | Polars, DuckDB, PyArrow, Matplotlib in a Python of their own; the `duckdb` command |
| `rtk` | shortens what commands print, so fewer tokens are spent |
| `lsp-python` | basedpyright: errors after each edit of a `.py` file |
| `lsp-rust` | rust-analyzer |
| `lsp-typescript` | typescript-language-server |
| `lsp-go` | gopls |

## Instructions, skills, plugins

As Claude Code does anywhere, from the project folder, all read-only in the container:

- `CLAUDE.md`: the project's instructions. Import shared ones with `@conventions/python.md`.
- `.claude/settings.json`: plugins (`enabledPlugins`, `extraKnownMarketplaces`), hooks, env.
- `.claude/skills/<name>/SKILL.md`: skills.

You edit these on the host; the agent cannot change them. The models and the permission mode come from `sandbox.toml` and win over `.claude/settings.json`.

## What is kept

Two Docker volumes, nothing in the project folder:

- `sandbox-<project>-<hash>-state`: Claude Code's memory, sessions, and plugins, per project.
- `sandbox-cache`: uv and pip downloads and the venvs, shared by all projects.

To start over: `docker volume rm <name>` (see `docker volume ls`).
