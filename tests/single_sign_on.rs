mod common;

use app::models::{Membership, Organization, Role, User};
use laravel::Application;
use laravel::auth::social;
use laravel::model::create;
use laravel::testing::prelude::*;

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
