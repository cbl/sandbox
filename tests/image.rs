use sandbox::{Container, Feature, Image};

fn container(features: &[&str]) -> Container {
    Container {
        image: "python:3.12-slim".to_owned(),
        features: features
            .iter()
            .map(|id| Feature::built_in(id).expect("a built-in Feature"))
            .collect(),
        memory: None,
    }
}

#[test]
fn every_built_in_feature_parses() {
    for id in Feature::choosable().chain(["base", "claude"]) {
        let feature = Feature::built_in(id).expect("listed, so built in");
        assert_eq!(feature.id, id, "a Feature's id is its folder's name");
        assert!(
            feature.files.iter().any(|(name, _)| *name == "install.sh"),
            "{id}"
        );
    }
}

#[test]
fn installs_the_base_and_claude_first_then_the_projects_features_in_order() {
    let dockerfile = Image::new(&container(&["lsp-python", "utils"])).dockerfile();
    let order: Vec<&str> = dockerfile
        .lines()
        .filter_map(|line| line.strip_prefix("COPY features/"))
        .map(|rest| rest.split(' ').next().expect("a COPY line names a folder"))
        .collect();
    assert_eq!(order, ["base", "claude", "lsp-python", "utils"]);
    assert!(
        dockerfile.starts_with("FROM python:3.12-slim\n"),
        "{dockerfile}"
    );
}

#[test]
fn sets_the_features_variables() {
    let dockerfile = Image::new(&container(&["rtk"])).dockerfile();
    assert!(
        dockerfile.contains("RTK_TELEMETRY_DISABLED=\"1\""),
        "{dockerfile}"
    );
    assert!(
        dockerfile.contains("DISABLE_AUTOUPDATER=\"1\""),
        "{dockerfile}"
    );
}

#[test]
fn the_tag_changes_with_the_features_their_order_and_the_base() {
    let tag = Image::new(&container(&["utils"])).tag();
    assert_eq!(tag, Image::new(&container(&["utils"])).tag());
    assert_ne!(tag, Image::new(&container(&["utils", "rtk"])).tag());
    assert_ne!(tag, Image::new(&container(&["rtk", "utils"])).tag());

    let mut other_base = container(&["utils"]);
    other_base.image = "python:3.13-slim".to_owned();
    assert_ne!(tag, Image::new(&other_base).tag());
}
