//! Asking an endpoint what it speaks: which request formats and ways of
//! sending the key it accepts, and which models it offers.
//!
//! Runs on the host, never in a container: it holds the key.

use std::io::{BufRead as _, BufReader};
use std::time::{Duration, Instant};

use reqwest::blocking::{Client, RequestBuilder, Response};
use serde_json::{Value, json};

/// A request format and a way of sending the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Anthropic Messages, the key in `x-api-key`: Claude Code's
    /// `ANTHROPIC_API_KEY`.
    AnthropicApiKey,
    /// Anthropic Messages, the key as `Authorization: Bearer`: Claude Code's
    /// `ANTHROPIC_AUTH_TOKEN`.
    AnthropicBearer,
    /// OpenAI Chat Completions, the key as `Authorization: Bearer`.
    OpenAi,
}

impl Format {
    pub const ALL: [Self; 3] = [Self::AnthropicApiKey, Self::AnthropicBearer, Self::OpenAi];

    #[must_use]
    pub fn describe(self) -> &'static str {
        match self {
            Self::AnthropicApiKey => "Anthropic Messages, x-api-key",
            Self::AnthropicBearer => "Anthropic Messages, Bearer",
            Self::OpenAi => "OpenAI Chat Completions, Bearer",
        }
    }

    fn path(self) -> &'static str {
        match self {
            Self::AnthropicApiKey | Self::AnthropicBearer => "/v1/messages",
            Self::OpenAi => "/v1/chat/completions",
        }
    }
}

/// What an endpoint answered to one format.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Answer {
    /// It answered with a completion, and with a tool call when asked for one.
    Works,
    /// It answered, but without the tool call it was asked for: it cannot
    /// drive an agent through this format.
    NoToolCall { said: String },
    /// It refused the key, so the format is understood but not the auth.
    KeyRefused { status: u16, said: String },
    /// No such route, or, on some servers, no such model.
    NotFound { said: String },
    /// Anything else: a model it does not know, a malformed request, a fault.
    Failed { status: u16, said: String },
    /// No answer at all.
    Unreachable(String),
}

/// How fast a model answered one streamed request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Speed {
    /// From sending the request to the first token: queueing and reading the
    /// prompt.
    pub first_token: Duration,
    /// From the first token to the last.
    pub generating: Duration,
    /// The tokens it generated, thinking included, as the endpoint counts them.
    pub tokens: u64,
}

impl Speed {
    /// Tokens per second while generating, after the first.
    #[must_use]
    pub fn per_second(&self) -> f64 {
        let seconds = self.generating.as_secs_f64();
        if seconds == 0.0 {
            return 0.0;
        }
        #[expect(clippy::cast_precision_loss, reason = "a count of tokens")]
        let tokens = self.tokens.saturating_sub(1) as f64;
        tokens / seconds
    }
}

/// A model an endpoint lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub id: String,
    /// The context length, when the endpoint says it.
    pub context: Option<u64>,
}

/// The endpoint at `url`, with `key`.
pub struct Endpoint {
    base: String,
    key: String,
    client: Client,
}

impl std::fmt::Debug for Endpoint {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Endpoint")
            .field("base", &self.base)
            .finish_non_exhaustive()
    }
}

impl Endpoint {
    /// # Errors
    ///
    /// When the HTTP client cannot be set up, such as with no TLS roots.
    pub fn new(url: &str, key: String) -> reqwest::Result<Self> {
        let client = Client::builder().timeout(Duration::from_secs(60)).build()?;
        Ok(Self {
            base: base_of(url),
            key,
            client,
        })
    }

    /// Sends a short request for `model` in `format`: a plain one, or with
    /// `tools`, one that only an answer calling the tool passes.
    #[must_use]
    pub fn test(&self, format: Format, model: &str, probe: Probe) -> Answer {
        let body = request_body(format, model, probe);
        let request = self
            .client
            .post(format!("{}{}", self.base, format.path()))
            .json(&body);
        let response = match self.authorized(request, format).send() {
            Ok(response) => response,
            Err(err) => return Answer::Unreachable(err.to_string()),
        };
        if !response.status().is_success() {
            return refusal(response);
        }
        let body: Value = match response.json() {
            Ok(body) => body,
            Err(err) => {
                return Answer::Failed {
                    status: 200,
                    said: format!("not JSON: {err}"),
                };
            }
        };
        if probe == Probe::Tools && !calls_tool(format, &body) {
            return Answer::NoToolCall {
                said: first_line(&body.to_string()),
            };
        }
        Answer::Works
    }

    /// The models the endpoint lists at `/v1/models`, asked as each format
    /// would ask, the first that answers.
    ///
    /// # Errors
    ///
    /// What the last attempt answered, when none listed any.
    pub fn models(&self) -> Result<Vec<Listed>, Answer> {
        let mut last = Answer::NotFound {
            said: String::new(),
        };
        for format in [Format::AnthropicBearer, Format::AnthropicApiKey] {
            let request = self.client.get(format!("{}/v1/models", self.base));
            match self.authorized(request, format).send() {
                Ok(response) if response.status().is_success() => {
                    let body: Value = response
                        .json()
                        .map_err(|err| Answer::Unreachable(err.to_string()))?;
                    return Ok(listed(&body));
                }
                Ok(response) => last = refusal(response),
                Err(err) => last = Answer::Unreachable(err.to_string()),
            }
        }
        Err(last)
    }

    /// Streams one answer of a few hundred tokens from `model`, as Claude
    /// Code asks, and times it.
    ///
    /// # Errors
    ///
    /// What the endpoint answered, when it did not stream an answer with a
    /// token count.
    pub fn speed(&self, model: &str) -> Result<Speed, Answer> {
        let format = Format::AnthropicBearer;
        let body = json!({
            "model": model,
            "max_tokens": 2048,
            "stream": true,
            "messages": [{ "role": "user", "content": SPEED_PROMPT }],
        });
        let request = self
            .client
            .post(format!("{}{}", self.base, format.path()))
            .timeout(Duration::from_secs(300))
            .json(&body);
        let start = Instant::now();
        let response = self
            .authorized(request, format)
            .send()
            .map_err(|err| Answer::Unreachable(err.to_string()))?;
        if !response.status().is_success() {
            return Err(refusal(response));
        }
        let mut first = None;
        let mut tokens = None;
        for line in BufReader::new(response).lines() {
            let line = line.map_err(|err| Answer::Unreachable(err.to_string()))?;
            let Some(data) = line.strip_prefix("data:") else {
                continue;
            };
            let Ok(event) = serde_json::from_str::<Value>(data.trim()) else {
                continue;
            };
            if event["type"] == "content_block_delta" && first.is_none() {
                first = Some(start.elapsed());
            }
            // `message_start` carries a count too; the last one is the total.
            let usage = match event["type"].as_str() {
                Some("message_start") => &event["message"]["usage"],
                _ => &event["usage"],
            };
            if let Some(count) = usage["output_tokens"].as_u64() {
                tokens = Some(count);
            }
        }
        let end = start.elapsed();
        match (first, tokens) {
            (Some(first), Some(tokens)) if tokens > 0 => Ok(Speed {
                first_token: first,
                generating: end.saturating_sub(first),
                tokens,
            }),
            _ => Err(Answer::Failed {
                status: 200,
                said: "the stream had no tokens or no token count".to_owned(),
            }),
        }
    }

    fn authorized(&self, request: RequestBuilder, format: Format) -> RequestBuilder {
        match format {
            Format::AnthropicApiKey => request
                .header("x-api-key", &self.key)
                .header("anthropic-version", "2023-06-01"),
            Format::AnthropicBearer => request
                .bearer_auth(&self.key)
                .header("anthropic-version", "2023-06-01"),
            Format::OpenAi => request.bearer_auth(&self.key),
        }
    }
}

/// The URL without a trailing `/` or `/v1`: Claude Code's base URL omits the
/// version, OpenAI clients' usually include it, and both are accepted here.
#[must_use]
pub fn base_of(url: &str) -> String {
    let url = url.trim_end_matches('/');
    url.strip_suffix("/v1").unwrap_or(url).to_owned()
}

/// The models in a `/v1/models` answer, which Anthropic and OpenAI both give
/// as `data[].id`. The context length goes by several names across servers.
#[must_use]
pub fn listed(body: &Value) -> Vec<Listed> {
    let Some(data) = body["data"].as_array() else {
        return Vec::new();
    };
    data.iter()
        .filter_map(|model| {
            let id = model["id"].as_str()?.to_owned();
            let context = [
                "context_length",
                "max_model_len",
                "context_window",
                "max_input_tokens",
            ]
            .iter()
            .find_map(|key| model[key].as_u64());
            Some(Listed { id, context })
        })
        .collect()
}

/// Why a request that did not succeed failed.
fn refusal(response: Response) -> Answer {
    let status = response.status().as_u16();
    let said = first_line(&response.text().unwrap_or_default());
    match status {
        401 | 403 => Answer::KeyRefused { status, said },
        404 | 405 => Answer::NotFound { said },
        _ => Answer::Failed { status, said },
    }
}

/// The first line is enough to say why; a page of HTML is not.
fn first_line(text: &str) -> String {
    text.lines()
        .next()
        .unwrap_or_default()
        .chars()
        .take(160)
        .collect()
}

/// What a test asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Probe {
    /// Any answer.
    Text,
    /// A call of the one tool offered: what an agent does on every turn.
    Tools,
}

const TOOL: &str = "get_weather";

/// Long enough to time, the same for every model.
const SPEED_PROMPT: &str = "Write the numbers from 1 to 300 as English words, \
                            separated by commas, and nothing else.";

fn request_body(format: Format, model: &str, probe: Probe) -> Value {
    let (prompt, max_tokens) = match probe {
        Probe::Text => ("Say ok.", 16),
        // Room for a model that thinks before it calls.
        Probe::Tools => ("What is the weather in Berlin? Use the tool.", 1024),
    };
    let mut body = json!({
        "model": model,
        "max_tokens": max_tokens,
        "messages": [{ "role": "user", "content": prompt }],
    });
    if probe == Probe::Tools {
        let description = "The current weather in a city.";
        let schema = json!({
            "type": "object",
            "properties": { "city": { "type": "string" } },
            "required": ["city"],
        });
        body["tools"] = match format {
            Format::AnthropicApiKey | Format::AnthropicBearer => {
                json!([{ "name": TOOL, "description": description, "input_schema": schema }])
            }
            Format::OpenAi => json!([{
                "type": "function",
                "function": { "name": TOOL, "description": description, "parameters": schema },
            }]),
        };
    }
    body
}

/// Whether an answer in `format` calls the offered tool.
#[must_use]
pub fn calls_tool(format: Format, body: &Value) -> bool {
    match format {
        Format::AnthropicApiKey | Format::AnthropicBearer => {
            body["content"].as_array().is_some_and(|blocks| {
                blocks
                    .iter()
                    .any(|b| b["type"] == "tool_use" && b["name"] == TOOL)
            })
        }
        Format::OpenAi => body["choices"][0]["message"]["tool_calls"]
            .as_array()
            .is_some_and(|calls| calls.iter().any(|c| c["function"]["name"] == TOOL)),
    }
}
