use std::fs;
use std::os::unix::fs::PermissionsExt as _;
use std::path::{Path, PathBuf};

use sandbox::{ConfigError, Personal};
use tempfile::TempDir;

const CONFIG: &str = r#"
default = "flash"
fast = "flash"

[providers.blablador]
url = "https://api.blablador.example/v1/"
key = "secret-one"

[providers.router]
url = "https://router.example"
key = "secret-two"

[[model]]
id = "flash"
provider = "blablador"
label = "Flash"
context = "1m"

[[model]]
id = "kimi"
provider = "blablador"
context = "256k"

[[model]]
id = "far"
provider = "router"
context = "128k"
"#;

fn write(text: &str, mode: u32) -> (TempDir, PathBuf) {
    let folder = TempDir::new().expect("a temporary folder");
    let path = folder.path().join("config.toml");
    fs::write(&path, text).expect("written");
    fs::set_permissions(&path, fs::Permissions::from_mode(mode)).expect("mode set");
    (folder, path)
}

fn problems(path: &Path) -> Vec<String> {
    match Personal::read(path) {
        Err(ConfigError::Invalid { problems, .. }) => problems,
        other => panic!("expected problems, got {other:?}"),
    }
}

#[test]
fn no_file_is_no_config() {
    let folder = TempDir::new().expect("a temporary folder");
    let read = Personal::read(&folder.path().join("config.toml")).expect("no error");
    assert!(read.is_none());
}

#[test]
fn a_session_gets_the_default_models_provider_and_its_models() {
    let (_folder, path) = write(CONFIG, 0o600);
    let personal = Personal::read(&path).expect("valid").expect("a config");
    let selection = personal.select(None).expect("the default");
    assert_eq!(selection.api.url, "https://api.blablador.example/v1/");
    assert_eq!(selection.api.default_model().id, "flash");
    let ids: Vec<&str> = selection.api.models.iter().map(|m| m.id.as_str()).collect();
    assert_eq!(ids, ["flash", "kimi"]);
    assert_eq!(selection.api.context().get(), 256_000);
    assert_eq!(
        selection.key.as_ref().map(sandbox::Key::expose),
        Some("secret-one")
    );
    assert_eq!(selection.skipped, ["far"]);
}

#[test]
fn choosing_a_model_switches_to_its_provider() {
    let (_folder, path) = write(CONFIG, 0o600);
    let personal = Personal::read(&path).expect("valid").expect("a config");
    let selection = personal.select(Some("far")).expect("listed");
    assert_eq!(selection.api.url, "https://router.example");
    assert_eq!(
        selection.key.as_ref().map(sandbox::Key::expose),
        Some("secret-two")
    );
    assert_eq!(
        selection.api.fast_model(),
        "far",
        "fast is on another provider"
    );
    let refused = personal.select(Some("nowhere")).expect_err("not listed");
    assert!(refused.contains("not listed"), "{refused}");
}

#[test]
fn a_key_others_may_read_is_refused() {
    let (_folder, path) = write(CONFIG, 0o644);
    let problems = problems(&path);
    assert!(
        problems.iter().any(|p| p.contains("chmod 600")),
        "{problems:?}"
    );
}

#[test]
fn without_a_key_the_mode_does_not_matter() {
    let text = CONFIG
        .replace("key = \"secret-one\"\n", "")
        .replace("key = \"secret-two\"\n", "");
    let (_folder, path) = write(&text, 0o644);
    let personal = Personal::read(&path).expect("valid").expect("a config");
    assert!(personal.select(None).expect("the default").key.is_none());
}

#[test]
fn every_model_needs_a_known_provider_and_the_default_a_model() {
    let text = CONFIG
        .replace("provider = \"router\"", "provider = \"nowhere\"")
        .replace("default = \"flash\"", "default = \"missing\"");
    let (_folder, path) = write(&text, 0o600);
    let problems = problems(&path);
    assert!(
        problems.iter().any(|p| p.contains("no provider `nowhere`")),
        "{problems:?}"
    );
    assert!(
        problems.iter().any(|p| p.contains("default `missing`")),
        "{problems:?}"
    );
}

#[test]
fn a_key_never_shows_in_debug_output() {
    let (_folder, path) = write(CONFIG, 0o600);
    let personal = Personal::read(&path).expect("valid").expect("a config");
    let shown = format!("{personal:?}");
    assert!(!shown.contains("secret"), "{shown}");
}
