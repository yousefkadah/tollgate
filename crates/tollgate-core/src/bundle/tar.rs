//! Tar, for carrying a whole tree to and from a sandbox that only takes files, such as a
//! hosted one.
//!
//! The writer makes POSIX ustar archives that GNU tar and BusyBox tar both extract, with
//! PAX records for names too long for a header. The reader takes what those tools write
//! when they archive a directory, and nothing it can't check: every header's checksum is
//! verified, paths must be clean and relative, names are never used twice, and a hard
//! link may only repeat a file read before it. Sockets, devices and FIFOs are refused as
//! the manifest scan refuses them, and the archive must end with its end marker followed
//! by nothing but zeros. What it reads becomes a tree [`Bundle`], written like any other:
//! never through a symlink, and only if it gives the tree it promises.

use std::collections::{BTreeMap, BTreeSet};

use super::{Bundle, Content, MAX_PATH};
use crate::glob::normalize_path;
use crate::hash::sha256;
use crate::tree::{Entry, EntryKind, Manifest};
use crate::{Error, Result};

const BLOCK: usize = 512;
/// The largest size a header's 11 octal digits can hold. Bigger files carry a PAX size.
const OCTAL_SIZE_LIMIT: u64 = 0o77_777_777_777;

impl Bundle {
    /// The tree the bundle holds, as a tar archive. Only a whole tree can be archived: a
    /// bundle that deletes anything is refused.
    pub fn to_tar(&self) -> Result<Vec<u8>> {
        let mut out = Vec::new();
        let mut directories = BTreeSet::new();
        for (path, content) in &self.entries {
            let Some(content) = content else {
                return Err(Error::InvalidArchive {
                    reason: "only a whole tree can be archived, not changes that delete files",
                });
            };
            let parts: Vec<&str> = path.split('/').collect();
            for end in 1..parts.len() {
                let parent = parts[..end].join("/");
                if directories.insert(parent.clone()) {
                    write_entry(&mut out, &format!("{parent}/"), b'5', 0o755, &[], "");
                }
            }
            match content {
                Content::File { bytes, executable } => {
                    let mode = if *executable { 0o755 } else { 0o644 };
                    write_entry(&mut out, path, b'0', mode, bytes, "");
                }
                Content::Symlink { target } => write_entry(&mut out, path, b'2', 0o777, &[], target),
            }
        }
        out.resize(out.len() + 2 * BLOCK, 0);
        Ok(out)
    }

    /// Reads a tar archive of a whole tree, as `tar -cf - -C <dir> .` writes it, refusing
    /// anything that isn't exactly one well-formed archive of files, directories and
    /// symlinks.
    pub fn from_tar(bytes: &[u8]) -> Result<Bundle> {
        let mut reader = TarReader {
            bytes,
            at: 0,
            files: BTreeMap::new(),
            directories: BTreeSet::new(),
        };
        reader.read()?;
        let mut manifest = Manifest::new();
        for (path, content) in &reader.files {
            let (kind, data) = match content {
                Content::File { bytes, executable } => (
                    EntryKind::File {
                        executable: *executable,
                    },
                    bytes.as_slice(),
                ),
                Content::Symlink { target } => (EntryKind::Symlink, target.as_bytes()),
            };
            manifest.insert(
                path,
                Entry {
                    kind,
                    digest: sha256(data),
                    size: data.len() as u64,
                },
            )?;
        }
        Ok(Bundle {
            tree: manifest.tree_hash(),
            entries: reader
                .files
                .into_iter()
                .map(|(path, content)| (path, Some(content)))
                .collect(),
        })
    }
}

fn write_entry(out: &mut Vec<u8>, path: &str, kind: u8, mode: u32, data: &[u8], link: &str) {
    let size = data.len() as u64;
    let mut records = String::new();
    if path.len() > 100 {
        records.push_str(&pax_record("path", path));
    }
    if link.len() > 100 {
        records.push_str(&pax_record("linkpath", link));
    }
    if size > OCTAL_SIZE_LIMIT {
        records.push_str(&pax_record("size", &size.to_string()));
    }
    if !records.is_empty() {
        out.extend_from_slice(&header(b"././@PaxHeader", b'x', 0o644, records.len() as u64, b""));
        push_padded(out, records.as_bytes());
    }
    out.extend_from_slice(&header(
        truncated(path.as_bytes()),
        kind,
        mode,
        size.min(OCTAL_SIZE_LIMIT),
        truncated(link.as_bytes()),
    ));
    push_padded(out, data);
}

fn truncated(name: &[u8]) -> &[u8] {
    &name[..name.len().min(100)]
}

/// One PAX record: its own length in decimal, a space, `key=value` and a newline.
fn pax_record(key: &str, value: &str) -> String {
    let rest = key.len() + value.len() + 3;
    let mut length = rest + 1;
    while length != rest + length.to_string().len() {
        length = rest + length.to_string().len();
    }
    format!("{length} {key}={value}\n")
}

fn header(name: &[u8], kind: u8, mode: u32, size: u64, link: &[u8]) -> [u8; BLOCK] {
    let mut block = [0u8; BLOCK];
    block[..name.len()].copy_from_slice(name);
    block[100..108].copy_from_slice(format!("{mode:07o}\0").as_bytes());
    block[108..116].copy_from_slice(b"0000000\0");
    block[116..124].copy_from_slice(b"0000000\0");
    block[124..136].copy_from_slice(format!("{size:011o}\0").as_bytes());
    block[136..148].copy_from_slice(b"00000000000\0");
    block[148..156].copy_from_slice(b"        ");
    block[156] = kind;
    block[157..157 + link.len()].copy_from_slice(link);
    block[257..263].copy_from_slice(b"ustar\0");
    block[263..265].copy_from_slice(b"00");
    let sum: u32 = block.iter().map(|&byte| u32::from(byte)).sum();
    block[148..156].copy_from_slice(format!("{sum:06o}\0 ").as_bytes());
    block
}

fn push_padded(out: &mut Vec<u8>, data: &[u8]) {
    out.extend_from_slice(data);
    out.resize(out.len().div_ceil(BLOCK) * BLOCK, 0);
}

fn malformed(reason: &'static str) -> Error {
    Error::InvalidArchive { reason }
}

/// Long names and sizes that the next entry takes from a GNU or PAX header before it.
#[derive(Default)]
struct Pending {
    path: Option<Vec<u8>>,
    link: Option<Vec<u8>>,
    size: Option<u64>,
}

impl Pending {
    fn is_empty(&self) -> bool {
        self.path.is_none() && self.link.is_none() && self.size.is_none()
    }
}

struct TarReader<'a> {
    bytes: &'a [u8],
    at: usize,
    files: BTreeMap<String, Content>,
    directories: BTreeSet<String>,
}

impl TarReader<'_> {
    fn read(&mut self) -> Result<()> {
        let mut pending = Pending::default();
        loop {
            let Some(block) = self.bytes.get(self.at..self.at + BLOCK) else {
                return Err(malformed("it ends before its end marker"));
            };
            if block.iter().all(|&byte| byte == 0) {
                if !pending.is_empty() {
                    return Err(malformed("a long name or PAX header has no entry after it"));
                }
                if self.bytes[self.at..].iter().any(|&byte| byte != 0) {
                    return Err(malformed("bytes follow its end marker"));
                }
                return Ok(());
            }
            check_header(block)?;
            let kind = block[156];
            let size = match pending.size.take() {
                Some(size) => size,
                None => number(&block[124..136])?,
            };
            let start = self.at + BLOCK;
            let data = usize::try_from(size)
                .ok()
                .and_then(|size| Some(size).zip(size.checked_next_multiple_of(BLOCK)))
                .filter(|(_, padded)| start.checked_add(*padded).is_some_and(|end| end <= self.bytes.len()))
                .map(|(size, _)| &self.bytes[start..start + size])
                .ok_or_else(|| malformed("an entry runs past the end of the archive"))?;
            self.at = start + data.len().next_multiple_of(BLOCK);

            match kind {
                b'x' => read_pax(data, &mut pending)?,
                b'g' => {}
                b'L' => pending.path = Some(until_nul(data).to_vec()),
                b'K' => pending.link = Some(until_nul(data).to_vec()),
                _ => {
                    let name = match pending.path.take() {
                        Some(name) => name,
                        None => header_name(block),
                    };
                    let link = match pending.link.take() {
                        Some(link) => link,
                        None => until_nul(&block[157..257]).to_vec(),
                    };
                    let mode = number(&block[100..108])?;
                    self.entry(kind, &name, &link, mode, data)?;
                }
            }
        }
    }

    fn entry(&mut self, kind: u8, name: &[u8], link: &[u8], mode: u64, data: &[u8]) -> Result<()> {
        let Some(path) = clean(name)? else {
            return match kind {
                b'5' => Ok(()),
                _ => Err(malformed("the archive's root is not a directory")),
            };
        };
        let content = match kind {
            b'0' | b'\0' | b'7' => Content::File {
                bytes: data.to_vec(),
                executable: mode & 0o111 != 0,
            },
            b'5' => {
                self.claim(&path, true)?;
                self.directories.insert(path);
                return Ok(());
            }
            b'2' => {
                let target =
                    String::from_utf8(link.to_vec()).map_err(|_| malformed("a symlink target is not UTF-8"))?;
                if target.is_empty() || target.len() > MAX_PATH {
                    return Err(malformed("a symlink target is empty or too long"));
                }
                Content::Symlink { target }
            }
            b'1' => {
                let target = clean(link)?.ok_or_else(|| malformed("a hard link points at the archive's root"))?;
                match self.files.get(&target) {
                    Some(file @ Content::File { .. }) => file.clone(),
                    _ => return Err(malformed("a hard link points at no file read before it")),
                }
            }
            _ => {
                return Err(Error::InvalidPath {
                    path,
                    reason: "special files (sockets, devices, FIFOs) are not allowed",
                });
            }
        };
        self.claim(&path, false)?;
        self.files.insert(path, content);
        Ok(())
    }

    /// Refuses a path already used, or one that can't sit in a tree with the others: a
    /// path inside a file or symlink, or a file where a directory holds paths.
    fn claim(&self, path: &str, directory: bool) -> Result<()> {
        if self.files.contains_key(path) || self.directories.contains(path) {
            return Err(malformed("it names a path twice"));
        }
        let mut ancestor = path;
        while let Some((parent, _)) = ancestor.rsplit_once('/') {
            if self.files.contains_key(parent) {
                return Err(malformed("a path lies inside a file or symlink"));
            }
            ancestor = parent;
        }
        if !directory {
            // Paths inside `path/` sort together from `path/`, so the first one there tells.
            let inside = format!("{path}/");
            let starts_inside = |next: Option<&String>| next.is_some_and(|other| other.starts_with(&inside));
            if starts_inside(self.files.range(inside.clone()..).next().map(|(other, _)| other))
                || starts_inside(self.directories.range(inside.clone()..).next())
            {
                return Err(malformed("a file sits where a directory holds paths"));
            }
        }
        Ok(())
    }
}

fn check_header(block: &[u8]) -> Result<()> {
    let posix = &block[257..263] == b"ustar\0";
    let gnu = &block[257..265] == b"ustar  \0";
    if !posix && !gnu {
        return Err(malformed("a header is not a ustar header"));
    }
    let recorded = number(&block[148..156])?;
    let sum: u64 = block
        .iter()
        .enumerate()
        .map(|(at, &byte)| if (148..156).contains(&at) { 32 } else { u64::from(byte) })
        .sum();
    if recorded != sum {
        return Err(malformed("a header's checksum is wrong"));
    }
    Ok(())
}

/// The name in a header, with its POSIX prefix. GNU headers keep other fields there.
fn header_name(block: &[u8]) -> Vec<u8> {
    let name = until_nul(&block[..100]);
    let prefix = until_nul(&block[345..500]);
    if &block[257..263] != b"ustar\0" || prefix.is_empty() {
        return name.to_vec();
    }
    [prefix, b"/", name].concat()
}

/// A path from the archive, relative to the archived directory, or `None` for the
/// directory itself.
fn clean(name: &[u8]) -> Result<Option<String>> {
    if name.len() > MAX_PATH {
        return Err(malformed("a path is too long"));
    }
    let name = std::str::from_utf8(name).map_err(|_| malformed("a path is not UTF-8"))?;
    let mut path = name;
    while let Some(rest) = path.strip_prefix("./") {
        path = rest;
    }
    let path = path.strip_suffix('/').unwrap_or(path);
    if path.is_empty() || path == "." {
        return Ok(None);
    }
    if normalize_path(path)? != path {
        return Err(Error::InvalidPath {
            path: path.to_string(),
            reason: "an archive's paths must be clean and relative",
        });
    }
    Ok(Some(path.to_string()))
}

fn until_nul(field: &[u8]) -> &[u8] {
    field
        .iter()
        .position(|&byte| byte == 0)
        .map_or(field, |end| &field[..end])
}

/// A header number: octal digits, padded with spaces or NULs, or GNU's base-256 form
/// for sizes too big for octal.
fn number(field: &[u8]) -> Result<u64> {
    if field.first().is_some_and(|&byte| byte & 0x80 != 0) {
        if field[0] != 0x80 {
            return Err(malformed("a header holds a negative number"));
        }
        return field[1..].iter().try_fold(0u64, |value, &byte| {
            value
                .checked_mul(256)
                .and_then(|value| value.checked_add(u64::from(byte)))
                .ok_or_else(|| malformed("a header number is too large"))
        });
    }
    let text = until_nul(field);
    let digits = std::str::from_utf8(text)
        .map_err(|_| malformed("a header number is not octal"))?
        .trim_matches(' ');
    if digits.is_empty() {
        return Ok(0);
    }
    if !digits.bytes().all(|byte| (b'0'..=b'7').contains(&byte)) {
        return Err(malformed("a header number is not octal"));
    }
    u64::from_str_radix(digits, 8).map_err(|_| malformed("a header number is too large"))
}

/// PAX records: each is its own length in decimal, a space, `key=value` and a newline.
/// Only the path, link target and size matter here; times and owners are ignored.
fn read_pax(mut data: &[u8], pending: &mut Pending) -> Result<()> {
    let bad = || malformed("a PAX header is malformed");
    while !data.is_empty() {
        let space = data.iter().position(|&byte| byte == b' ').ok_or_else(bad)?;
        let length: usize = std::str::from_utf8(&data[..space])
            .ok()
            .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok())
            .ok_or_else(bad)?;
        if length <= space + 1 || length > data.len() || data[length - 1] != b'\n' {
            return Err(bad());
        }
        let record = &data[space + 1..length - 1];
        let equals = record.iter().position(|&byte| byte == b'=').ok_or_else(bad)?;
        let (key, value) = (&record[..equals], &record[equals + 1..]);
        match key {
            b"path" => pending.path = Some(value.to_vec()),
            b"linkpath" => pending.link = Some(value.to_vec()),
            b"size" => {
                let size = std::str::from_utf8(value)
                    .ok()
                    .filter(|digits| !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()))
                    .and_then(|digits| digits.parse().ok())
                    .ok_or_else(bad)?;
                pending.size = Some(size);
            }
            _ => {}
        }
        data = &data[length..];
    }
    Ok(())
}
