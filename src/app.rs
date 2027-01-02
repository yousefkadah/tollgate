use std::io::Write as _;

use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::process::{OutputKind, Process};
use laravel::{Application, cache, inertia, model, task};
use tollgate_core::sandbox::GATEWAY_HOST;

use crate::actions::{marked_tickets, restorations, wishes};
use crate::config::sso::Sso;
use crate::config::tollgate::{Tollgate, host_of};
use crate::http::middleware::HandleInertiaRequests;
use crate::models::User;
use crate::routes;
use crate::sso::{OpenIdConnect, PROVIDER};

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        // Agents call the model gateway and are not trusted to choose trace IDs.
        .with_logging(|logging, _| {
            logging.continue_incoming_traces(false);
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_services(|app| {
            app.social()
                .extend(PROVIDER, |config| OpenIdConnect::new(config.section::<Sso>()));
        })
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_routing(|routing, _| {
            routing
                .web(routes::web::routes)
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        // A tick rather than a scheduled command, so it works wherever `serve` runs, with
        // no scheduler beside it.
        .with_ticks(|ticks, _| {
            ticks
                .every(60.seconds(), start_marked_tickets)
                .name("marked-tickets")
                .when(|host| host.is_server());
            ticks
                .every(60.seconds(), go_on_with_wishes)
                .name("wishes")
                .when(|host| host.is_server());
            ticks
                .every(10.seconds(), run_timed_jobs)
                .name("timed-jobs")
                .when(|host| host.is_server());
        })
        .with_middleware(|middleware, config| {
            // In production only the host in `APP_URL` is answered. Agents ask the model gateway
            // by the name it has on their own network, which the relay passes on as it is.
            let host = host_of(&config.app.url);
            let tollgate = config.section::<Tollgate>();
            let mut hosts = tollgate.other_hosts();
            if host == "localhost" {
                // Where services that refuse `localhost` send people back to.
                hosts.push("127.0.0.1".to_string());
            }
            hosts.extend([format!("*.{host}"), host, GATEWAY_HOST.to_string()]);
            middleware.trust_hosts(hosts);
            let proxies = tollgate.trusted_proxies();
            if !proxies.is_empty() {
                middleware.trust_proxies(proxies);
            }
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

async fn start_marked_tickets() -> laravel::Result<()> {
    if !restorations::acts().await? {
        return Ok(());
    }
    let checked = marked_tickets::check_all().await?;
    for failure in &checked.failed {
        tracing::warn!(%failure, "marked tickets could not be read");
    }
    Ok(())
}

/// Starts the tasks of wishes whose turn it is. What they start goes on in this process for as
/// long as it takes, which the process of a scheduled command wouldn't wait for.
async fn go_on_with_wishes() -> laravel::Result<()> {
    if !restorations::acts().await? {
        return Ok(());
    }
    wishes::go_on_with_all().await.map(drop)
}

/// Starts the scheduler once at the start of each minute, as `schedule:work` would, so a
/// Tollgate that runs only `serve` still checks merges, audits deliveries, reads production
/// signals and exports its journal. What the jobs log goes where `serve` writes its own, and
/// they say nothing while they succeed.
async fn run_timed_jobs() -> laravel::Result<()> {
    let minute = laravel::now().timestamp().as_second().div_euclid(60);
    if !cache::add(&format!("tollgate:timed-jobs:{minute}"), true, 2.minutes()).await? {
        return Ok(());
    }
    let run = Process::new([
        std::env::current_exe()?.into_os_string(),
        "schedule:run".into(),
        "--no-interaction".into(),
        "--silent-when-idle".into(),
        "--quiet".into(),
    ])
    .forever()
    .quietly()
    .on_output(|output| {
        let _ = match output.kind() {
            OutputKind::Stdout => std::io::stdout().write_all(output.bytes()),
            OutputKind::Stderr => std::io::stderr().write_all(output.bytes()),
        };
    })
    .start()?;
    task::background(async move {
        let ended = run.wait().await?;
        if !ended.successful() {
            tracing::warn!(exit_code = ?ended.exit_code(), "a timed job failed; its error is logged above");
        }
        Ok(())
    })?;
    Ok(())
}

pub fn create() -> Application {
    configure().create()
}
