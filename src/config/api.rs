use serde::Deserialize;

/// The model endpoint and the models the agent may choose from. The key is
/// never here: it comes from the environment, so the file can be shared.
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
    id: String,
    label: Option<String>,
    context: String,
    output: Option<String>,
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
    if !(api.url.starts_with("https://") || api.url.starts_with("http://")) {
        problems.push(format!(
            "api.url `{}` must start with https:// or http://",
            api.url
        ));
    }
    let listed = !models.is_empty();
    let mut resolved: Vec<Model> = Vec::new();
    for model in models {
        if resolved.iter().any(|seen| seen.id == model.id) {
            problems.push(format!("model `{}` is listed twice", model.id));
            continue;
        }
        let context = tokens(&model.id, "context", &model.context, problems);
        let output = match model.output.as_deref() {
            Some(text) => tokens(&model.id, "output", text, problems).map(Some),
            None => Some(None),
        };
        if let (Some(context), Some(output)) = (context, output) {
            let label = model.label.unwrap_or_else(|| model.id.clone());
            resolved.push(Model {
                id: model.id,
                label,
                context,
                output,
            });
        }
    }
    if resolved.is_empty() {
        if !listed {
            problems.push("[api] needs at least one [[model]]".to_owned());
        }
        return None;
    }
    let Some(default) = resolved.iter().position(|model| model.id == api.default) else {
        problems.push(format!(
            "api.default `{}` is not a listed [[model]]",
            api.default
        ));
        return None;
    };
    let fast = api.fast;
    let context = resolved.iter().map(|model| model.context).min()?;
    Some(Api {
        url: api.url,
        models: resolved,
        default,
        fast,
        context,
    })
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
