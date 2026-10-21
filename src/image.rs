//! The image a project runs in: its base image with the Features on top,
//! built once and tagged by a hash of everything that went into it, so an
//! unchanged project never builds again and a changed one always does.
//!
//! The image does not depend on who runs it. The container runs as the host
//! user's UID with a fixed home, so one image serves every user of a machine.

use std::fmt::Write as _;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};

use sha2::{Digest, Sha256};

use crate::config::Container;
use crate::engine::PROGRAM;
use crate::feature::{self, Feature};

/// The agent's home inside the container.
pub(crate) const HOME: &str = "/home/agent";

/// A base image and the Features to install on it, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Image {
    base: String,
    features: Vec<Feature>,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum ImageError {
    #[error("cannot run `{PROGRAM}`; is Docker or Podman installed?")]
    EngineMissing(#[source] io::Error),
    #[error("cannot write the build folder {}", path.display())]
    Folder { path: PathBuf, source: io::Error },
    #[error("building {tag} from `{base}` failed ({status}); the build's output above says why")]
    Build {
        tag: String,
        base: String,
        status: ExitStatus,
    },
}

impl Image {
    /// The image for `container`: the Features always installed, then the
    /// project's.
    #[must_use]
    pub fn new(container: &Container) -> Self {
        let features = feature::always()
            .chain(container.features.iter().cloned())
            .collect();
        Self {
            base: container.image.clone(),
            features,
        }
    }

    /// The tag, `sandbox:<hash>`.
    #[must_use]
    pub fn tag(&self) -> String {
        let mut hasher = Sha256::new();
        hasher.update(self.dockerfile());
        for feature in &self.features {
            for (name, text) in feature.files {
                hasher.update(format!("\n{}/{name}\n", feature.id));
                hasher.update(text);
            }
        }
        let hex = hasher
            .finalize()
            .iter()
            .take(6)
            .fold(String::new(), |mut hex, byte| {
                let _ = write!(hex, "{byte:02x}");
                hex
            });
        format!("sandbox:{hex}")
    }

    /// The Dockerfile that builds it. Each Feature is a layer of its own, so a
    /// Feature added at the end rebuilds only that layer.
    #[must_use]
    pub fn dockerfile(&self) -> String {
        // USER root: the base image may have switched to a user of its own.
        let mut text = format!("FROM {}\nUSER root\nENV SANDBOX_HOME={HOME}\n", self.base);
        for feature in &self.features {
            let id = &feature.id;
            let at = format!("/tmp/sandbox-features/{id}");
            let _ = writeln!(
                text,
                "COPY features/{id} {at}\nRUN cd {at} && bash install.sh && rm -rf {at}"
            );
        }
        let _ = write!(text, "ENV HOME={HOME}");
        for (key, value) in self.features.iter().flat_map(|feature| &feature.env) {
            let _ = write!(text, " {key}={}", quoted(value));
        }
        // The base image's entrypoint is its own business; every container
        // starts through the base Feature's.
        text.push_str("\nWORKDIR /workspace\nENTRYPOINT [\"sandbox-start\"]\nCMD [\"bash\"]\n");
        text
    }

    /// Builds the image unless one with its tag exists already, printing the
    /// build's progress as it goes. Returns the tag.
    ///
    /// # Errors
    ///
    /// When the engine cannot be run, the build folder cannot be written, or
    /// the build fails.
    pub fn ensure(&self) -> Result<String, ImageError> {
        let tag = self.tag();
        if exists(&tag)? {
            return Ok(tag);
        }
        let folder = tempfile::tempdir().map_err(|source| ImageError::Folder {
            path: std::env::temp_dir(),
            source,
        })?;
        self.write_context(folder.path())?;
        let status = Command::new(PROGRAM)
            .args(["build", "--tag", &tag])
            .arg(folder.path())
            .stdin(Stdio::null())
            .status()
            .map_err(ImageError::EngineMissing)?;
        if !status.success() {
            return Err(ImageError::Build {
                tag,
                base: self.base.clone(),
                status,
            });
        }
        Ok(tag)
    }

    fn write_context(&self, folder: &Path) -> Result<(), ImageError> {
        let write = |path: PathBuf, text: &str| {
            std::fs::write(&path, text).map_err(|source| ImageError::Folder { path, source })
        };
        write(folder.join("Dockerfile"), &self.dockerfile())?;
        for feature in &self.features {
            let at = folder.join("features").join(&feature.id);
            std::fs::create_dir_all(&at).map_err(|source| ImageError::Folder {
                path: at.clone(),
                source,
            })?;
            for (name, text) in feature.files {
                write(at.join(name), text)?;
            }
        }
        Ok(())
    }
}

fn exists(tag: &str) -> Result<bool, ImageError> {
    let status = Command::new(PROGRAM)
        .args(["image", "inspect", tag])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(ImageError::EngineMissing)?;
    Ok(status.success())
}

/// A value as Dockerfile's `ENV` takes it, in double quotes.
fn quoted(value: &str) -> String {
    format!("\"{}\"", value.replace('\\', "\\\\").replace('"', "\\\""))
}
