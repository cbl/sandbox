//! Runs a coding agent in a container on a project.
//!
//! A project is the folder that holds `sandbox.toml`. The file says which
//! folders the container sees, what it is built from, and which models the
//! agent uses; nothing else of the host is visible inside.

mod config;
mod disk;
mod engine;
mod feature;
mod image;
mod launch;
mod managed;
mod probe;

pub use config::{
    Access, Api, ConfigError, Container, ContainerPath, FILE_NAME, Memory, Model, Mount, Project,
    STARTER, Tokens,
};
pub use disk::{filesystem, filesystem_in, is_network};
pub use engine::Engine;
pub use feature::{Command, Feature, Lsp};
pub use image::{Image, ImageError};
pub use launch::{CACHE_VOLUME, KEY_VARIABLE, Launch, LaunchError, doctor, run, volume_name};
pub use managed::{instructions, plugin, settings};
pub use probe::{Answer, Endpoint, Format, Listed, Probe, Speed, base_of, calls_tool, listed};
