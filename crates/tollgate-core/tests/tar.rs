//! A whole tree travels as a tar archive to a sandbox that only takes files, and back.
//! What comes back was written by a command the agent may have tampered with, so the
//! reader is tested against what real tar writes and against hostile archives.

mod common;

use std::fs;
use std::io::Write;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::Path;
use std::process::{Command, Stdio};

use common::{TEST_IMAGE, TempDir, docker_ready, write};
use tollgate_core::Error;
use tollgate_core::bundle::Bundle;
use tollgate_core::tree::Manifest;

const LONG_DIR: &str = "a-directory-name-that-goes-on-and-on-well-past-what-one-tar-header-field-can-hold/and-deeper";

/// Files, an executable, an empty file, a symlink with a long target, and paths too
/// long for a tar header's name field, one of them longer than its prefix field too.
fn tree(root: &Path) {
    write(root, "src/lib.rs", "pub fn add(a: i32, b: i32) -> i32 { a + b }\n");
    write(root, "run.sh", "#!/bin/sh\necho hi\n");
    fs::set_permissions(root.join("run.sh"), fs::Permissions::from_mode(0o700)).unwrap();
    write(root, "empty", "");
    write(root, &format!("{LONG_DIR}/file.txt"), "long\n");
    write(root, &format!("{LONG_DIR}/{}/x", "y".repeat(180)), "longer\n");
    symlink(format!("{LONG_DIR}/file.txt"), root.join("link")).unwrap();
}

// Every kind of entry and every long name comes back as the same tree.
#[test]
fn a_tree_round_trips_through_tar() {
    let dir = TempDir::new("tar-round-trip");
    let (from, to) = (dir.path().join("from"), dir.path().join("to"));
    fs::create_dir(&from).unwrap();
    tree(&from);
    let bundle = Bundle::tree(&from).unwrap();

    let archive = bundle.to_tar().unwrap();
    assert_eq!(archive.len() % 512, 0);
    let read = Bundle::from_tar(&archive).unwrap();
    assert_eq!(read, bundle);
    let manifest = read.unpack(&to).unwrap();
    assert_eq!(manifest, Manifest::scan(&from).unwrap());
    assert!(fs::metadata(to.join("run.sh")).unwrap().permissions().mode() & 0o111 != 0);
}

// BusyBox tar extracts what Tollgate writes, and Tollgate reads what BusyBox tar writes
// back, long names, symlinks, modes and a hard link included.
#[test]
fn busybox_tar_reads_ours_and_we_read_its() {
    if !docker_ready() {
        return;
    }
    let dir = TempDir::new("tar-busybox");
    let from = dir.path().join("from");
    fs::create_dir(&from).unwrap();
    tree(&from);
    let archive = Bundle::tree(&from).unwrap().to_tar().unwrap();

    let script = "mkdir /t && tar -xf - -C /t && ln /t/src/lib.rs /t/hard.rs && tar -cf - -C /t .";
    let mut child = Command::new("docker")
        .args(["run", "--rm", "-i", "--network", "none", TEST_IMAGE, "sh", "-c", script])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(&archive).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));

    fs::copy(from.join("src/lib.rs"), from.join("hard.rs")).unwrap();
    let back = Bundle::from_tar(&output.stdout).unwrap();
    assert_eq!(back.tree_hash(), Manifest::scan(&from).unwrap().tree_hash());
}

/// Builds archives by hand, for the shapes real tools write and the ones they never do.
#[derive(Default)]
struct Archive(Vec<u8>);

const POSIX: &[u8; 8] = b"ustar\x0000";
const GNU: &[u8; 8] = b"ustar  \0";

impl Archive {
    fn entry(mut self, name: &[u8], kind: u8, mode: u32, data: &[u8], link: &[u8]) -> Archive {
        self.0.extend(header(name, kind, mode, data.len(), link, POSIX));
        self.data(data)
    }

    fn file(self, name: &str, data: &str) -> Archive {
        self.entry(name.as_bytes(), b'0', 0o644, data.as_bytes(), b"")
    }

    fn gnu(mut self, kind: u8, name: &[u8], data: &[u8]) -> Archive {
        self.0.extend(header(name, kind, 0o644, data.len(), b"", GNU));
        self.data(data)
    }

    fn data(mut self, data: &[u8]) -> Archive {
        self.0.extend_from_slice(data);
        self.0.resize(self.0.len().div_ceil(512) * 512, 0);
        self
    }

    fn end(mut self) -> Vec<u8> {
        self.0.resize(self.0.len() + 1024, 0);
        self.0
    }
}

fn header(name: &[u8], kind: u8, mode: u32, size: usize, link: &[u8], magic: &[u8; 8]) -> Vec<u8> {
    let mut block = vec![0u8; 512];
    block[..name.len()].copy_from_slice(name);
    block[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    block[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    block[148..156].copy_from_slice(b"        ");
    block[156] = kind;
    block[157..157 + link.len()].copy_from_slice(link);
    block[257..265].copy_from_slice(magic);
    let sum: u32 = block.iter().map(|&byte| u32::from(byte)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    block
}

fn pax(records: &[(&str, &str)]) -> Vec<u8> {
    let mut out = String::new();
    for (key, value) in records {
        let rest = key.len() + value.len() + 3;
        let length = (1..)
            .map(|digits| rest + digits)
            .find(|length| length.to_string().len() + rest == *length)
            .unwrap();
        out.push_str(&format!("{length} {key}={value}\n"));
    }
    out.into_bytes()
}

// GNU long-name entries and PAX records carry names past 100 bytes, as GNU tar,
// BusyBox tar and Tollgate itself write them, and a hard link repeats an earlier file.
#[test]
fn long_names_and_hard_links_are_read_as_real_tars_write_them() {
    let long = format!("{LONG_DIR}/{}", "n".repeat(120));
    let target = format!("{LONG_DIR}/{}", "t".repeat(120));
    let archive = Archive::default()
        .entry(b"./", b'5', 0o755, b"", b"")
        .gnu(b'L', b"././@LongLink", format!("./{long}\0").as_bytes())
        .entry(b"./trimmed", b'0', 0o755, b"gnu\n", b"")
        .entry(
            b"././@PaxHeader",
            b'x',
            0o644,
            &pax(&[("mtime", "1.5"), ("path", "pax/file")]),
            b"",
        )
        .entry(b"ignored", b'0', 0o644, b"pax\n", b"")
        .entry(b"././@PaxHeader", b'x', 0o644, &pax(&[("linkpath", &target)]), b"")
        .entry(b"pax/link", b'2', 0o777, b"", b"short")
        .entry(b"./again", b'1', 0o644, b"", b"pax/file")
        .end();
    let bundle = Bundle::from_tar(&archive).unwrap();

    let dir = TempDir::new("tar-long-names");
    let to = dir.path().join("to");
    let manifest = bundle.unpack(&to).unwrap();
    let paths: Vec<&str> = manifest.iter().map(|(path, _)| path).collect();
    assert_eq!(paths, [long.as_str(), "again", "pax/file", "pax/link"]);
    assert_eq!(fs::read_to_string(to.join(&long)).unwrap(), "gnu\n");
    assert!(fs::metadata(to.join(&long)).unwrap().permissions().mode() & 0o111 != 0);
    assert_eq!(fs::read_to_string(to.join("again")).unwrap(), "pax\n");
    assert_eq!(fs::read_link(to.join("pax/link")).unwrap().to_str().unwrap(), target);
}

fn refused(archive: Vec<u8>) -> Error {
    Bundle::from_tar(&archive).expect_err("a hostile archive is refused")
}

fn is_archive_error(error: &Error) -> bool {
    matches!(error, Error::InvalidArchive { .. })
}

fn is_path_error(error: &Error) -> bool {
    matches!(error, Error::InvalidPath { .. })
}

// Paths outside the tree, names used twice, special files, paths through a symlink and
// damaged or padded archives are all refused, whoever wrote them.
#[test]
fn hostile_archives_are_refused() {
    let file = || Archive::default().file("ok.txt", "ok\n");
    for name in ["/etc/passwd", "../outside", "a/../../b", "a//b", "a\\b"] {
        let error = refused(file().file(name, "x").end());
        assert!(is_path_error(&error), "{name}: {error}");
    }
    for kind in *b"346S" {
        let error = refused(file().entry(b"special", kind, 0o644, b"", b"").end());
        assert!(
            matches!(&error, Error::InvalidPath { path, .. } if path == "special"),
            "{error}"
        );
    }
    let cases: Vec<(&str, Vec<u8>)> = vec![
        ("a name twice", file().file("ok.txt", "again\n").end()),
        (
            "a file and a directory at once",
            file().entry(b"ok.txt/", b'5', 0o755, b"", b"").end(),
        ),
        (
            "a path through a symlink",
            Archive::default()
                .entry(b"out", b'2', 0o777, b"", b"/tmp")
                .file("out/x", "x")
                .end(),
        ),
        ("a path through a file", file().file("ok.txt/inner", "x").end()),
        (
            "a file over a directory's paths",
            Archive::default().file("dir/x", "x").file("dir", "y").end(),
        ),
        (
            "a hard link to nothing read",
            file().entry(b"hard", b'1', 0o644, b"", b"missing").end(),
        ),
        (
            "a hard link to a symlink",
            Archive::default()
                .entry(b"s", b'2', 0o777, b"", b"ok.txt")
                .entry(b"h", b'1', 0o644, b"", b"s")
                .end(),
        ),
        (
            "an empty symlink target",
            file().entry(b"s", b'2', 0o777, b"", b"").end(),
        ),
        (
            "a name that isn't UTF-8",
            file().entry(b"bad\xff", b'0', 0o644, b"", b"").end(),
        ),
        ("a root that isn't a directory", file().file("./", "x").end()),
        (
            "a long name with no entry",
            file().gnu(b'L', b"././@LongLink", b"name\0").end(),
        ),
        (
            "a malformed PAX record",
            file()
                .entry(b"././@PaxHeader", b'x', 0o644, b"99 path=x\n", b"")
                .file("y", "y")
                .end(),
        ),
        ("no end marker", file().0),
        ("data cut short", {
            let mut bytes = file().end();
            bytes.truncate(600);
            bytes
        }),
        ("bytes after the end marker", {
            let mut bytes = file().end();
            bytes.push(1);
            bytes
        }),
    ];
    for (case, archive) in cases {
        let error = refused(archive);
        assert!(is_archive_error(&error) || is_path_error(&error), "{case}: {error}");
    }

    let mut checksum = file().end();
    checksum[0] = b'X';
    assert!(is_archive_error(&refused(checksum)));
    let mut magic = file().end();
    magic[257..265].copy_from_slice(b"notustar");
    assert!(is_archive_error(&refused(magic)));
    let mut size = file().end();
    size[124..136].copy_from_slice(b"77777777777\0");
    let sum: u32 = size[..512]
        .iter()
        .enumerate()
        .map(|(at, &byte)| if (148..156).contains(&at) { 32 } else { u32::from(byte) })
        .sum();
    size[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    assert!(is_archive_error(&refused(size)), "a size past the archive's end");
}

// Only a whole tree can go into an archive: a bundle of changes says nothing about the
// files it leaves alone.
#[test]
fn only_a_whole_tree_is_archived() {
    let dir = TempDir::new("tar-changes");
    let root = dir.path().join("root");
    fs::create_dir(&root).unwrap();
    write(&root, "a.txt", "a\n");
    let base = Manifest::scan(&root).unwrap();
    fs::remove_file(root.join("a.txt")).unwrap();
    let changes = Bundle::changes(&base, &root).unwrap();
    assert!(is_archive_error(&changes.to_tar().unwrap_err()));
}
