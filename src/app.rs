use laravel::foundation::ApplicationBuilder;
use laravel::{Application, inertia, model};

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
        .with_middleware(|middleware, _| {
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests));
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
