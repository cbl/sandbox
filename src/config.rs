use std::fmt;
use std::io;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;

mod api;
mod personal;

pub use api::{Api, Model, Tokens};
pub use personal::{Personal, Provider, Selection};

use crate::feature::Feature;
use crate::image::HOME;

/// What `sandbox init` writes: a container, and the rest as examples.
pub const STARTER: &str = include_str!("../templates/sandbox.toml");

/// The file that makes a folder a project.
pub const FILE_NAME: &str = "sandbox.toml";

/// Where a mount goes when `at` is not given: `/workspace/<folder name>`.
const WORKSPACE: &str = "/workspace";

/// Paths sandbox fills itself. A mount there would replace the project's
/// instructions, the managed settings, or the volumes, so it is refused.
fn reserved() -> [String; 5] {
    [
        format!("{WORKSPACE}/CLAUDE.md"),
        format!("{WORKSPACE}/.claude"),
        "/etc/claude-code".to_owned(),
        format!("{HOME}/.claude"),
        format!("{HOME}/.cache"),
    ]
}

/// A project: the folder that holds `sandbox.toml`, and what the file says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Project {
    pub root: PathBuf,
    pub mounts: Vec<Mount>,
    pub container: Container,
    /// The model endpoint; without it, Claude Code asks to log in.
    pub api: Option<Api>,
}

/// A host folder or file the container sees.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Mount {
    /// Absolute, with links resolved.
    pub host: PathBuf,
    pub target: ContainerPath,
    pub access: Access,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Access {
    ReadOnly,
    ReadWrite,
}

/// What the container is built from and how it runs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Container {
    /// The base image, as `docker pull` takes it.
    pub image: String,
    /// Installed on top of the image in this order, after those every image
    /// gets.
    pub features: Vec<Feature>,
    pub memory: Option<Memory>,
}

/// An absolute path inside the container, without `.` or `..`.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord)]
pub struct ContainerPath(String);

impl ContainerPath {
    fn parse(text: &str) -> Result<Self, String> {
        if !text.starts_with('/') {
            return Err(format!("`{text}` must be an absolute path"));
        }
        let parts: Vec<&str> = text.split('/').filter(|part| !part.is_empty()).collect();
        if parts.iter().any(|part| *part == "." || *part == "..") {
            return Err(format!("`{text}` must not contain `.` or `..`"));
        }
        if parts.is_empty() {
            return Err("`/` cannot be mounted over".to_owned());
        }
        if text.contains(':') {
            return Err(format!("`{text}` must not contain `:`"));
        }
        Ok(Self(format!("/{}", parts.join("/"))))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    fn is_within(&self, other: &str) -> bool {
        self.0 == other
            || self
                .0
                .strip_prefix(other)
                .is_some_and(|rest| rest.starts_with('/'))
    }
}

impl fmt::Display for ContainerPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// A memory limit, in bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Memory(u64);

impl Memory {
    // Docker refuses a limit below 6 MiB.
    const MIN: u64 = 6 * 1024 * 1024;

    fn parse(text: &str) -> Result<Self, String> {
        let wrong = || format!("memory `{text}` must be a number with k, m, or g, such as `8g`");
        let lower = text.trim().to_ascii_lowercase();
        let (digits, unit) = lower.split_at(
            lower
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(lower.len()),
        );
        let factor: u64 = match unit {
            "k" => 1 << 10,
            "m" => 1 << 20,
            "g" => 1 << 30,
            _ => return Err(wrong()),
        };
        let bytes = digits
            .parse::<u64>()
            .ok()
            .and_then(|n| n.checked_mul(factor))
            .ok_or_else(wrong)?;
        if bytes < Self::MIN {
            return Err(format!("memory `{text}` is below the 6m Docker allows"));
        }
        Ok(Self(bytes))
    }

    #[must_use]
    pub fn bytes(self) -> u64 {
        self.0
    }
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ConfigError {
    #[error("no {FILE_NAME} in {} or a folder above it", start.display())]
    NotFound { start: PathBuf },
    #[error("cannot read {}", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("{} is not valid TOML", path.display())]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("{}:\n  {}", path.display(), problems.join("\n  "))]
    Invalid {
        path: PathBuf,
        problems: Vec<String>,
    },
}

impl Project {
    /// Reads the `sandbox.toml` in `start` or the nearest folder above it.
    /// `home` is what `~/` in a mount's path stands for.
    ///
    /// # Errors
    ///
    /// When no folder has the file, it cannot be read or parsed, or what it
    /// says is wrong; every problem in the file is reported at once.
    pub fn find(start: &Path, home: &Path) -> Result<Self, ConfigError> {
        // Resolved as the mounts are, so they compare: on macOS `/tmp` and
        // the temporary folders are links into `/private`.
        let start = start.canonicalize().unwrap_or_else(|_| start.to_owned());
        let root = start
            .ancestors()
            .find(|folder| folder.join(FILE_NAME).is_file())
            .ok_or_else(|| ConfigError::NotFound {
                start: start.clone(),
            })?;
        Self::read(root, home)
    }

    /// Whether the project installs the `git` Feature, which asks that each
    /// mount's `.git` stay as the mount is instead of being covered.
    #[must_use]
    pub fn installs_git(&self) -> bool {
        self.container
            .features
            .iter()
            .any(|feature| feature.id == "git")
    }

    fn read(root: &Path, home: &Path) -> Result<Self, ConfigError> {
        let path = root.join(FILE_NAME);
        let text = std::fs::read_to_string(&path).map_err(|source| ConfigError::Read {
            path: path.clone(),
            source,
        })?;
        let raw: RawProject = toml::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.clone(),
            source,
        })?;
        let mut problems = Vec::new();
        let mut mounts = Vec::new();
        for mount in raw.mount {
            match mount.resolve(root, home) {
                Ok(mount) => mounts.push(mount),
                Err(problem) => problems.push(problem),
            }
        }
        check_targets(root, &mounts, &mut problems);
        let container = raw.container.resolve(&mut problems);
        let api = api::resolve(raw.api, raw.model, &mut problems);
        if !problems.is_empty() {
            return Err(ConfigError::Invalid { path, problems });
        }
        Ok(Self {
            root: root.to_owned(),
            mounts,
            container,
            api,
        })
    }
}

fn check_targets(root: &Path, mounts: &[Mount], problems: &mut Vec<String>) {
    let mut seen: Vec<&ContainerPath> = Vec::new();
    for mount in mounts {
        if mount.target.as_str() == WORKSPACE && mount.host != root {
            problems.push(format!(
                "mount `{}`: only the project itself (`.`) can be {WORKSPACE}",
                mount.host.display()
            ));
        }
        if let Some(reserved) = reserved()
            .into_iter()
            .find(|reserved| mount.target.is_within(reserved))
        {
            problems.push(format!(
                "mount `{}`: {reserved} is filled by sandbox",
                mount.host.display()
            ));
        }
        if seen.contains(&&mount.target) {
            problems.push(format!("two mounts at {}", mount.target));
        }
        seen.push(&mount.target);
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProject {
    #[serde(default)]
    mount: Vec<RawMount>,
    container: RawContainer,
    api: Option<api::RawApi>,
    #[serde(default)]
    model: Vec<api::RawModel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "kebab-case")]
struct RawMount {
    path: String,
    at: Option<String>,
    #[serde(default)]
    read_only: bool,
}

impl RawMount {
    fn resolve(self, root: &Path, home: &Path) -> Result<Mount, String> {
        let at = |problem: String| format!("mount `{}`: {problem}", self.path);
        let given = match self.path.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => root.join(&self.path),
        };
        // Docker would create a missing folder on the host, owned by root.
        let host = given.canonicalize().map_err(|err| match err.kind() {
            io::ErrorKind::NotFound => at("does not exist".to_owned()),
            _ => at(format!("cannot be resolved: {err}")),
        })?;
        // Resolved too, or a linked home would pass.
        let home = home.canonicalize().unwrap_or_else(|_| home.to_owned());
        if host == Path::new("/") || host == home {
            return Err(at(
                "the root and the home folder are never mounted".to_owned()
            ));
        }
        // The engine's `-v` takes `host:target:mode`.
        if host.to_string_lossy().contains(':') {
            return Err(at("a path with `:` cannot be mounted".to_owned()));
        }
        let target = match &self.at {
            Some(text) => ContainerPath::parse(text).map_err(at)?,
            // The project itself is the workspace, where the agent starts.
            None if host == root => ContainerPath::parse(WORKSPACE).map_err(at)?,
            None => default_target(&host)
                .ok_or_else(|| at("has no folder name; give `at`".to_owned()))?,
        };
        let access = if self.read_only {
            Access::ReadOnly
        } else {
            Access::ReadWrite
        };
        Ok(Mount {
            host,
            target,
            access,
        })
    }
}

fn default_target(host: &Path) -> Option<ContainerPath> {
    let Some(Component::Normal(name)) = host.components().next_back() else {
        return None;
    };
    ContainerPath::parse(&format!("{WORKSPACE}/{}", name.to_str()?)).ok()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawContainer {
    image: String,
    #[serde(default)]
    features: Vec<String>,
    memory: Option<String>,
}

impl RawContainer {
    fn resolve(self, problems: &mut Vec<String>) -> Container {
        if self.image.trim().is_empty() || self.image.contains(char::is_whitespace) {
            problems.push(format!(
                "container.image `{}` must be an image name, such as `python:3.12-slim`",
                self.image
            ));
        }
        let mut features: Vec<Feature> = Vec::new();
        for id in &self.features {
            match Feature::built_in(id) {
                _ if features.iter().any(|feature| feature.id == *id) => {
                    problems.push(format!("container.features names `{id}` twice"));
                }
                Some(_) if !Feature::choosable().any(|choosable| choosable == id) => {
                    problems.push(format!("container.features: `{id}` is always installed"));
                }
                Some(feature) => features.push(feature),
                None => problems.push(format!(
                    "container.features: no Feature `{id}`; there are {}",
                    Feature::choosable().collect::<Vec<_>>().join(", ")
                )),
            }
        }
        let memory = match self.memory.as_deref().map(Memory::parse) {
            Some(Ok(memory)) => Some(memory),
            Some(Err(problem)) => {
                problems.push(format!("container.{problem}"));
                None
            }
            None => None,
        };
        Container {
            image: self.image,
            features,
            memory,
        }
    }
}
