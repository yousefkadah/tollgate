pub mod apart;
pub mod artifacts;
pub mod awake;
pub mod diff;
pub mod docker;
pub mod e2b;
pub mod meanwhile;
pub mod postgres;

use std::path::{Path, PathBuf};

use laravel::prelude::*;

use crate::actions::runs;

/// This program as someone types it in the folder it runs from, such as `./tollgate`, or
/// `None` if it is somewhere else.
pub fn program_here() -> Option<PathBuf> {
    let (here, program) = (std::env::current_dir().ok()?, std::env::current_exe().ok()?);
    Some(Path::new(".").join(program.strip_prefix(here).ok()?))
}

/// What someone types to start this program, before the name of a command.
pub fn program() -> String {
    let set = runs::settings().command.clone().filter(|set| !set.trim().is_empty());
    set.unwrap_or_else(|| program_here().map_or("tollgate".into(), |program| program.display().to_string()))
}

/// `name` in plain lowercase words joined by hyphens, for a command line or an image, or
/// `other` if nothing of it is left.
pub fn slug_or(name: &str, other: &str) -> String {
    let slug = name.ascii().slug();
    if slug.is_empty() { other.to_string() } else { slug }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slug_is_plain_whatever_the_name() {
        for (name, slug) in [
            ("Sam's projects", "sams-projects"),
            ("My_App", "my-app"),
            ("Café", "cafe"),
            ("--", "home"),
        ] {
            assert_eq!(slug_or(name, "home"), slug);
        }
        let plain = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        assert!(slug_or("مشاريعي", "home").chars().all(plain));
    }
}
