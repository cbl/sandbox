//! Which filesystem a folder is on, from `/proc/self/mountinfo`. Rootless
//! Docker cannot write to a network filesystem it does not own the mapping
//! of: the server checks the real user, not the container's.

use std::path::Path;

/// Filesystems whose server, not the kernel, decides who may write.
const NETWORK: [&str; 10] = [
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "gpfs",
    "lustre",
    "ceph",
    "glusterfs",
    "beegfs",
    "fuse.sshfs",
];

/// The type of the filesystem `path` is on, such as `ext4` or `nfs4`, when
/// the system says.
#[must_use]
pub fn filesystem(path: &Path) -> Option<String> {
    let table = std::fs::read_to_string("/proc/self/mountinfo").ok()?;
    filesystem_in(&table, path)
}

/// Whether `kind` is a network filesystem.
#[must_use]
pub fn is_network(kind: &str) -> bool {
    NETWORK.contains(&kind)
}

/// From a mountinfo table: the type of the deepest mount holding `path`.
#[must_use]
pub fn filesystem_in(table: &str, path: &Path) -> Option<String> {
    let mut best: Option<(usize, String)> = None;
    for line in table.lines() {
        let Some((head, tail)) = line.split_once(" - ") else {
            continue;
        };
        let Some(point) = head.split(' ').nth(4) else {
            continue;
        };
        let Some(kind) = tail.split(' ').next() else {
            continue;
        };
        // Spaces and the like are written as octal escapes.
        let point = point.replace("\\040", " ").replace("\\011", "\t");
        let deeper = best.as_ref().is_none_or(|(len, _)| point.len() >= *len);
        if path.starts_with(&point) && deeper {
            best = Some((point.len(), kind.to_owned()));
        }
    }
    best.map(|(_, kind)| kind)
}
