use laravel::foundation::ApplicationBuilder;
use laravel::prelude::*;
use laravel::{Application, inertia, model};

use crate::actions::marked_tickets;
use crate::config::sso::Sso;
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
        })
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

async fn start_marked_tickets() -> laravel::Result<()> {
    let checked = marked_tickets::check_all().await?;
    for failure in &checked.failed {
        tracing::warn!(%failure, "marked tickets could not be read");
    }
    Ok(())
}

pub fn create() -> Application {
    configure().create()
}
