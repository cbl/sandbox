use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, bail};
use clap::{Parser, Subcommand};
use sandbox::{Answer, Endpoint, Format, Image, KEY_VARIABLE, Key, Personal, Probe, Project};

/// Runs a coding agent in a container on the project around this folder.
/// Without a command, opens a shell in it.
#[derive(Parser)]
#[command(version)]
struct Cli {
    /// Ask before every action, as Claude Code does outside a container.
    #[arg(long, global = true)]
    safe: bool,
    #[command(subcommand)]
    command: Option<Commands>,
}

#[derive(Subcommand)]
enum Commands {
    /// Starts Claude Code; the arguments after it are Claude Code's.
    Claude {
        /// The model to start with, instead of the default.
        #[arg(long)]
        model: Option<String>,
        #[arg(trailing_var_arg = true, allow_hyphen_values = true)]
        args: Vec<String>,
    },
    /// Writes a starter `sandbox.toml` in this folder.
    Init,
    /// Checks that the container can use each mount as `sandbox.toml` says,
    /// and says why not.
    Doctor,
    /// Builds the project's image, unless it is built already.
    Build,
    /// Asks the model endpoints what they support.
    Api {
        #[command(subcommand)]
        command: ApiCommand,
    },
}

#[derive(Subcommand)]
enum ApiCommand {
    /// Sends a one-token request in each format and says which work.
    Test {
        /// The endpoint; the model's own if left out. Its key comes from
        /// `SANDBOX_API_KEY`.
        #[arg(long)]
        url: Option<String>,
        /// The model to ask; the default if left out.
        #[arg(long)]
        model: Option<String>,
    },
    /// Times one streamed answer: how soon the first token comes and how
    /// many follow each second.
    Speed {
        /// The endpoint; the model's own if left out. Its key comes from
        /// `SANDBOX_API_KEY`.
        #[arg(long)]
        url: Option<String>,
        /// The model to time; every listed model if left out.
        #[arg(long)]
        model: Option<String>,
    },
    /// Lists the models the endpoint offers.
    Models {
        /// The endpoint; every provider's if left out. Its key comes from
        /// `SANDBOX_API_KEY`.
        #[arg(long)]
        url: Option<String>,
    },
}

fn main() -> anyhow::Result<ExitCode> {
    let cli = Cli::parse();
    let home = std::env::var_os("HOME")
        .map(PathBuf::from)
        .context("HOME is not set")?;
    let here = std::env::current_dir().context("cannot read the current folder")?;
    let project = || Project::find(&here, &home);
    let (command, model) = match cli.command {
        Some(Commands::Init) => return init(&here, &home),
        // `api` works outside a project.
        Some(Commands::Api { command }) => {
            return api(
                command,
                project().ok().as_ref(),
                Personal::load(&home)?.as_ref(),
            );
        }
        Some(Commands::Doctor) => {
            let status = sandbox::doctor(&project()?)?;
            return Ok(if status.success() {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            });
        }
        Some(Commands::Build) => {
            println!("{}", Image::new(&project()?.container).ensure()?);
            return Ok(ExitCode::SUCCESS);
        }
        Some(Commands::Claude { model, args }) => (
            std::iter::once("claude".to_owned()).chain(args).collect(),
            model,
        ),
        None => (vec!["bash".to_owned()], None),
    };
    let mut project = project()?;
    let key = endpoint(&mut project, Personal::load(&home)?, model.as_deref())?;
    let status = sandbox::run(&project, cli.safe, command, key)?;
    // The container's own exit code, so scripts can rely on it.
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
}

/// Gives `project` its endpoint and returns the key for it: the project's own
/// `[api]`, else the personal config's provider of `model` or the default.
fn endpoint(
    project: &mut Project,
    personal: Option<Personal>,
    model: Option<&str>,
) -> anyhow::Result<Option<Key>> {
    if let Some(api) = &mut project.api {
        if let Some(model) = model {
            api.choose(model).map_err(anyhow::Error::msg)?;
        }
        return Ok(Key::from_env());
    }
    let Some(personal) = personal else {
        if model.is_some() {
            bail!(
                "no models to choose from: list them in ~/.config/sandbox/config.toml \
                 or in the project's [api]"
            );
        }
        return Ok(None);
    };
    let selection = personal.select(model).map_err(anyhow::Error::msg)?;
    if !selection.skipped.is_empty() {
        eprintln!(
            "note: one session reaches one provider for now; not offered: {}",
            selection.skipped.join(", ")
        );
    }
    project.api = Some(selection.api);
    Ok(selection.key.or_else(Key::from_env))
}

fn init(here: &std::path::Path, home: &std::path::Path) -> anyhow::Result<ExitCode> {
    let path = here.join(sandbox::FILE_NAME);
    if path.exists() {
        bail!("{} exists already", path.display());
    }
    std::fs::write(&path, sandbox::STARTER)
        .with_context(|| format!("cannot write {}", path.display()))?;
    Project::find(here, home)?;
    println!("wrote {}", path.display());
    println!("next: add your folders as [[mount]], then `sandbox claude`");
    Ok(ExitCode::SUCCESS)
}

/// One endpoint to ask, and the models to ask it about.
struct Target {
    url: String,
    key: Key,
    models: Vec<String>,
}

/// Which models a command asks about when none is given.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Which {
    Default,
    All,
}

/// The endpoints to ask: the given url, else the project's `[api]`, else the
/// personal config's providers.
fn targets(
    url: Option<String>,
    model: Option<String>,
    which: Which,
    project: Option<&Project>,
    personal: Option<&Personal>,
) -> anyhow::Result<Vec<Target>> {
    let configured = project.and_then(|project| project.api.as_ref());
    let env_key = || Key::from_env().with_context(|| format!("{KEY_VARIABLE} is not set"));
    if let Some(url) = url {
        let models = match (model, configured, personal) {
            (Some(model), _, _) => vec![model],
            (None, Some(api), _) if which == Which::All => {
                api.models.iter().map(|m| m.id.clone()).collect()
            }
            (None, Some(api), _) => vec![api.default_model().id.clone()],
            (None, None, Some(personal)) => vec![personal.default_model().to_owned()],
            (None, None, None) => Vec::new(),
        };
        return Ok(vec![Target {
            url,
            key: env_key()?,
            models,
        }]);
    }
    if let Some(api) = configured {
        let models = match model {
            Some(model) => vec![model],
            None if which == Which::All => api.models.iter().map(|m| m.id.clone()).collect(),
            None => vec![api.default_model().id.clone()],
        };
        return Ok(vec![Target {
            url: api.url.clone(),
            key: env_key()?,
            models,
        }]);
    }
    let Some(personal) = personal else {
        bail!(
            "no endpoint: give --url, list providers in ~/.config/sandbox/config.toml, \
             or run in a project whose {} has an [api]",
            sandbox::FILE_NAME
        );
    };
    let wanted: Vec<String> = match model {
        Some(model) => vec![model],
        None if which == Which::All => personal.models().map(|(m, _)| m.id.clone()).collect(),
        None => vec![personal.default_model().to_owned()],
    };
    let mut targets: Vec<Target> = Vec::new();
    for provider in personal.providers() {
        let models: Vec<String> = wanted
            .iter()
            .filter(|id| {
                personal
                    .provider_of(id)
                    .is_some_and(|p| p.name == provider.name)
            })
            .cloned()
            .collect();
        if models.is_empty() && !(which == Which::All && wanted.is_empty()) {
            continue;
        }
        let key = provider
            .key
            .clone()
            .or_else(Key::from_env)
            .with_context(|| format!("provider `{}` has no key", provider.name))?;
        targets.push(Target {
            url: provider.url.clone(),
            key,
            models,
        });
    }
    if let Some(unknown) = wanted.iter().find(|id| personal.provider_of(id).is_none()) {
        bail!(
            "model `{unknown}` is not listed in {}",
            personal.path.display()
        );
    }
    Ok(targets)
}

fn api(
    command: ApiCommand,
    project: Option<&Project>,
    personal: Option<&Personal>,
) -> anyhow::Result<ExitCode> {
    let mut any = false;
    match command {
        ApiCommand::Test { url, model } => {
            for target in targets(url, model, Which::Default, project, personal)? {
                let endpoint = Endpoint::new(&target.url, target.key.expose().to_owned())?;
                for model in &target.models {
                    any |= test(&endpoint, &target.url, model);
                }
            }
        }
        ApiCommand::Speed { url, model } => {
            for target in targets(url, model, Which::All, project, personal)? {
                let endpoint = Endpoint::new(&target.url, target.key.expose().to_owned())?;
                any |= speed(&endpoint, &target.url, &target.models);
            }
        }
        ApiCommand::Models { url } => {
            for target in targets(url, None, Which::All, project, personal)? {
                let endpoint = Endpoint::new(&target.url, target.key.expose().to_owned())?;
                println!("{}:", target.url);
                match endpoint.models() {
                    Ok(models) => {
                        any = true;
                        for model in models {
                            match model.context {
                                Some(context) => {
                                    println!("  {}  ({context} tokens)", model.id);
                                }
                                None => println!("  {}", model.id),
                            }
                        }
                    }
                    Err(answer) => println!("  lists no models: {}", describe(&answer)),
                }
            }
        }
    }
    Ok(if any {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    })
}

/// Prints which formats work for `model`; whether any did.
fn test(endpoint: &Endpoint, url: &str, model: &str) -> bool {
    println!("{url}, model {model}:");
    println!("  {:<34} {:<8} tool call", "", "answer");
    let mut any = false;
    for format in Format::ALL {
        let text = endpoint.test(format, model, Probe::Text);
        any |= text == Answer::Works;
        // A format that cannot answer at all cannot call a tool either.
        let (text, tools) = match text {
            Answer::Works => (
                "works".to_owned(),
                describe(&endpoint.test(format, model, Probe::Tools)),
            ),
            refused => (describe(&refused), "-".to_owned()),
        };
        println!("  {:<34} {text:<8} {tools}", format.describe());
    }
    any
}

/// Prints how fast each of `models` answers; whether any did.
fn speed(endpoint: &Endpoint, url: &str, models: &[String]) -> bool {
    println!("{url}, Anthropic Messages, Bearer:");
    println!(
        "  {:<34} {:>12} {:>8} {:>8}",
        "", "first token", "tokens", "tok/s"
    );
    let mut any = false;
    for model in models {
        match endpoint.speed(model) {
            Ok(speed) => {
                any = true;
                println!(
                    "  {model:<34} {:>11.1}s {:>8} {:>8.1}",
                    speed.first_token.as_secs_f64(),
                    speed.tokens,
                    speed.per_second()
                );
            }
            Err(answer) => println!("  {model:<34} {}", describe(&answer)),
        }
    }
    any
}

fn describe(answer: &Answer) -> String {
    match answer {
        Answer::Works => "works".to_owned(),
        Answer::NoToolCall { said } => format!("no tool call: {said}"),
        Answer::KeyRefused { status, said } => format!("key refused ({status}) {said}"),
        Answer::NotFound { said } => {
            format!("not found (404): no such route, or no such model {said}")
        }
        Answer::Failed { status, said } => format!("failed ({status}) {said}"),
        Answer::Unreachable(why) => format!("no answer: {why}"),
    }
}
