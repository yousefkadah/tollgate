use laravel::prelude::*;

use crate::integrations::sign_in::{CALLBACK, PASSED_ON};

/// Where services send people back to that refuse `localhost`. A browser keeps another session
/// for `127.0.0.1`, so whoever uses Tollgate at `localhost` is passed on there with the answer
/// as it is: it is the same server, and worth nothing to anyone but the person who asked for it.
pub async fn show(request: Request) -> laravel::Result<Redirect> {
    if request.host() != "127.0.0.1" {
        return Err(laravel::abort(404));
    }
    let address = request.full_url();
    Ok(Redirect::to(
        address
            .replacen("//127.0.0.1", "//localhost", 1)
            .replacen(PASSED_ON, CALLBACK, 1),
    ))
}
