use std::fs;

use sandbox::{Engine, FILE_NAME, Launch, Project, instructions, plugin, settings};
use tempfile::TempDir;

const API: &str = "[api]\nurl = \"https://api.example.de/v1/\"\ndefault = \"big\"\nfast = \"tiny\"\n\n\
                   [[model]]\nid = \"big\"\nlabel = \"Big\"\ncontext = \"256k\"\n\n\
                   [[model]]\nid = \"small\"\ncontext = \"128k\"\noutput = \"8k\"\n";

fn project(extra: &str) -> (TempDir, Project) {
    project_with("\"uv\"", extra)
}

fn project_with(features: &str, extra: &str) -> (TempDir, Project) {
    let home = TempDir::new().expect("a temporary folder");
    let root = home.path().join("demo");
    fs::create_dir_all(root.join("app/.git")).expect("a repository");
    fs::create_dir_all(root.join("conventions")).expect("a folder");
    fs::write(root.join("app/CLAUDE.md"), "planted").expect("a file in the mount");
    fs::write(root.join("CLAUDE.md"), "# demo").expect("the project's instructions");
    let config = format!(
        "[[mount]]\npath = \"app\"\n\n[[mount]]\npath = \"conventions\"\nread-only = true\n\n\
         [container]\nimage = \"python:3.12-slim\"\nfeatures = [{features}]\nmemory = \"4g\"\n{extra}"
    );
    fs::write(root.join(FILE_NAME), config).expect("sandbox.toml written");
    let project = Project::find(&root, home.path()).expect("a valid project");
    (home, project)
}

fn args(project: &Project, engine: Engine) -> Vec<String> {
    let launch = Launch {
        image: "sandbox:test".to_owned(),
        engine,
        owner: (1000, 1000),
        groups: vec![1000, 2000],
        managed: "/tmp/managed".into(),
        terminal: true,
        command: vec!["claude".to_owned()],
    };
    launch
        .args(project)
        .into_iter()
        .map(|arg| arg.into_string().expect("UTF-8"))
        .collect()
}

fn has_pair(args: &[String], flag: &str, value: &str) -> bool {
    args.windows(2)
        .any(|pair| pair[0] == flag && pair[1] == value)
}

#[test]
fn mounts_each_folder_as_its_file_says() {
    let (_home, project) = project("");
    let args = args(&project, Engine::Docker);
    let app = project.mounts[0].host.display();
    let conventions = project.mounts[1].host.display();
    assert!(
        has_pair(&args, "--volume", &format!("{app}:/workspace/app")),
        "{args:?}"
    );
    assert!(
        has_pair(
            &args,
            "--volume",
            &format!("{conventions}:/workspace/conventions:ro")
        ),
        "{args:?}"
    );
}

#[test]
fn hides_git_and_keeps_instructions_read_only() {
    let (_home, project) = project("");
    let args = args(&project, Engine::Docker);
    let app = project.mounts[0].host.display();
    assert!(
        has_pair(
            &args,
            "--mount",
            "type=tmpfs,destination=/workspace/app/.git,tmpfs-mode=0555"
        ),
        "{args:?}"
    );
    assert!(
        has_pair(
            &args,
            "--volume",
            &format!("{app}/CLAUDE.md:/workspace/app/CLAUDE.md:ro")
        ),
        "{args:?}"
    );
    let root = project.root.display();
    assert!(
        has_pair(
            &args,
            "--volume",
            &format!("{root}/CLAUDE.md:/workspace/CLAUDE.md:ro")
        ),
        "{args:?}"
    );
    assert!(has_pair(
        &args,
        "--volume",
        "/tmp/managed/managed-settings.json:/etc/claude-code/managed-settings.json:ro"
    ));
}

#[test]
fn runs_as_the_owner_without_privileges() {
    let (_home, project) = project("");
    let docker = args(&project, Engine::Docker);
    assert!(has_pair(&docker, "--user", "1000:1000"));
    assert!(has_pair(&docker, "--cap-drop", "ALL"));
    assert!(has_pair(&docker, "--memory", &(4u64 << 30).to_string()));
    assert!(has_pair(&docker, "--group-add", "2000"));
    assert!(
        !has_pair(&docker, "--group-add", "1000"),
        "the primary group"
    );
    let rootless = args(&project, Engine::RootlessDocker);
    assert!(!rootless.iter().any(|arg| arg == "--group-add"));
    assert!(has_pair(&rootless, "--user", "0:0"));
    assert!(has_pair(&rootless, "--cap-add", "DAC_OVERRIDE"));
    assert!(!has_pair(&docker, "--cap-add", "DAC_OVERRIDE"));
    let podman = args(&project, Engine::Podman);
    assert!(has_pair(&podman, "--userns", "keep-id"));
    assert!(
        has_pair(&podman, "--user", "1000:1000"),
        "the image says USER root"
    );
}

#[test]
fn passes_the_key_by_name_only() {
    let (_home, without) = project("");
    assert!(
        !args(&without, Engine::Docker)
            .iter()
            .any(|arg| arg.contains("ANTHROPIC_AUTH_TOKEN"))
    );
    let (_home, with) = project(API);
    let args = args(&with, Engine::Docker);
    assert!(has_pair(&args, "--env", "ANTHROPIC_AUTH_TOKEN"), "{args:?}");
}

#[test]
fn ends_with_the_image_and_the_command() {
    let (_home, project) = project("");
    let args = args(&project, Engine::Docker);
    assert_eq!(&args[args.len() - 2..], ["sandbox:test", "claude"]);
}

#[test]
fn tells_the_agent_its_mounts_and_only_the_installed_tools() {
    let (_home, project) = project("");
    let text = instructions(&project);
    assert!(text.contains("- `/workspace/app`: writable"), "{text}");
    assert!(
        text.contains("- `/workspace/conventions`: read-only"),
        "{text}"
    );
    assert!(text.contains("`uv`: "), "{text}");
    assert!(!text.contains("ast-grep"), "utils is not installed: {text}");
}

#[test]
fn settings_offer_exactly_the_listed_models() {
    let (_home, project) = project(API);
    let settings: serde_json::Value =
        serde_json::from_str(&settings(&project, false)).expect("JSON");
    assert_eq!(settings["model"], "big");
    assert_eq!(
        settings["env"]["ANTHROPIC_BASE_URL"],
        "https://api.example.de"
    );
    assert_eq!(
        settings["availableModels"],
        serde_json::json!(["big", "small", "tiny"]),
        "the fast model is allowed, so background tasks may use it"
    );
    assert_eq!(settings["modelPicker"]["options"][1]["label"], "small");
    assert_eq!(settings["env"]["ANTHROPIC_DEFAULT_HAIKU_MODEL"], "tiny");
    assert_eq!(
        settings["modelPicker"]["options"].as_array().map(Vec::len),
        Some(2),
        "the fast model is not offered"
    );
    assert_eq!(settings["env"]["CLAUDE_CODE_MAX_CONTEXT_TOKENS"], "128000");
    assert_eq!(settings["env"]["CLAUDE_CODE_MAX_OUTPUT_TOKENS"], "8000");
    assert_eq!(settings["permissions"]["defaultMode"], "bypassPermissions");
}

#[test]
fn safe_mode_keeps_the_prompts() {
    let (_home, project) = project("");
    let settings: serde_json::Value =
        serde_json::from_str(&settings(&project, true)).expect("JSON");
    assert!(settings.get("permissions").is_none(), "{settings}");
}

#[test]
fn settings_carry_the_features_hooks() {
    let (_home, with) = project_with("\"uv\", \"rtk\"", "");
    let hooked: serde_json::Value = serde_json::from_str(&settings(&with, false)).expect("JSON");
    assert_eq!(
        hooked["hooks"]["PreToolUse"][0]["hooks"][0]["command"], "rtk hook claude",
        "{hooked}"
    );
    let (_home, without) = project("");
    let plain: serde_json::Value = serde_json::from_str(&settings(&without, false)).expect("JSON");
    assert!(plain.get("hooks").is_none(), "{plain}");
}

#[test]
fn connects_the_language_servers_through_a_plugin() {
    let (_home, without) = project("");
    assert!(plugin(&without).is_empty());
    assert!(
        !args(&without, Engine::Docker)
            .iter()
            .any(|arg| arg.contains("CLAUDE_CODE_PLUGIN_DIRS"))
    );
    let (_home, with) = project_with("\"uv\", \"lsp-python\"", "");
    let files = plugin(&with);
    let (_, lsp) = files
        .iter()
        .find(|(path, _)| *path == ".lsp.json")
        .expect("an .lsp.json");
    let lsp: serde_json::Value = serde_json::from_str(lsp).expect("JSON");
    assert_eq!(lsp["python"]["command"], "basedpyright-langserver");
    assert_eq!(lsp["python"]["args"], serde_json::json!(["--stdio"]));
    assert_eq!(lsp["python"]["extensionToLanguage"][".py"], "python");
    let args = args(&with, Engine::Docker);
    assert!(
        has_pair(
            &args,
            "--env",
            "CLAUDE_CODE_PLUGIN_DIRS=/etc/claude-code/plugin"
        ),
        "{args:?}"
    );
    assert!(
        has_pair(
            &args,
            "--volume",
            "/tmp/managed/plugin:/etc/claude-code/plugin:ro"
        ),
        "{args:?}"
    );
}

#[test]
fn the_project_as_workspace_keeps_its_own_files_read_only() {
    let home = TempDir::new().expect("a temporary folder");
    let root = home.path().join("demo");
    fs::create_dir_all(root.join(".claude")).expect("a folder");
    fs::write(root.join("CLAUDE.md"), "# demo").expect("instructions");
    fs::write(
        root.join(FILE_NAME),
        "[[mount]]\npath = \".\"\n\n[container]\nimage = \"python:3.12-slim\"\n",
    )
    .expect("sandbox.toml written");
    let project = Project::find(&root, home.path()).expect("a valid project");
    let args = args(&project, Engine::Docker);
    let root = project.root.display();
    assert!(
        has_pair(&args, "--volume", &format!("{root}:/workspace")),
        "{args:?}"
    );
    for name in ["sandbox.toml", "CLAUDE.md", ".claude"] {
        let spec = format!("{root}/{name}:/workspace/{name}:ro");
        assert_eq!(
            args.iter().filter(|arg| **arg == spec).count(),
            1,
            "{name} once, read-only: {args:?}"
        );
    }
}

#[test]
fn a_mount_above_the_project_keeps_sandbox_toml_read_only() {
    let home = TempDir::new().expect("a temporary folder");
    let parent = home.path().join("outer");
    fs::create_dir_all(parent.join("demo")).expect("a folder");
    let inner = parent.join("demo");
    fs::write(
        inner.join(FILE_NAME),
        "[[mount]]\npath = \"~/outer\"\n\n[container]\nimage = \"python:3.12-slim\"\n",
    )
    .expect("sandbox.toml written");
    let project = Project::find(&inner, home.path()).expect("a valid project");
    let args = args(&project, Engine::Docker);
    let spec = format!(
        "{}/sandbox.toml:/workspace/outer/demo/sandbox.toml:ro",
        project.root.display()
    );
    assert!(args.contains(&spec), "{args:?}");
}
