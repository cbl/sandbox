use std::path::Path;

use sandbox::{filesystem_in, is_network};

const TABLE: &str = "\
22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw
40 22 0:50 / /home rw,relatime shared:20 - nfs4 files:/home rw,vers=4.2
41 40 8:3 / /home/me/local\\040disk rw shared:21 - xfs /dev/sda3 rw
";

#[test]
fn finds_the_deepest_mount() {
    assert_eq!(
        filesystem_in(TABLE, Path::new("/home/me/repo")).as_deref(),
        Some("nfs4")
    );
    assert_eq!(
        filesystem_in(TABLE, Path::new("/home/me/local disk/repo")).as_deref(),
        Some("xfs")
    );
    assert_eq!(
        filesystem_in(TABLE, Path::new("/tmp/x")).as_deref(),
        Some("ext4")
    );
}

#[test]
fn a_prefix_of_a_name_is_not_a_mount() {
    assert_eq!(
        filesystem_in(TABLE, Path::new("/homes/x")).as_deref(),
        Some("ext4")
    );
}

#[test]
fn knows_network_filesystems() {
    assert!(is_network("nfs4"));
    assert!(is_network("gpfs"));
    assert!(!is_network("ext4"));
}
