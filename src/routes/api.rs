use laravel::auth::Authenticate;
use laravel::prelude::*;
use serde_json::json;

use laravel::http::middleware::LimitBody;

use crate::http::guards::ApiTokens;
use crate::http::handlers::{
    api, evidence_key, gateway, worker_claims, worker_job_results, worker_job_seals, worker_jobs,
};
use crate::http::middleware::authenticate_worker;

pub fn routes(route: &mut Router) {
    route.get("/evidence/key", evidence_key::show);

    // Agents reach models only here, with their run's token: never an API token.
    route
        .post("/gateway/{*path}", gateway::forward)
        .middleware(LimitBody::megabytes(32));

    // Workers ask for jobs and answer them here, with their own token, and nowhere else.
    route.middleware(authenticate_worker).group(|route| {
        route.post("/worker/claims", worker_claims::store);
        route.get("/worker/jobs/{worker_job}", worker_jobs::show);
        route.get("/worker/jobs/{worker_job}/seal", worker_job_seals::show);
        route
            .post("/worker/jobs/{worker_job}/result", worker_job_results::store)
            .middleware(LimitBody::megabytes(256));
    });

    // Tokens can submit runs and read them. Nothing else is reachable with a token...
    route.middleware(Authenticate::via::<ApiTokens>()).group(|route| {
        route.post("/runs", api::runs::store);
        route.get("/runs/{agent_run}", api::runs::show);
        route.get("/runs/{agent_run}/evidence", api::runs::evidence);
        route.get("/version", async || {
            Json(json!({ "version": env!("CARGO_PKG_VERSION") }))
        });
    });
}
