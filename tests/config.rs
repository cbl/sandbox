use std::fs;

use sandbox::{Access, ConfigError, FILE_NAME, Project};
use tempfile::TempDir;

struct Fixture {
    home: TempDir,
    root: std::path::PathBuf,
}

impl Fixture {
    fn new(config: &str, folders: &[&str]) -> Self {
        let home = TempDir::new().expect("a temporary folder");
        let root = home.path().join("project");
        for folder in folders {
            fs::create_dir_all(root.join(folder)).expect("a folder in the project");
        }
        fs::create_dir_all(&root).expect("the project folder");
        fs::write(root.join(FILE_NAME), config).expect("sandbox.toml written");
        Self { home, root }
    }

    fn read(&self) -> Result<Project, ConfigError> {
        Project::find(&self.root, self.home.path())
    }

    fn problems(&self) -> Vec<String> {
        match self.read() {
            Err(ConfigError::Invalid { problems, .. }) => problems,
            other => panic!("expected problems, got {other:?}"),
        }
    }
}

const CONTAINER: &str = "[container]\nimage = \"python:3.12-slim\"\n";

#[test]
fn reads_mounts_with_their_defaults() {
    let config = format!(
        "[[mount]]\npath = \"aipd\"\n\n[[mount]]\npath = \"conventions\"\nat = \"/conventions\"\nread-only = true\n\n{CONTAINER}"
    );
    let fixture = Fixture::new(&config, &["aipd", "conventions"]);
    let project = fixture.read().expect("a valid project");

    let mounts: Vec<_> = project
        .mounts
        .iter()
        .map(|m| (m.target.as_str(), m.access))
        .collect();
    assert_eq!(
        mounts,
        [
            ("/workspace/aipd", Access::ReadWrite),
            ("/conventions", Access::ReadOnly)
        ]
    );
    assert_eq!(
        project.mounts[0].host,
        fixture.root.join("aipd").canonicalize().expect("exists")
    );
}

#[test]
fn reads_the_container() {
    let config = "[container]\nimage = \"python:3.12-slim\"\nfeatures = [\"utils\", \"lsp-python\"]\nmemory = \"8g\"\n";
    let project = Fixture::new(config, &[]).read().expect("a valid project");

    assert_eq!(project.container.image, "python:3.12-slim");
    let ids: Vec<&str> = project
        .container
        .features
        .iter()
        .map(|f| f.id.as_str())
        .collect();
    assert_eq!(ids, ["utils", "lsp-python"]);
    assert_eq!(
        project.container.memory.map(sandbox::Memory::bytes),
        Some(8 << 30)
    );
}

#[test]
fn finds_the_file_from_a_folder_inside_the_project() {
    let fixture = Fixture::new(CONTAINER, &["aipd/src"]);
    let project =
        Project::find(&fixture.root.join("aipd/src"), fixture.home.path()).expect("found above");
    assert_eq!(project.root, fixture.root.canonicalize().expect("exists"));
}

#[test]
fn says_where_it_looked_when_there_is_no_file() {
    let home = TempDir::new().expect("a temporary folder");
    let err = Project::find(home.path(), home.path()).expect_err("no sandbox.toml");
    assert!(matches!(err, ConfigError::NotFound { .. }), "{err:?}");
}

#[test]
fn expands_home_in_a_mount_path() {
    let fixture = Fixture::new(
        &format!("[[mount]]\npath = \"~/datasets\"\nat = \"/data\"\n{CONTAINER}"),
        &[],
    );
    fs::create_dir(fixture.home.path().join("datasets")).expect("a folder in home");
    let project = fixture.read().expect("a valid project");
    assert_eq!(
        project.mounts[0].host,
        fixture
            .home
            .path()
            .join("datasets")
            .canonicalize()
            .expect("exists")
    );
}

#[test]
fn reports_every_problem_at_once() {
    let config = "[[mount]]\npath = \"missing\"\n\n[[mount]]\npath = \"a\"\nat = \"relative\"\n\n\
                  [container]\nimage = \"\"\nfeatures = [\"utils\", \"utils\"]\nmemory = \"lots\"\n";
    let problems = Fixture::new(config, &["a"]).problems();
    assert_eq!(problems.len(), 5, "{problems:#?}");
}

#[test]
fn refuses_a_missing_folder_rather_than_letting_docker_create_it() {
    let problems =
        Fixture::new(&format!("[[mount]]\npath = \"missing\"\n{CONTAINER}"), &[]).problems();
    assert!(problems[0].contains("does not exist"), "{problems:?}");
}

#[test]
fn refuses_the_home_folder() {
    let problems = Fixture::new(
        &format!("[[mount]]\npath = \"~/\"\nat = \"/home-of-host\"\n{CONTAINER}"),
        &[],
    )
    .problems();
    assert!(problems[0].contains("home folder"), "{problems:?}");
}

#[test]
fn refuses_paths_sandbox_fills() {
    for at in [
        "/workspace",
        "/workspace/CLAUDE.md",
        "/workspace/.claude/skills",
        "/etc/claude-code",
        "/home/agent/.cache/uv",
    ] {
        let config = format!("[[mount]]\npath = \"a\"\nat = \"{at}\"\n{CONTAINER}");
        let problems = Fixture::new(&config, &["a"]).problems();
        assert_eq!(problems.len(), 1, "{at}: {problems:?}");
    }
}

#[test]
fn allows_a_path_that_only_starts_like_a_reserved_one() {
    let config = format!("[[mount]]\npath = \"a\"\nat = \"/workspace/.claude-notes\"\n{CONTAINER}");
    Fixture::new(&config, &["a"]).read().expect("not reserved");
}

#[test]
fn refuses_two_mounts_at_one_path() {
    let config = format!(
        "[[mount]]\npath = \"a\"\nat = \"/x\"\n\n[[mount]]\npath = \"b\"\nat = \"/x/\"\n{CONTAINER}"
    );
    let problems = Fixture::new(&config, &["a", "b"]).problems();
    assert!(problems[0].contains("two mounts"), "{problems:?}");
}

#[test]
fn refuses_dot_dot_in_a_container_path() {
    let config = format!("[[mount]]\npath = \"a\"\nat = \"/workspace/../etc\"\n{CONTAINER}");
    assert_eq!(Fixture::new(&config, &["a"]).problems().len(), 1);
}

#[test]
fn refuses_unknown_keys() {
    let err = Fixture::new(
        &format!("[[mount]]\npath = \"a\"\nreadonly = true\n{CONTAINER}"),
        &["a"],
    )
    .read()
    .expect_err("a typo in a key");
    assert!(matches!(err, ConfigError::Parse { .. }), "{err:?}");
}

#[test]
fn refuses_memory_below_what_docker_allows() {
    let problems = Fixture::new("[container]\nimage = \"x\"\nmemory = \"1m\"\n", &[]).problems();
    assert!(problems[0].contains("below"), "{problems:?}");
}

#[test]
fn needs_a_container() {
    let err = Fixture::new("", &[]).read().expect_err("no [container]");
    assert!(matches!(err, ConfigError::Parse { .. }), "{err:?}");
}

#[test]
fn refuses_an_unknown_feature_and_names_the_known_ones() {
    let problems =
        Fixture::new("[container]\nimage = \"x\"\nfeatures = [\"utilz\"]\n", &[]).problems();
    assert!(
        problems[0].contains("utilz") && problems[0].contains("utils"),
        "{problems:?}"
    );
}

#[test]
fn refuses_a_feature_that_is_always_installed() {
    let problems =
        Fixture::new("[container]\nimage = \"x\"\nfeatures = [\"claude\"]\n", &[]).problems();
    assert!(problems[0].contains("always installed"), "{problems:?}");
}

const API: &str = "[api]\nurl = \"https://api.example.de\"\ndefault = \"a\"\n\n[[model]]\nid = \"a\"\ncontext = \"128k\"\n";

#[test]
fn reads_the_api_with_the_default_as_the_fast_model() {
    let project = Fixture::new(&format!("{CONTAINER}{API}"), &[])
        .read()
        .expect("a valid project");
    let api = project.api.expect("an [api]");
    assert_eq!(api.default_model().id, "a");
    assert_eq!(api.fast_model(), "a");
    assert_eq!(api.context().get(), 128_000);
}

#[test]
fn refuses_a_default_that_is_not_listed() {
    let config = format!(
        "{CONTAINER}{}",
        API.replace("default = \"a\"", "default = \"b\"")
    );
    let problems = Fixture::new(&config, &[]).problems();
    assert!(problems[0].contains("not a listed"), "{problems:?}");
}

#[test]
fn refuses_models_without_an_api() {
    let config = format!("{CONTAINER}[[model]]\nid = \"a\"\ncontext = \"128k\"\n");
    assert!(Fixture::new(&config, &[]).problems()[0].contains("needs an [api]"));
}

#[test]
fn refuses_a_context_that_is_not_a_number_of_tokens() {
    let config = format!("{CONTAINER}{}", API.replace("128k", "big"));
    assert!(Fixture::new(&config, &[]).problems()[0].contains("context"));
}

#[test]
fn the_starter_file_is_a_valid_project() {
    let home = TempDir::new().expect("a temporary folder");
    let root = home.path().join("fresh");
    fs::create_dir_all(&root).expect("a folder");
    fs::write(root.join(FILE_NAME), sandbox::STARTER).expect("written");
    let project = Project::find(&root, home.path()).expect("the starter parses");
    assert!(project.mounts.is_empty());
    assert!(project.api.is_none());
}

#[test]
fn the_project_itself_is_the_workspace() {
    let config = format!("[[mount]]\npath = \".\"\n{CONTAINER}");
    let project = Fixture::new(&config, &[]).read().expect("a valid project");
    assert_eq!(project.mounts[0].target.as_str(), "/workspace");
    assert_eq!(project.mounts[0].access, Access::ReadWrite);
}

#[test]
fn a_project_model_names_no_provider() {
    let config = format!(
        "{CONTAINER}\n[api]\nurl = \"https://api.example.de\"\ndefault = \"m\"\n\n\
         [[model]]\nid = \"m\"\nprovider = \"x\"\ncontext = \"8k\"\n"
    );
    let problems = Fixture::new(&config, &[]).problems();
    assert!(problems[0].contains("personal config"), "{problems:?}");
}

#[test]
fn a_project_file_never_holds_a_key() {
    let config = format!(
        "{CONTAINER}\n[api]\nurl = \"https://api.example.de\"\ndefault = \"m\"\nkey = \"secret\"\n\n\
         [[model]]\nid = \"m\"\ncontext = \"8k\"\n"
    );
    assert!(matches!(
        Fixture::new(&config, &[]).read(),
        Err(ConfigError::Parse { .. })
    ));
}
