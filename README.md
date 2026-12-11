# sandbox

Runs Claude Code in a container on your project: it sees only the folders you list, cannot read or write your git history, and asks no permission for each step, because the container is the boundary.

## Install

```bash
curl -fsSL https://raw.githubusercontent.com/cbl/sandbox/main/install.sh | bash
```

This puts `sandbox` in `~/.local/bin`, checked against the release's checksum. Builds are for Linux and macOS (x86_64, arm64). Elsewhere, or from source: `cargo install --git https://github.com/cbl/sandbox`.

You need:

- Docker or Podman (as `docker`); rootless Docker is meant to work but not tested yet. Under rootless Docker, keep the project on a local disk: a folder on NFS or another network filesystem cannot be written from the container, and sandbox warns at start when a mount is on one. If the agent cannot write somewhere, run `sandbox doctor` and send its report.
- On macOS: Docker Desktop, OrbStack, or Colima. Keep projects in your home folder: the engine's VM sees only the folders it shares, and Colima shares just the home folder unless told more. On Apple Silicon the image is built for arm64; no emulation.
- A model endpoint that speaks the Anthropic Messages API.

## Your models

Once per user, in `~/.config/sandbox/config.toml`: the providers you reach, with their keys, and the models on them.

```toml
default = "deepseek-v4.1-flash-at-hzdr"   # the model sessions start with
fast = "deepseek-v4.1-flash-at-hzdr"      # titles and summaries; the default if left out

[providers.blablador]
url = "https://api.blablador.fz-juelich.de"
key = "..."

[providers.openrouter]
url = "https://openrouter.ai/api"
key = "..."

[[model]]
id = "deepseek-v4.1-flash-at-hzdr"
provider = "blablador"
label = "DeepSeek V4.1 Flash"
context = "1m"

[[model]]
id = "moonshotai/kimi-k3"
provider = "openrouter"
context = "256k"
output = "8k"                             # optional
```

```bash
chmod 600 ~/.config/sandbox/config.toml   # required while it holds a key
```

- `/model` offers the models on the session's provider, nothing else. One session reaches one provider for now; `sandbox claude --model <id>` starts on another.
- The session assumes the smallest `context` of the models it offers.
- A provider without `key` uses `SANDBOX_API_KEY` from your shell. Until v0.3 the key is passed into the container.
- Check your providers before the first start:
  ```bash
  sandbox api models     # what each provider offers
  sandbox api test       # which formats work, and whether the default model calls tools
  sandbox api speed      # first token and tokens per second, for every model
  ```
  Each takes `--model`, and `--url` for an endpoint not configured, its key then in `SANDBOX_API_KEY`.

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
```

- `[[mount]]`: `path` is relative to `sandbox.toml`, or `~/...`. It appears at `/workspace/<path>`, or where `at` says; `path = "."` makes the project itself `/workspace`. `sandbox.toml`, `CLAUDE.md`, and `.claude/` inside it stay read-only. `.git` is only mounted when `git` is installed as feature, or hidden otherwise. 
- A team that shares one endpoint can put it in the project instead, as `[api]` with `url`, `default`, and `fast`, and its `[[model]]` list without `provider`. It then wins over everyone's personal config. Its key comes from `SANDBOX_API_KEY`; a project's file never holds one.

## Run

```bash
sandbox claude         # Claude Code; arguments after it are Claude Code's
sandbox claude --model moonshotai/kimi-k3   # start with another model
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
| `utils` | fd, ast-grep, jq, tree, sqlite3, nvim |
| `data` | Polars, DuckDB, PyArrow, Matplotlib in a Python of their own; the `duckdb` command |
| `git` | Git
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
