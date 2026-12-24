use aws_lc_rs::rand::{SecureRandom, SystemRandom};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::console::{Console, command};

use crate::actions::evidence::SigningKey;
use crate::config::tollgate::host_of;

/// Print the settings of a server for `deploy/compose.yaml`, with new keys: put them into a
/// file called .env beside it. Nothing is stored here.
#[command("tollgate:server-settings")]
pub async fn server_settings(
    /// The domain people open it at, such as tollgate.example.com.
    domain: String,
    /// The server's address on your own network, where workers reach it.
    #[arg(long)]
    private_address: Option<String>,
    console: &mut Console,
) -> laravel::Result<u8> {
    let domain = domain.trim().to_lowercase();
    if !is_domain(&domain) {
        console.error(format!(
            "`{domain}` isn't a domain. Name one that leads to this server, such as tollgate.example.com."
        ));
        return Ok(2);
    }
    let private = private_address.unwrap_or_default();
    let private = private.trim();
    if !private.is_empty() && !private.parse().is_ok_and(is_private) {
        console.error(format!(
            "`{private}` isn't an address on a network of your own, such as 10.0.0.5. Agents' traffic goes there \
             without https, so it can't be one the whole internet reaches."
        ));
        return Ok(2);
    }
    console.line(format!(
        "# Tollgate on https://{domain}. Keep this file secret, and a copy of it away from this server: a backup"
    ));
    console.line("# can't be opened without APP_KEY. Making it again makes new keys.");
    console.line(format!("TOLLGATE_VERSION={}", env!("CARGO_PKG_VERSION")));
    console.line(format!("TOLLGATE_DOMAIN={domain}"));
    console.line(format!("APP_URL=https://{domain}"));
    console.line(format!("APP_KEY=base64:{}", STANDARD.encode(random::<32>()?)));
    console.line(format!("TOLLGATE_EVIDENCE_KEY={}", SigningKey::generate()?));
    let password: String = random::<24>()?.iter().map(|byte| format!("{byte:02x}")).collect();
    console.line(format!("POSTGRES_PASSWORD={password}"));
    if private.is_empty() {
        console.line("# Where workers on your own network reach this server, once there are any:");
        console.line("# TOLLGATE_PRIVATE_ADDRESS=10.0.0.5");
        console.line("# TOLLGATE_HOSTS=10.0.0.5");
    } else {
        console.line("# Where workers on your own network reach this server.");
        console.line(format!("TOLLGATE_PRIVATE_ADDRESS={private}"));
        console.line(format!("TOLLGATE_HOSTS={private}"));
    }
    console.line("# The keys of the models agents may use, and anything else .env.example names.");
    console.line("# ANTHROPIC_API_KEY=");
    Ok(0)
}

/// Whether `name` is a plain domain, which a certificate can be made for. It goes into the web
/// server's settings as it is.
fn is_domain(name: &str) -> bool {
    let label = |label: &str| {
        !label.is_empty()
            && label.len() <= 63
            && !label.starts_with('-')
            && !label.ends_with('-')
            && label.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
    };
    name.contains('.')
        && name.len() <= 253
        && host_of(name) == name
        && name.split('.').all(label)
        && name.parse::<std::net::IpAddr>().is_err()
}

fn is_private(address: std::net::Ipv4Addr) -> bool {
    // 100.64.0.0/10 is what Tailscale and other private networks hand out.
    let shared = address.octets()[0] == 100 && (64..128).contains(&address.octets()[1]);
    address.is_private() || address.is_loopback() || shared
}

fn random<const N: usize>() -> laravel::Result<[u8; N]> {
    let mut bytes = [0; N];
    SystemRandom::new()
        .fill(&mut bytes)
        .map_err(|_| laravel::Error::msg("The system gave no random bytes."))?;
    Ok(bytes)
}
