use laravel::http::File;
use laravel::prelude::*;

use crate::integrations::own_system;

/// A drawing can hold a script, which would run as Tollgate where someone opens it by itself.
const ONLY_A_PICTURE: &str = "default-src 'none'; style-src 'unsafe-inline'; sandbox";

/// The logo of the system the company built itself, from the file this Tollgate's settings name.
pub async fn show() -> laravel::Result<Response> {
    let logo = own_system::known().and_then(|known| known.logo).or_abort(404)?;
    let picture = File::new(logo).with_headers([
        ("content-security-policy", ONLY_A_PICTURE),
        ("x-content-type-options", "nosniff"),
    ]);
    Ok(picture.into_response())
}
