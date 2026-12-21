pub mod artifacts;
pub mod diff;
pub mod e2b;

use laravel::prelude::*;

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
