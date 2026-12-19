//! E2B's sandboxes, reached through this application's HTTP client. The trust core
//! decides everything about a run there; this only carries its requests.

use std::net::{IpAddr, ToSocketAddrs};
use std::sync::Arc;

use laravel::http::client::{self, Attachment};
use laravel::stream::TryStreamExt;
use laravel::time::ToSpan;
use tokio::runtime::Handle;
use tollgate_core::sandbox::e2b::{Body, Method, Reply, Request, Transport};
use tollgate_core::sandbox::{E2bSandbox, Image, Network, Secret};

use crate::config::tollgate::Tollgate;

/// The E2B driver as the settings describe it.
pub fn sandbox(settings: &Tollgate) -> laravel::Result<E2bSandbox> {
    let key = settings
        .e2b_api_key
        .as_ref()
        .map(|key| key.expose().trim().to_string())
        .filter(|key| !key.is_empty())
        .ok_or_else(|| laravel::Error::msg("TOLLGATE_SANDBOX=e2b needs TOLLGATE_E2B_API_KEY"))?;
    let transport = Arc::new(HttpTransport {
        runtime: Handle::current(),
    });
    let mut sandbox = E2bSandbox::new(transport, Secret::new(key), settings.e2b_domain.trim())?
        .with_user(settings.e2b_user.trim())?;
    let pairs = settings.e2b_templates.as_deref().unwrap_or_default();
    let mut named = 0;
    for pair in pairs.split(',').map(str::trim).filter(|pair| !pair.is_empty()) {
        let (image, template) = pair
            .rsplit_once('=')
            .ok_or_else(|| laravel::Error::msg(format!("TOLLGATE_E2B_TEMPLATES: {pair:?} is not image=template")))?;
        sandbox = sandbox.with_template(&Image::pinned(image.trim())?, template.trim())?;
        named += 1;
    }
    if named == 0 {
        return Err(laravel::Error::msg(
            "TOLLGATE_SANDBOX=e2b needs TOLLGATE_E2B_TEMPLATES: the E2B template built from each image",
        ));
    }
    Ok(sandbox)
}

/// Where an agent in E2B reaches the gateway: the control plane's public address.
pub fn gateway_url(settings: &Tollgate) -> Option<String> {
    settings
        .e2b_gateway_url
        .as_deref()
        .map(|url| url.trim().trim_end_matches('/'))
        .filter(|url| !url.is_empty())
        .map(|url| format!("{url}/api/gateway"))
}

/// The network that lets an agent in E2B reach the gateway at `url` and nothing else:
/// the gateway's IPv4 addresses, resolved now.
pub fn gateway_network(url: &str) -> laravel::Result<Network> {
    let refuse = || laravel::Error::msg("TOLLGATE_E2B_GATEWAY_URL must be the control plane's public https:// address");
    let rest = url.strip_prefix("https://").ok_or_else(refuse)?;
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(refuse());
    }
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) => (host, port.parse::<u16>().map_err(|_| refuse())?),
        None => (authority, 443),
    };
    let addresses: Vec<IpAddr> = (host, port)
        .to_socket_addrs()
        .map_err(|error| laravel::Error::msg(format!("The gateway's host {host} doesn't resolve: {error}")))?
        .map(|address| address.ip())
        .filter(IpAddr::is_ipv4)
        .collect();
    if addresses.is_empty() {
        return Err(laravel::Error::msg(format!(
            "The gateway's host {host} has no IPv4 address"
        )));
    }
    Ok(Network::Gateway {
        host: host.to_ascii_lowercase(),
        addresses,
    })
}

/// Sends the core's requests with the shared HTTP client. Runs only on blocking
/// threads, as every sandbox run does, and waits there for the runtime.
struct HttpTransport {
    runtime: Handle,
}

impl Transport for HttpTransport {
    fn send(&self, request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
        self.runtime.block_on(send(request, reply))
    }
}

async fn send(request: &Request, reply: &mut dyn Reply) -> tollgate_core::Result<()> {
    let mut pending = match request.method {
        Method::Get => client::get(&request.url),
        Method::Post => client::post(&request.url),
        Method::Delete => client::delete(&request.url),
    };
    for (name, value) in &request.headers {
        pending = pending.header(name, value.expose());
    }
    pending = match &request.body {
        Body::Empty => pending,
        Body::Json(text) => pending.body(text.clone(), "application/json"),
        Body::Connect(bytes) => pending.body(bytes.clone(), "application/connect+json"),
        Body::File(bytes) => pending.attach("file", Attachment::from_data(bytes.clone(), "file")),
    };
    let seconds = i64::try_from(request.timeout.as_secs().max(1)).unwrap_or(i64::MAX);
    let response = pending.timeout(seconds.seconds()).stream().await.map_err(unsent)?;
    reply.status(response.status().as_u16())?;
    let mut chunks = response.chunks();
    while let Some(chunk) = chunks.try_next().await.map_err(unsent)? {
        reply.chunk(&chunk)?;
    }
    Ok(())
}

fn unsent(error: impl std::fmt::Display) -> tollgate_core::Error {
    tollgate_core::Error::Command {
        command: "e2b: send a request".into(),
        message: error.to_string(),
    }
}
