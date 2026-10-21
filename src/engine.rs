//! The container engine. Docker, rootless Docker, and Podman all answer to
//! `docker`; they differ in how the container's user maps to the host's.

use std::io;
use std::process::{Command, Stdio};

/// The command every engine answers to.
pub(crate) const PROGRAM: &str = "docker";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Engine {
    /// The container runs as the host user's UID.
    Docker,
    /// Only the container's root maps to the host user, so it runs as root.
    RootlessDocker,
    /// The host user's UID is kept in a user namespace.
    Podman,
}

impl Engine {
    /// Asks the engine which it is.
    ///
    /// # Errors
    ///
    /// When `docker` cannot be run or does not answer.
    pub fn detect() -> io::Result<Self> {
        if output(&["--version"])?
            .to_ascii_lowercase()
            .contains("podman")
        {
            return Ok(Self::Podman);
        }
        let options = output(&["info", "--format", "{{.SecurityOptions}}"])?;
        Ok(if options.contains("rootless") {
            Self::RootlessDocker
        } else {
            Self::Docker
        })
    }
}

fn output(args: &[&str]) -> io::Result<String> {
    let out = Command::new(PROGRAM)
        .args(args)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()?;
    if !out.status.success() {
        return Err(io::Error::other(format!(
            "`{PROGRAM} {}` failed ({})",
            args.join(" "),
            out.status
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
