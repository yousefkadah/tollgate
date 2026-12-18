use laravel::auth::Authenticate;
use laravel::prelude::*;
use serde_json::json;

use laravel::http::middleware::LimitBody;

use crate::http::guards::ApiTokens;
use crate::http::handlers::{api, evidence_key, gateway};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));
    route.get("/evidence/key", evidence_key::show);

    // Agents reach models only here, with their run's token: never an API token.
    route
        .post("/gateway/{*path}", gateway::forward)
        .middleware(LimitBody::megabytes(32));

    // Tokens can submit runs and read them. Nothing else is reachable with a token...
    route.middleware(Authenticate::via::<ApiTokens>()).group(|route| {
        route.post("/runs", api::runs::store);
        route.get("/runs/{agent_run}", api::runs::show);
        route.get("/runs/{agent_run}/evidence", api::runs::evidence);
    });
}
