//! Calls to a model provider, made by the gateway and the setup helper.

use laravel::http::client::{self, PendingRequest};

use crate::integrations::no_redirects;
use crate::models::ModelProvider;

/// A call to `provider` at `address`, carrying `key` as that provider's clients send it.
/// The key goes to that address only: a redirect is an answer, never followed.
pub fn request(provider: ModelProvider, address: &str, key: &str) -> PendingRequest {
    let request = client::base_url(address)
        .configure_transport(no_redirects)
        .header("content-type", "application/json");
    match provider {
        ModelProvider::Anthropic => request.header("x-api-key", key),
        ModelProvider::Openai => request.token(key),
        ModelProvider::Google => request.header("x-goog-api-key", key),
    }
}
