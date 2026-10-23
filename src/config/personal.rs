//! The personal config, `~/.config/sandbox/config.toml`: the providers a
//! user reaches, with their keys, and the models on them. It applies to
//! every project whose `sandbox.toml` has no `[api]` of its own.

use std::collections::BTreeMap;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use serde::Deserialize;

use super::ConfigError;
use super::api::{self, Api, Model, RawModel};
use crate::key::Key;

/// Where it is under the config folder, `~/.config` unless
/// `XDG_CONFIG_HOME` says otherwise.
const FILE: &str = "sandbox/config.toml";

/// The personal config, read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Personal {
    pub path: PathBuf,
    default: String,
    fast: Option<String>,
    providers: Vec<Provider>,
    /// Each with the index of its provider.
    models: Vec<(usize, Model)>,
}

/// Where models are reached, and with which key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Provider {
    pub name: String,
    pub url: String,
    pub key: Option<Key>,
}

/// What a session gets from the personal config.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    pub api: Api,
    pub key: Option<Key>,
    /// The models on other providers, which one session cannot reach yet.
    pub skipped: Vec<String>,
}

impl Personal {
    /// The personal config of the user whose home is `home`, if they have one.
    ///
    /// # Errors
    ///
    /// As [`Personal::read`].
    pub fn load(home: &Path) -> Result<Option<Self>, ConfigError> {
        let folder = std::env::var_os("XDG_CONFIG_HOME")
            .filter(|folder| !folder.is_empty())
            .map_or_else(|| home.join(".config"), PathBuf::from);
        Self::read(&folder.join(FILE))
    }

    /// The personal config at `path`, or none when there is no file.
    ///
    /// # Errors
    ///
    /// When the file cannot be read or parsed, says something wrong, or holds
    /// a key while others may read it.
    pub fn read(path: &Path) -> Result<Option<Self>, ConfigError> {
        let text = match std::fs::read_to_string(path) {
            Ok(text) => text,
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(source) => {
                return Err(ConfigError::Read {
                    path: path.to_owned(),
                    source,
                });
            }
        };
        let raw: RawPersonal = toml::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.to_owned(),
            source,
        })?;
        let mut problems = Vec::new();
        let mut providers = Vec::new();
        for (name, provider) in raw.providers {
            api::check_url(
                &format!("providers.{name}.url"),
                &provider.url,
                &mut problems,
            );
            if provider.key.as_deref() == Some("") {
                problems.push(format!("providers.{name}.key is empty"));
            }
            providers.push(Provider {
                name,
                url: provider.url,
                key: provider.key.filter(|key| !key.is_empty()).map(Key::new),
            });
        }
        if providers.iter().any(|provider| provider.key.is_some()) {
            check_private(path, &mut problems);
        }
        let mut models: Vec<(usize, Model)> = Vec::new();
        for raw_model in raw.model {
            let Some(name) = raw_model.provider.clone() else {
                problems.push(format!("model `{}` needs a provider", raw_model.id));
                continue;
            };
            let Some(index) = providers.iter().position(|p| p.name == name) else {
                problems.push(format!(
                    "model `{}`: no provider `{name}`; add [providers.{name}]",
                    raw_model.id
                ));
                continue;
            };
            if models.iter().any(|(_, seen)| seen.id == raw_model.id) {
                problems.push(format!("model `{}` is listed twice", raw_model.id));
                continue;
            }
            if let Some(model) = api::model(raw_model, &mut problems) {
                models.push((index, model));
            }
        }
        for (key, id) in [("default", Some(&raw.default)), ("fast", raw.fast.as_ref())] {
            if let Some(id) = id
                && !models.iter().any(|(_, model)| model.id == *id)
            {
                problems.push(format!("{key} `{id}` is not a listed [[model]]"));
            }
        }
        if !problems.is_empty() {
            return Err(ConfigError::Invalid {
                path: path.to_owned(),
                problems,
            });
        }
        Ok(Some(Self {
            path: path.to_owned(),
            default: raw.default,
            fast: raw.fast,
            providers,
            models,
        }))
    }

    /// The session for `model`, or for the default: that model's provider,
    /// and the models on it.
    ///
    /// # Errors
    ///
    /// When `model` is not listed.
    pub fn select(&self, model: Option<&str>) -> Result<Selection, String> {
        let id = model.unwrap_or(&self.default);
        let Some(&(index, _)) = self.models.iter().find(|(_, m)| m.id == id) else {
            return Err(format!(
                "model `{id}` is not listed in {}",
                self.path.display()
            ));
        };
        let provider = &self.providers[index];
        let (here, elsewhere): (Vec<_>, Vec<_>) =
            self.models.iter().partition(|(at, _)| *at == index);
        let fast = self
            .fast
            .clone()
            .filter(|fast| here.iter().any(|(_, m)| m.id == *fast));
        let models: Vec<Model> = here.into_iter().map(|(_, m)| m.clone()).collect();
        let api = Api::assemble(provider.url.clone(), models, id, fast)
            .ok_or_else(|| format!("model `{id}` has no provider"))?;
        Ok(Selection {
            api,
            key: provider.key.clone(),
            skipped: elsewhere.into_iter().map(|(_, m)| m.id.clone()).collect(),
        })
    }

    /// The default model's id.
    #[must_use]
    pub fn default_model(&self) -> &str {
        &self.default
    }

    /// Every model, with its provider, in the order of the file.
    pub fn models(&self) -> impl Iterator<Item = (&Model, &Provider)> {
        self.models
            .iter()
            .map(|(index, model)| (model, &self.providers[*index]))
    }

    /// The provider `model` is on.
    #[must_use]
    pub fn provider_of(&self, model: &str) -> Option<&Provider> {
        self.models()
            .find(|(m, _)| m.id == model)
            .map(|(_, provider)| provider)
    }

    #[must_use]
    pub fn providers(&self) -> &[Provider] {
        &self.providers
    }
}

/// A file with a key must be the owner's alone, as `ssh` asks of its keys.
fn check_private(path: &Path, problems: &mut Vec<String>) {
    match std::fs::metadata(path) {
        Ok(meta) if meta.permissions().mode() & 0o077 != 0 => problems.push(format!(
            "holds a key but others may read it; run `chmod 600 {}`",
            path.display()
        )),
        Ok(_) => {}
        Err(err) => problems.push(format!("cannot check who may read it: {err}")),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPersonal {
    default: String,
    fast: Option<String>,
    #[serde(default)]
    providers: BTreeMap<String, RawProvider>,
    #[serde(default)]
    model: Vec<RawModel>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RawProvider {
    url: String,
    key: Option<String>,
}
