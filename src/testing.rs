use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
    on_its_own_database().refresh_database()
}

/// The same, but what a test writes stays in the database it names with `DATABASE_URL`.
pub fn on_its_own_database() -> ApplicationBuilder {
    // Tests remove their work directory, so it must never be the one this checkout's own
    // runs are in.
    let work_dir = std::env::temp_dir().join(format!("tollgate-testing-{}", std::process::id()));
    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            // Two variables every test process has stand in for provider keys.
            (
                "TOLLGATE_MODEL_KEY_HOSTS",
                "HOME=models.test,CARGO_PKG_NAME=api.anthropic.com",
            ),
            ("WORKFLOW_STORE", "memory"),
        ])
        // Hundreds of tests run at once, and none is waited for overnight.
        .with_env("TOLLGATE_STAY_AWAKE", "false")
        .with_env("TOLLGATE_WORK_DIR", work_dir.display().to_string())
}
