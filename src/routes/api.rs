use laravel::auth::Authenticate;
use laravel::prelude::*;
use serde_json::json;

use crate::http::guards::ApiTokens;
use crate::http::handlers::api;

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    // Tokens can submit runs and read them. Nothing else is reachable with a token...
    route.middleware(Authenticate::via::<ApiTokens>()).group(|route| {
        route.post("/runs", api::runs::store);
        route.get("/runs/{agent_run}", api::runs::show);
    });
}
