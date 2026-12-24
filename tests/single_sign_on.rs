mod common;

use app::models::{Membership, Organization, Role, User};
use laravel::Application;
use laravel::auth::social;
use laravel::model::create;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use common::{member, unique_dir};

fn app_with_sso() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SSO_AUTHORIZE_URL", "https://idp.acme.test/authorize")
        .with_env("TOLLGATE_SSO_TOKEN_URL", "https://idp.acme.test/token")
        .with_env("TOLLGATE_SSO_USERINFO_URL", "https://idp.acme.test/userinfo")
        .with_env("TOLLGATE_SSO_ORGANIZATION", "acme")
        .with_env("TOLLGATE_SSO_ROLES", "leads=chief_engineer,eng=engineer")
        .with_env("SSO_CLIENT_ID", "tollgate")
        .with_env("SSO_CLIENT_SECRET", "not-a-real-secret")
        .create()
}

async fn acme() -> laravel::Result<Organization> {
    create!(Organization {
        name: "Acme",
        slug: "acme"
    })
    .await
}

fn person(id: &str, email: &str, groups: &[&str]) -> social::FakeUser {
    social::User::fake(id)
        .name("Ada Lovelace")
        .verified_email(email)
        .raw(json!({ "sub": id, "groups": groups }))
}

async fn role_of(organization: &Organization, email: &str) -> laravel::Result<Option<Role>> {
    let Some(user) = User::first_where(User::email.eq(email)).await? else {
        return Ok(None);
    };
    let membership =
        Membership::first_where(Membership::organization_id.eq(organization.id) & Membership::user_id.eq(user.id))
            .await?;
    Ok(membership.map(|membership| membership.role))
}

#[laravel::test(app = app_with_sso)]
async fn groups_decide_the_role_at_every_sign_in(app: Application) -> laravel::Result<()> {
    let organization = acme().await?;

    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["eng"]));
    app.get("/auth/sso/callback")
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated();
    assert_eq!(role_of(&organization, "ada@acme.test").await?, Some(Role::Engineer));
    let user = User::first_where(User::email.eq("ada@acme.test")).await?.unwrap();
    assert_eq!(user.provider.as_deref(), Some("sso"));
    assert!(user.password.is_none(), "single sign-on accounts have no password");

    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["eng", "leads"]));
    app.get("/auth/sso/callback")
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);
    assert_eq!(
        role_of(&organization, "ada@acme.test").await?,
        Some(Role::ChiefEngineer)
    );

    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["sales"]));
    app.get("/auth/sso/callback").await.assert_guest();
    assert_eq!(
        role_of(&organization, "ada@acme.test").await?,
        None,
        "the membership is removed"
    );
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn an_identity_provider_cannot_take_over_accounts_outside_its_organization(
    app: Application,
) -> laravel::Result<()> {
    let organization = acme().await?;
    let elsewhere = Organization::factory().create().await?;
    let outsider = member(&elsewhere, Role::ChiefEngineer).await?;

    let _idp = social::fake().with("sso", person("idp-2", &outsider.email, &["leads"]));
    app.get("/auth/sso/callback").await.assert_guest();
    let outsider = User::find_or_fail(outsider.id).await?;
    assert!(outsider.provider.is_none());
    assert_eq!(role_of(&organization, &outsider.email).await?, None);

    let _idp = social::fake().with(
        "sso",
        social::User::fake("idp-3")
            .unverified_email("new@acme.test")
            .raw(json!({ "groups": ["eng"] })),
    );
    app.get("/auth/sso/callback").await.assert_guest();
    assert!(User::first_where(User::email.eq("new@acme.test")).await?.is_none());

    let local = User::factory().create().await?;
    let _idp = social::fake().with("sso", person("idp-4", &local.email, &["eng"]));
    app.get("/auth/sso/callback").await.assert_authenticated_as(&local);
    assert_eq!(
        User::find_or_fail(local.id).await?.provider_id.as_deref(),
        Some("idp-4")
    );

    let _idp = social::fake().with("sso", person("idp-5", &local.email, &["eng"]));
    app.get("/auth/sso/callback").await.assert_guest();
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn the_login_page_offers_single_sign_on_when_it_is_configured(app: Application) -> laravel::Result<()> {
    app.get("/login").await.assert_ok().assert_inertia().equals("sso", true);
    let _idp = social::fake();
    app.get("/auth/sso/redirect").await.assert_redirect();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_password_login_lands_on_the_dashboard(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&user);
    app.get("/").acting_as(&user).await.assert_redirect_to("/dashboard");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn single_sign_on_is_off_until_it_is_configured(app: Application) -> laravel::Result<()> {
    app.get("/login")
        .await
        .assert_ok()
        .assert_inertia()
        .equals("sso", false);
    app.get("/auth/sso/redirect").await.assert_not_found();
    app.get("/auth/sso/callback").await.assert_not_found();
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn the_identity_provider_vouches_for_a_day_at_most(app: Application) -> laravel::Result<()> {
    acme().await?;
    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["eng"]));
    let signed_in = app.get("/auth/sso/callback").await;
    app.get("/dashboard").with_cookies_from(&signed_in).await.assert_ok();
    // They keep using it, so the session itself doesn't end.
    let mut last = signed_in;
    for _ in 0..11 {
        app.travel(1.hours());
        last = app.get("/people").with_cookies_from(&last).await;
        last.assert_ok();
    }
    app.travel(1.hours());
    // A page guests may open shows them as one, too.
    app.get("/join/nothing")
        .with_cookies_from(&last)
        .await
        .assert_dont_see("ada@acme.test")
        .assert_inertia()
        .equals("auth.user", serde_json::Value::Null);
    let ended = app
        .get("/people")
        .header("Accept", "text/html")
        .with_cookies_from(&last)
        .await;
    ended
        .assert_redirect_to("/login")
        .assert_guest()
        .assert_session_where("url.intended", |page: String| page.ends_with("/people"));

    // A session that doesn't say when it began doesn't hold either.
    let ada = User::first_where(User::email.eq("ada@acme.test")).await?.unwrap();
    app.get("/dashboard").acting_as(&ada).await.assert_redirect_to("/login");
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn a_password_doesnt_go_around_the_identity_provider(app: Application) -> laravel::Result<()> {
    let organization = acme().await?;
    let linked = User::factory().create().await?;
    let _idp = social::fake().with("sso", person("idp-7", &linked.email, &["eng"]));
    app.get("/auth/sso/callback").await.assert_authenticated();
    let log_in = async |email: String| {
        app.post("/login")
            .form([("email", email.as_str()), ("password", "password")])
            .await
    };
    log_in(linked.email.clone()).await.assert_guest();

    // An account of its own stays the way in for when the provider is down.
    let own = member(&organization, Role::ChiefEngineer).await?;
    log_in(own.email.clone()).await.assert_authenticated_as(&own);
    Ok(())
}

fn app_without_passwords() -> Application {
    app::testing::configure()
        .with_env("TOLLGATE_WORK_DIR", unique_dir("work").display().to_string())
        .with_env("TOLLGATE_SSO_AUTHORIZE_URL", "https://idp.acme.test/authorize")
        .with_env("TOLLGATE_SSO_TOKEN_URL", "https://idp.acme.test/token")
        .with_env("TOLLGATE_SSO_USERINFO_URL", "https://idp.acme.test/userinfo")
        .with_env("TOLLGATE_SSO_ORGANIZATION", "acme")
        .with_env("TOLLGATE_PASSWORD_SIGN_IN", "false")
        .with_env("SSO_CLIENT_ID", "tollgate")
        .with_env("SSO_CLIENT_SECRET", "not-a-real-secret")
        .create()
}

#[laravel::test(app = app_without_passwords)]
async fn passwords_can_be_turned_off_beside_single_sign_on(app: Application) -> laravel::Result<()> {
    let organization = acme().await?;
    let own = member(&organization, Role::ChiefEngineer).await?;
    app.get("/login").await.assert_inertia().equals("passwords", false);
    app.post("/login")
        .form([("email", own.email.as_str()), ("password", "password")])
        .await
        .assert_guest();
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn tokens_end_when_nobody_vouched_for_their_owner_lately(app: Application) -> laravel::Result<()> {
    acme().await?;
    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["eng"]));
    app.get("/auth/sso/callback").await.assert_authenticated();
    let ada = User::first_where(User::email.eq("ada@acme.test")).await?.unwrap();
    let (_, token) = app::actions::tokens::issue(&ada, "ci", vec![app::models::Scope::ReadRuns], 365).await?;
    app.get("/api/runs/1").token(&token).await.assert_not_found();
    app.travel(30.days());
    app.get("/api/runs/1").token(&token).await.assert_unauthorized();
    // The next sign-in vouches for them again.
    app.get("/auth/sso/callback").await.assert_authenticated();
    app.get("/api/runs/1").token(&token).await.assert_not_found();
    Ok(())
}

#[laravel::test(app = app_with_sso)]
async fn nobody_here_lets_anyone_in_beside_the_identity_provider(app: Application) -> laravel::Result<()> {
    let organization = acme().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    app.post(format!("/organizations/{}/invitations", organization.id))
        .acting_as(&chief)
        .form([("email", "made-up@acme.test"), ("role", "engineer")])
        .await
        .assert_invalid(&["email"]);

    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["eng"]));
    app.get("/auth/sso/callback").await.assert_authenticated();
    let membership = Membership::query().latest(Membership::id).first().await?.unwrap();
    app.put(format!("/memberships/{}", membership.id))
        .acting_as(&chief)
        .form([("role", "chief_engineer")])
        .await
        .assert_session_present("problem");
    assert_eq!(role_of(&organization, "ada@acme.test").await?, Some(Role::Engineer));
    Ok(())
}

// Whoever a provider signs in would bring its word into an organization it doesn't speak for.
#[laravel::test(app = app_with_sso)]
async fn the_identity_provider_opens_no_other_organization(app: Application) -> laravel::Result<()> {
    acme().await?;
    let elsewhere = Organization::factory().create().await?;
    let chief = member(&elsewhere, Role::ChiefEngineer).await?;
    let _idp = social::fake().with("sso", person("idp-1", "ada@acme.test", &["eng"]));
    let signed_in = app.get("/auth/sso/callback").await;
    let asked = app::actions::people::invite(
        &elsewhere,
        "ada@acme.test",
        Role::Viewer,
        app::actions::people::Who::Person(&chief),
    )
    .await?;
    let Ok(app::actions::people::Asked::Link(_, link)) = asked else {
        panic!("a viewer needs nobody else");
    };
    let secret = link.rsplit('/').next().unwrap();
    app.post(format!("/join/{secret}"))
        .with_cookies_from(&signed_in)
        .await
        .assert_session_present("problem");
    assert_eq!(role_of(&elsewhere, "ada@acme.test").await?, None);
    Ok(())
}
