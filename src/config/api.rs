use serde::Deserialize;

/// The model endpoint and the models the agent may choose from. The key is
/// never here: it comes from the personal config or the environment, so a
/// project's file can be shared.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Api {
    /// An Anthropic-compatible endpoint, such as `https://api.example.de`.
    pub url: String,
    /// The models, in the order the picker shows them; never empty.
    pub models: Vec<Model>,
    /// Index into `models` of the one a session starts with.
    default: usize,
    /// The model for background tasks such as titles and summaries. It need
    /// not be listed: it is not offered in the picker, and its short tasks
    /// never come near the context.
    fast: Option<String>,
    context: Tokens,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Model {
    /// As the endpoint names it.
    pub id: String,
    /// As the picker shows it.
    pub label: String,
    pub context: Tokens,
    pub output: Option<Tokens>,
}

/// A number of tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Tokens(u32);

impl Api {
    #[must_use]
    pub fn default_model(&self) -> &Model {
        &self.models[self.default]
    }

    /// The id of the model for background tasks: `fast`, else the default.
    #[must_use]
    pub fn fast_model(&self) -> &str {
        self.fast.as_deref().unwrap_or(&self.default_model().id)
    }

    /// The context a session assumes. Claude Code keeps one window for a
    /// session, whatever model it switches to, so it is the smallest: a larger
    /// model compacts early, none overflows.
    #[must_use]
    pub fn context(&self) -> Tokens {
        self.context
    }

    /// Starts sessions with `id` instead, one of the listed models.
    ///
    /// # Errors
    ///
    /// When `id` is not listed.
    pub fn choose(&mut self, id: &str) -> Result<(), String> {
        let Some(index) = self.models.iter().position(|model| model.id == id) else {
            let listed: Vec<&str> = self.models.iter().map(|m| m.id.as_str()).collect();
            return Err(format!(
                "model `{id}` is not listed; listed: {}",
                listed.join(", ")
            ));
        };
        self.default = index;
        Ok(())
    }

    /// From models already read: `default` among them.
    pub(super) fn assemble(
        url: String,
        models: Vec<Model>,
        default: &str,
        fast: Option<String>,
    ) -> Option<Self> {
        let default = models.iter().position(|model| model.id == default)?;
        let context = models.iter().map(|model| model.context).min()?;
        Some(Self {
            url,
            models,
            default,
            fast,
            context,
        })
    }

    /// The output limit a session assumes, the smallest any model sets.
    #[must_use]
    pub fn output(&self) -> Option<Tokens> {
        self.models.iter().filter_map(|model| model.output).min()
    }
}

impl Tokens {
    fn parse(text: &str) -> Result<Self, String> {
        let wrong = || format!("`{text}` must be a number of tokens, such as `128k` or `1m`");
        let lower = text.trim().to_ascii_lowercase();
        let (digits, factor) = match lower.strip_suffix('k') {
            Some(digits) => (digits, 1_000),
            None => match lower.strip_suffix('m') {
                Some(digits) => (digits, 1_000_000),
                None => (lower.as_str(), 1),
            },
        };
        let tokens = digits
            .parse::<u32>()
            .ok()
            .and_then(|n| n.checked_mul(factor))
            .ok_or_else(wrong)?;
        if tokens == 0 {
            return Err(wrong());
        }
        Ok(Self(tokens))
    }

    #[must_use]
    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawApi {
    url: String,
    default: String,
    fast: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct RawModel {
    pub(super) id: String,
    /// Only in the personal config, which lists several.
    pub(super) provider: Option<String>,
    label: Option<String>,
    context: String,
    output: Option<String>,
}

/// One `[[model]]`, or none when its numbers are wrong.
pub(super) fn model(raw: RawModel, problems: &mut Vec<String>) -> Option<Model> {
    let context = tokens(&raw.id, "context", &raw.context, problems);
    let output = match raw.output.as_deref() {
        Some(text) => tokens(&raw.id, "output", text, problems).map(Some),
        None => Some(None),
    };
    let (context, output) = (context?, output?);
    let label = raw.label.unwrap_or_else(|| raw.id.clone());
    Some(Model {
        id: raw.id,
        label,
        context,
        output,
    })
}

/// Whether `url` can be an endpoint's.
pub(super) fn check_url(what: &str, url: &str, problems: &mut Vec<String>) {
    if !(url.starts_with("https://") || url.starts_with("http://")) {
        problems.push(format!(
            "{what} `{url}` must start with https:// or http://"
        ));
    }
}

/// The `[api]` table and the `[[model]]` list; both or neither.
pub(super) fn resolve(
    api: Option<RawApi>,
    models: Vec<RawModel>,
    problems: &mut Vec<String>,
) -> Option<Api> {
    let Some(api) = api else {
        if !models.is_empty() {
            problems.push("[[model]] needs an [api] with its url".to_owned());
        }
        return None;
    };
    check_url("api.url", &api.url, problems);
    let listed = !models.is_empty();
    let mut resolved: Vec<Model> = Vec::new();
    for raw in models {
        if raw.provider.is_some() {
            problems.push(format!(
                "model `{}`: `provider` belongs in the personal config; a project has one [api]",
                raw.id
            ));
        }
        if resolved.iter().any(|seen| seen.id == raw.id) {
            problems.push(format!("model `{}` is listed twice", raw.id));
            continue;
        }
        if let Some(model) = model(raw, problems) {
            resolved.push(model);
        }
    }
    if resolved.is_empty() {
        if !listed {
            problems.push("[api] needs at least one [[model]]".to_owned());
        }
        return None;
    }
    let api_default = api.default.clone();
    let built = Api::assemble(api.url, resolved, &api.default, api.fast);
    if built.is_none() {
        problems.push(format!(
            "api.default `{api_default}` is not a listed [[model]]"
        ));
    }
    built
}

fn tokens(model: &str, key: &str, text: &str, problems: &mut Vec<String>) -> Option<Tokens> {
    match Tokens::parse(text) {
        Ok(tokens) => Some(tokens),
        Err(problem) => {
            problems.push(format!("model `{model}`: {key} {problem}"));
            None
        }
    }
}
