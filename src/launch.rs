//! Starting the container: what it sees, who it runs as, and what it may use.
//!
//! What goes in, and why it cannot be widened:
//! - the project's mounts, each as its file says; a mount's `.git` is covered
//!   by an empty read-only folder, so no history is read and no hook or
//!   config is planted that git would later run on the host. A project that
//!   installs the `git` Feature asks for git to work, so its `.git` stays as
//!   the mount is instead;
//! - the project's `CLAUDE.md` and `.claude/`, and those at the top of a
//!   writable mount, read-only: they apply on the host too;
//! - the managed files, read-only, from a folder written for this start,
//!   with a plugin for the Features' language servers;
//! - two volumes, the project's state and the shared cache;
//! - the key, passed by name, so it never shows in the process list.

use std::ffi::OsString;
use std::io;
use std::os::unix::fs::MetadataExt as _;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};

use sha2::{Digest, Sha256};

use crate::config::{Access, Project};
use crate::engine::{Engine, PROGRAM};
use crate::image::{HOME, Image, ImageError};
use crate::key::{KEY_VARIABLE, Key};
use crate::managed;

/// The variable Claude Code reads it from: sent as `Authorization: Bearer`.
const KEY_INSIDE: &str = "ANTHROPIC_AUTH_TOKEN";

/// The volume every project shares: downloads and virtual environments.
pub const CACHE_VOLUME: &str = "sandbox-cache";

/// What a start needs that the project file does not say.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub image: String,
    pub engine: Engine,
    /// The UID and GID that own the project folder, so what the agent writes
    /// belongs to them.
    pub owner: (u32, u32),
    /// The host user's other groups, so a folder they may write through a
    /// group stays writable. Under rootless Docker they cannot be passed.
    pub groups: Vec<u32>,
    /// The folder with the managed files and an empty file to cover `.git`
    /// files with.
    pub managed: PathBuf,
    /// Whether stdin is a terminal; stdin is passed on either way, so a script
    /// can be piped in.
    pub terminal: bool,
    pub command: Vec<String>,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LaunchError {
    #[error(transparent)]
    Image(#[from] ImageError),
    #[error("cannot ask the container engine which it is")]
    Engine(#[source] io::Error),
    #[error("cannot read who owns {}", path.display())]
    Owner { path: PathBuf, source: io::Error },
    #[error("cannot write the managed files to {}", path.display())]
    Managed { path: PathBuf, source: io::Error },
    #[error(
        "no key for {url}: give its provider a `key` in ~/.config/sandbox/config.toml, \
         or set {KEY_VARIABLE}"
    )]
    KeyMissing { url: String },
    #[error("cannot start `{PROGRAM}`")]
    Start(#[source] io::Error),
}

impl Launch {
    /// The engine's arguments for `project`, `run` first.
    #[must_use]
    pub fn args(&self, project: &Project) -> Vec<OsString> {
        let mut args: Vec<OsString> = Vec::new();
        flags(&mut args, &["run", "--rm", "--init", "--interactive"]);
        if self.terminal {
            flags(&mut args, &["--tty"]);
        }
        flags(
            &mut args,
            &[
                "--cap-drop",
                "ALL",
                "--security-opt",
                "no-new-privileges",
                "--pids-limit",
                "1024",
            ],
        );
        if let Some(memory) = project.container.memory {
            flags(&mut args, &["--memory", &memory.bytes().to_string()]);
        }
        self.user(&mut args);
        let volume = volume_name(&project.root);
        flags(
            &mut args,
            &["--env", &format!("CLAUDE_CONFIG_DIR={HOME}/.claude")],
        );
        // Lets Claude Code skip its prompts as root, under rootless Docker.
        flags(&mut args, &["--env", "IS_SANDBOX=1"]);
        flags(
            &mut args,
            &[
                "--env",
                &format!("UV_PROJECT_ENVIRONMENT={HOME}/.cache/venvs/{volume}"),
            ],
        );
        if project.api.is_some() {
            flags(&mut args, &["--env", KEY_INSIDE]);
        }
        flags(
            &mut args,
            &["--volume", &format!("{volume}-state:{HOME}/.claude")],
        );
        flags(
            &mut args,
            &["--volume", &format!("{CACHE_VOLUME}:{HOME}/.cache")],
        );
        self.managed_files(&mut args, project);
        // When the project itself is the workspace, its files are protected
        // with the mount below.
        let root_is_workspace = project
            .mounts
            .iter()
            .any(|mount| mount.host == project.root && mount.target.as_str() == "/workspace");
        if !root_is_workspace {
            for name in ["CLAUDE.md", ".claude"] {
                let path = project.root.join(name);
                if path.exists() {
                    bind(&mut args, &path, &format!("/workspace/{name}"), true);
                }
            }
        }
        let installs_git = project.installs_git();
        for mount in &project.mounts {
            let target = mount.target.as_str();
            bind(
                &mut args,
                &mount.host,
                target,
                mount.access == Access::ReadOnly,
            );
            if mount.access == Access::ReadWrite {
                for (host, inside) in protected(project, mount) {
                    bind(&mut args, &host, &inside, true);
                }
            }
            if !installs_git {
                let git = mount.host.join(".git");
                if git.is_dir() {
                    let tmpfs = format!("type=tmpfs,destination={target}/.git,tmpfs-mode=0555");
                    flags(&mut args, &["--mount", &tmpfs]);
                } else if git.exists() {
                    bind(
                        &mut args,
                        &self.managed.join("empty"),
                        &format!("{target}/.git"),
                        true,
                    );
                }
            }
        }
        args.push(OsString::from(&self.image));
        args.extend(self.command.iter().map(OsString::from));
        args
    }
}

impl Launch {
    /// Who the container runs as, so what it writes belongs to the owner.
    fn user(&self, args: &mut Vec<OsString>) {
        let (uid, gid) = self.owner;
        match self.engine {
            Engine::Docker => {
                flags(args, &["--user", &format!("{uid}:{gid}")]);
                for group in self.groups.iter().filter(|&&group| group != gid) {
                    flags(args, &["--group-add", &group.to_string()]);
                }
            }
            // Only the container's root is the host user. These let it write
            // what the image and the volumes hold; in the user namespace they
            // grant nothing the host user lacks.
            Engine::RootlessDocker => flags(
                args,
                &[
                    "--user",
                    "0:0",
                    "--cap-add",
                    "CHOWN",
                    "--cap-add",
                    "DAC_OVERRIDE",
                    "--cap-add",
                    "FOWNER",
                ],
            ),
            // keep-id maps the host user to their own UID, but the image's
            // `USER root` would still run the container as a sub-UID.
            Engine::Podman => flags(
                args,
                &["--userns", "keep-id", "--user", &format!("{uid}:{gid}")],
            ),
        }
    }

    /// The managed files, and the plugin when the Features have language
    /// servers.
    fn managed_files(&self, args: &mut Vec<OsString>, project: &Project) {
        for name in ["CLAUDE.md", "managed-settings.json"] {
            bind(
                args,
                &self.managed.join(name),
                &format!("{}/{name}", managed::FOLDER),
                true,
            );
        }
        if !managed::plugin(project).is_empty() {
            let dirs = format!("CLAUDE_CODE_PLUGIN_DIRS={}", managed::PLUGIN);
            flags(args, &["--env", &dirs]);
            bind(args, &self.managed.join("plugin"), managed::PLUGIN, true);
        }
    }
}

/// What a writable mount shows that the agent must not change: the
/// instructions at its top, and the project's own files, `sandbox.toml`
/// among them, when the mount holds the project. A changed `sandbox.toml`
/// could mount anything at the next start.
fn protected(project: &Project, mount: &crate::config::Mount) -> Vec<(PathBuf, String)> {
    let target = mount.target.as_str();
    let mut found: Vec<(PathBuf, String)> = Vec::new();
    let mut add = |host: PathBuf, inside: String| {
        if host.exists() && !found.iter().any(|(_, seen)| *seen == inside) {
            found.push((host, inside));
        }
    };
    for name in ["CLAUDE.md", ".claude"] {
        add(mount.host.join(name), format!("{target}/{name}"));
    }
    if let Ok(within) = project.root.strip_prefix(&mount.host) {
        let inside = if within.as_os_str().is_empty() {
            target.to_owned()
        } else {
            format!("{target}/{}", within.display())
        };
        for name in ["CLAUDE.md", ".claude", crate::config::FILE_NAME] {
            add(project.root.join(name), format!("{inside}/{name}"));
        }
    }
    found
}

fn flags(args: &mut Vec<OsString>, parts: &[&str]) {
    args.extend(parts.iter().map(OsString::from));
}

fn bind(args: &mut Vec<OsString>, host: &Path, target: &str, read_only: bool) {
    let mut spec = host.as_os_str().to_owned();
    spec.push(format!(":{target}{}", if read_only { ":ro" } else { "" }));
    args.extend([OsString::from("--volume"), spec]);
}

/// Builds the image if needed, then runs `command` in the container and
/// waits for it.
///
/// # Errors
///
/// When the image cannot be built, the engine does not answer, the key is
/// missing for a project with an endpoint, or the engine cannot be started.
pub fn run(
    project: &Project,
    safe: bool,
    command: Vec<String>,
    key: Option<Key>,
) -> Result<ExitStatus, LaunchError> {
    if let Some(api) = &project.api
        && key.is_none()
    {
        return Err(LaunchError::KeyMissing {
            url: api.url.clone(),
        });
    }
    start(project, safe, command, key)
}

/// Checks, in the container, that each mount can be used as its file says,
/// and prints what it found and the likely cause of a failure. Needs no key.
///
/// # Errors
///
/// As [`run`], except that the key is never required.
pub fn doctor(project: &Project) -> Result<ExitStatus, LaunchError> {
    let engine = Engine::detect().map_err(LaunchError::Engine)?;
    println!("sandbox {}", env!("CARGO_PKG_VERSION"));
    println!("engine: {engine:?}");
    println!("on the host:");
    let id = Command::new("id")
        .output()
        .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
        .unwrap_or_default();
    println!("  id: {id}");
    let mut command = vec![
        "sh".to_owned(),
        "-c".to_owned(),
        DOCTOR.to_owned(),
        "doctor".to_owned(),
        format!("{engine:?}"),
        Command::new("id")
            .arg("-u")
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default(),
    ];
    for mount in &project.mounts {
        let fs = crate::disk::filesystem(&mount.host).unwrap_or_else(|| "unknown".to_owned());
        let listed = Command::new("ls")
            .arg("-lnd")
            .arg(&mount.host)
            .output()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
            .unwrap_or_default();
        println!("  {} on {fs}: {listed}", mount.host.display());
        let access = match mount.access {
            Access::ReadWrite => "rw",
            Access::ReadOnly => "ro",
        };
        command.extend([mount.target.as_str().to_owned(), access.to_owned(), fs]);
    }
    start(project, true, command, None)
}

const DOCTOR: &str = include_str!("../templates/doctor.sh");

fn start(
    project: &Project,
    safe: bool,
    command: Vec<String>,
    key: Option<Key>,
) -> Result<ExitStatus, LaunchError> {
    let image = Image::new(&project.container).ensure()?;
    let engine = Engine::detect().map_err(LaunchError::Engine)?;
    if engine == Engine::RootlessDocker {
        warn_network_mounts(project);
    }
    let meta = std::fs::metadata(&project.root).map_err(|source| LaunchError::Owner {
        path: project.root.clone(),
        source,
    })?;
    let folder = managed_folder()?;
    let write = |name: &str, text: &str| {
        let path = folder.path().join(name);
        std::fs::write(&path, text).map_err(|source| LaunchError::Managed { path, source })
    };
    write("CLAUDE.md", &managed::instructions(project))?;
    write("managed-settings.json", &managed::settings(project, safe))?;
    write("empty", "")?;
    for (path, text) in managed::plugin(project) {
        let path = folder.path().join("plugin").join(path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|source| LaunchError::Managed {
                path: parent.to_owned(),
                source,
            })?;
        }
        std::fs::write(&path, text).map_err(|source| LaunchError::Managed { path, source })?;
    }
    let launch = Launch {
        image,
        engine,
        owner: (meta.uid(), meta.gid()),
        groups: host_groups(),
        managed: folder.path().to_owned(),
        terminal: std::io::IsTerminal::is_terminal(&std::io::stdin()),
        command,
    };
    let mut engine_command = Command::new(PROGRAM);
    engine_command.args(launch.args(project));
    if let Some(key) = key {
        engine_command.env(KEY_INSIDE, key.expose());
    }
    engine_command.status().map_err(LaunchError::Start)
}

/// A new folder for the managed files. On macOS in the user's caches: the
/// engine's VM sees only the folders it shares, and Colima, for one, shares
/// the home folder but not the system's temporary one. A folder it does not
/// share would be mounted empty.
fn managed_folder() -> Result<tempfile::TempDir, LaunchError> {
    let home = std::env::var_os("HOME").filter(|_| cfg!(target_os = "macos"));
    let parent = home.map_or_else(std::env::temp_dir, |home| {
        PathBuf::from(home).join("Library/Caches/sandbox")
    });
    std::fs::create_dir_all(&parent)
        .and_then(|()| {
            tempfile::Builder::new()
                .prefix("sandbox-")
                .tempdir_in(&parent)
        })
        .map_err(|source| LaunchError::Managed {
            path: parent,
            source,
        })
}

/// The current user's groups, from `id -G`; none if it cannot say. None on
/// macOS: the engine's VM shares files as the user, whoever writes, and the
/// host's groups mean nothing there.
fn host_groups() -> Vec<u32> {
    if cfg!(target_os = "macos") {
        return Vec::new();
    }
    Command::new("id")
        .arg("-G")
        .output()
        .map(|out| {
            String::from_utf8_lossy(&out.stdout)
                .split_whitespace()
                .filter_map(|group| group.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

/// Says so before the start when a writable mount is on a network
/// filesystem: the agent's writes there are refused, with no clue why.
fn warn_network_mounts(project: &Project) {
    for mount in &project.mounts {
        if mount.access != Access::ReadWrite {
            continue;
        }
        let Some(kind) = crate::disk::filesystem(&mount.host) else {
            continue;
        };
        if crate::disk::is_network(&kind) {
            eprintln!(
                "warning: {} is on {kind}, a network filesystem. Under rootless Docker \
                 the agent likely cannot write there. Work in a copy on a local disk, \
                 such as /tmp/$USER, or use Docker or Podman.",
                mount.host.display()
            );
        }
    }
}

/// `sandbox-<folder name>-<hash of its path>`: readable, and two projects
/// with the same folder name never share one.
#[must_use]
pub fn volume_name(root: &Path) -> String {
    let name: String = root
        .file_name()
        .map(|name| name.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default()
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '-'
            }
        })
        .collect();
    let hash = Sha256::digest(root.as_os_str().as_encoded_bytes());
    format!(
        "sandbox-{name}-{:02x}{:02x}{:02x}",
        hash[0], hash[1], hash[2]
    )
}
