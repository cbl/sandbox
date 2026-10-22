use std::path::PathBuf;
use std::process::ExitCode;

use anyhow::{Context as _, bail};
use clap::{Parser, Subcommand};
use sandbox::{Answer, Endpoint, Format, Image, KEY_VARIABLE, Probe, Project};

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
    /// Asks the model endpoint what it supports, with the key in `SANDBOX_API_KEY`.
    Api {
        #[command(subcommand)]
        command: ApiCommand,
    },
}

#[derive(Subcommand)]
enum ApiCommand {
    /// Sends a one-token request in each format and says which work.
    Test {
        /// The endpoint; the project's `[api]` url if left out.
        #[arg(long)]
        url: Option<String>,
        /// The model to ask; the project's default if left out.
        #[arg(long)]
        model: Option<String>,
    },
    /// Times one streamed answer: how soon the first token comes and how
    /// many follow each second.
    Speed {
        /// The endpoint; the project's `[api]` url if left out.
        #[arg(long)]
        url: Option<String>,
        /// The model to time; every model of the project's `[api]` if left out.
        #[arg(long)]
        model: Option<String>,
    },
    /// Lists the models the endpoint offers.
    Models {
        /// The endpoint; the project's `[api]` url if left out.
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
    let command = match cli.command {
        Some(Commands::Init) => return init(&here, &home),
        // `api` works outside a project when given a url.
        Some(Commands::Api { command }) => return api(command, project().ok().as_ref()),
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
        Some(Commands::Claude { args }) => {
            std::iter::once("claude".to_owned()).chain(args).collect()
        }
        None => vec!["bash".to_owned()],
    };
    let status = sandbox::run(&project()?, cli.safe, command)?;
    // The container's own exit code, so scripts can rely on it.
    Ok(status
        .code()
        .and_then(|code| u8::try_from(code).ok())
        .map_or(ExitCode::FAILURE, ExitCode::from))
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
    println!("next: add your folders as [[mount]], your endpoint as [api], then `sandbox claude`");
    Ok(ExitCode::SUCCESS)
}

fn api(command: ApiCommand, project: Option<&Project>) -> anyhow::Result<ExitCode> {
    let configured = project.and_then(|project| project.api.as_ref());
    let given = match &command {
        ApiCommand::Test { url, .. }
        | ApiCommand::Speed { url, .. }
        | ApiCommand::Models { url } => url.clone(),
    };
    let Some(url) = given.or_else(|| configured.map(|api| api.url.clone())) else {
        bail!(
            "no endpoint: give --url, or run in a project whose {} has an [api]",
            sandbox::FILE_NAME
        );
    };
    let key = std::env::var(KEY_VARIABLE).with_context(|| format!("{KEY_VARIABLE} is not set"))?;
    let endpoint = Endpoint::new(&url, key)?;
    match command {
        ApiCommand::Test { model, .. } => {
            let Some(model) =
                model.or_else(|| configured.map(|api| api.default_model().id.clone()))
            else {
                bail!("no model: give --model, or list one in the project's [api]");
            };
            println!("{url}, model {model}:");
            println!("  {:<34} {:<8} tool call", "", "answer");
            let mut any = false;
            for format in Format::ALL {
                let text = endpoint.test(format, &model, Probe::Text);
                any |= text == Answer::Works;
                // A format that cannot answer at all cannot call a tool either.
                let (text, tools) = match text {
                    Answer::Works => (
                        "works".to_owned(),
                        describe(&endpoint.test(format, &model, Probe::Tools)),
                    ),
                    refused => (describe(&refused), "-".to_owned()),
                };
                println!("  {:<34} {text:<8} {tools}", format.describe());
            }
            Ok(if any {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        ApiCommand::Speed { model, .. } => {
            let models: Vec<String> = match model {
                Some(model) => vec![model],
                None => configured
                    .map(|api| api.models.iter().map(|m| m.id.clone()).collect())
                    .unwrap_or_default(),
            };
            if models.is_empty() {
                bail!("no model: give --model, or list some in the project's [api]");
            }
            println!("{url}, Anthropic Messages, Bearer:");
            println!(
                "  {:<34} {:>12} {:>8} {:>8}",
                "", "first token", "tokens", "tok/s"
            );
            let mut any = false;
            for model in &models {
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
            Ok(if any {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        ApiCommand::Models { .. } => match endpoint.models() {
            Ok(models) => {
                for model in models {
                    match model.context {
                        Some(context) => println!("{}  ({context} tokens)", model.id),
                        None => println!("{}", model.id),
                    }
                }
                Ok(ExitCode::SUCCESS)
            }
            Err(answer) => bail!("{url} lists no models: {}", describe(&answer)),
        },
    }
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
