//! What every session gets from outside the project: the managed `CLAUDE.md`,
//! which tells the agent where it is and what it has, and the managed
//! settings, which pick the models and the permission mode. Claude Code
//! always loads both, and the agent cannot change them.

use std::fmt::Write as _;

use serde_json::{Value, json};

use crate::config::{Access, Project};
use crate::feature::{self, Feature};

const TEMPLATE: &str = include_str!("../templates/CLAUDE.md");

/// The template's line about version control, and what replaces it when the
/// project installs the `git` Feature.
const VERSION_CONTROL: &str =
    "Version control happens outside: the repository's history is hidden, and you do not commit.";
const VERSION_CONTROL_GIT: &str =
    "Version control is available: the repository's `.git` is there to read, diff, and commit.";

/// Where Claude Code looks for both, inside the container.
pub(crate) const FOLDER: &str = "/etc/claude-code";

/// The plugin that connects the Features' language servers, inside the
/// container. Claude Code connects one only through a plugin.
pub(crate) const PLUGIN: &str = "/etc/claude-code/plugin";

/// The managed `CLAUDE.md` for `project`: its mounts and its Features'
/// commands, so the agent is told of exactly what is there.
#[must_use]
pub fn instructions(project: &Project) -> String {
    let mut mounts = String::new();
    for mount in &project.mounts {
        let access = match mount.access {
            Access::ReadWrite => "writable",
            Access::ReadOnly => "read-only",
        };
        let _ = writeln!(mounts, "- `{}`: {access}", mount.target);
    }
    let features: Vec<Feature> = feature::always()
        .chain(project.container.features.iter().cloned())
        .collect();
    let mut tools = String::new();
    for feature in &features {
        let plain: Vec<String> = feature
            .commands
            .iter()
            .filter(|c| c.note.is_none())
            .map(|c| format!("`{}`", c.name))
            .collect();
        if !plain.is_empty() {
            let _ = writeln!(tools, "- {}", plain.join(", "));
        }
        for command in &feature.commands {
            if let Some(note) = &command.note {
                let _ = writeln!(tools, "- `{}`: {note}", command.name);
            }
        }
    }
    let version_control = if project.installs_git() {
        VERSION_CONTROL_GIT
    } else {
        VERSION_CONTROL
    };
    TEMPLATE
        .replace(VERSION_CONTROL, version_control)
        .replace("{{mounts}}", mounts.trim_end())
        .replace("{{tools}}", tools.trim_end())
}

/// The managed settings for `project`: without prompts unless `safe`, and the
/// models of its `[api]`, which the picker then shows alone.
#[must_use]
pub fn settings(project: &Project, safe: bool) -> String {
    let mut settings = json!({});
    if !safe {
        // The container is the boundary, so the agent asks no permission.
        settings["permissions"] = json!({ "defaultMode": "bypassPermissions" });
    }
    // The Features' hooks, so what they install is used; the project's own
    // hooks run beside them.
    let mut hooks = serde_json::Map::new();
    for feature in feature::always().chain(project.container.features.iter().cloned()) {
        for (event, matchers) in feature.hooks {
            let list = hooks.entry(event).or_insert_with(|| json!([]));
            if let (Some(list), Some(matchers)) = (list.as_array_mut(), matchers.as_array()) {
                list.extend(matchers.iter().cloned());
            }
        }
    }
    if !hooks.is_empty() {
        settings["hooks"] = Value::Object(hooks);
    }
    let mut env = json!({ "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1" });
    if let Some(api) = &project.api {
        let default = &api.default_model().id;
        settings["model"] = json!(default);
        // The fast model is allowed, so background tasks may use it, but not
        // offered in the picker.
        let mut allowed: Vec<&str> = api.models.iter().map(|m| m.id.as_str()).collect();
        if !allowed.contains(&api.fast_model()) {
            allowed.push(api.fast_model());
        }
        settings["availableModels"] = json!(allowed);
        settings["modelPicker"] = json!({
            "replaceBuiltInOptions": true,
            "options": api.models.iter().map(|m| json!({ "model": m.id, "label": m.label })).collect::<Vec<Value>>(),
        });
        // Claude Code appends `/v1/messages` itself.
        env["ANTHROPIC_BASE_URL"] = json!(crate::probe::base_of(&api.url));
        // Claude Code asks for these by alias for subagents and background
        // work; an alias the endpoint does not know is an error.
        env["ANTHROPIC_DEFAULT_OPUS_MODEL"] = json!(default);
        env["ANTHROPIC_DEFAULT_SONNET_MODEL"] = json!(default);
        env["ANTHROPIC_DEFAULT_HAIKU_MODEL"] = json!(api.fast_model());
        env["CLAUDE_CODE_MAX_CONTEXT_TOKENS"] = json!(api.context().get().to_string());
        if let Some(output) = api.output() {
            env["CLAUDE_CODE_MAX_OUTPUT_TOKENS"] = json!(output.get().to_string());
        }
    }
    settings["env"] = env;
    settings.to_string()
}

/// The files of the plugin for `project`'s language servers, by path in the
/// plugin, or none when it has none.
#[must_use]
pub fn plugin(project: &Project) -> Vec<(&'static str, String)> {
    let mut servers = serde_json::Map::new();
    for lsp in project
        .container
        .features
        .iter()
        .filter_map(|f| f.lsp.as_ref())
    {
        let Some((command, args)) = lsp.command.split_first() else {
            continue;
        };
        let languages: serde_json::Map<String, Value> = lsp
            .extensions
            .iter()
            .map(|extension| (extension.clone(), json!(lsp.id)))
            .collect();
        servers.insert(
            lsp.id.clone(),
            json!({ "command": command, "args": args, "extensionToLanguage": languages }),
        );
    }
    if servers.is_empty() {
        return Vec::new();
    }
    let manifest = json!({
        "name": "sandbox",
        "description": "The language servers installed in this container.",
    });
    vec![
        (".claude-plugin/plugin.json", manifest.to_string()),
        (".lsp.json", Value::Object(servers).to_string()),
    ]
}
