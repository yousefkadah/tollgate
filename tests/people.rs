//! Acceptance: whoever is in charge lets people in, gives them their role and removes them
//! in the browser. In an organization of several people nobody gives anyone a say alone, nor
//! makes up the person who gets it, and an invitation opens once, for the person it is for.

mod common;

use app::actions::tokens;
use app::models::{
    ApiToken, Invitation, InvitationState, Membership, Organization, OrganizationEvent, Role, Scope, User,
};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};

use common::member;

async fn organization() -> laravel::Result<Organization> {
    Organization::factory().create().await
}

async fn role_of(organization: &Organization, user: &User) -> laravel::Result<Option<Role>> {
    Membership::role_of(organization.id, user.id).await
}

async fn membership(organization: &Organization, user: &User) -> laravel::Result<Membership> {
    Ok(
        Membership::first_where(Membership::organization_id.eq(organization.id) & Membership::user_id.eq(user.id))
            .await?
            .expect("they belong to it"),
    )
}

async fn invite(app: &Application, by: &User, organization: &Organization, email: &str, role: &str) -> TestResponse {
    app.post(format!("/organizations/{}/invitations", organization.id))
        .acting_as(by)
        .form([("email", email), ("role", role)])
        .await
}

/// The secret in the link the page after an invitation shows once.
fn secret(response: &TestResponse) -> String {
    let link = std::cell::RefCell::new(String::new());
    response.assert_session_where("invitation_link", |shown: Value| {
        *link.borrow_mut() = shown["link"].as_str().unwrap_or_default().to_string();
        true
    });
    link.into_inner().rsplit('/').next().unwrap().to_string()
}

/// The code whoever agreed is shown once, for them to tell the person.
async fn agree(app: &Application, by: &User, invitation: u64) -> String {
    let agreed = app
        .post(format!("/invitations/{invitation}/approval"))
        .acting_as(by)
        .await;
    agreed.assert_redirect_to("/people");
    code(&agreed)
}

fn code(response: &TestResponse) -> String {
    let code = std::cell::RefCell::new(String::new());
    response.assert_session_where("invitation_code", |shown: Value| {
        *code.borrow_mut() = shown["code"].as_str().unwrap_or_default().to_string();
        true
    });
    code.into_inner()
}

async fn latest() -> laravel::Result<Invitation> {
    Ok(Invitation::query()
        .latest(Invitation::id)
        .first()
        .await?
        .expect("there is one"))
}

fn account() -> [(&'static str, &'static str); 3] {
    [
        ("name", "Grace Hopper"),
        ("password", "a-long-passphrase"),
        ("password_confirmation", "a-long-passphrase"),
    ]
}

async fn kinds(organization: &Organization) -> laravel::Result<Vec<String>> {
    OrganizationEvent::query()
        .filter(OrganizationEvent::organization_id.eq(organization.id))
        .order_by(OrganizationEvent::seq.asc())
        .pluck(OrganizationEvent::kind)
        .await
}

#[laravel::test(app = common::app)]
async fn someone_alone_lets_the_first_person_in(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;

    let invited = invite(&app, &chief, &organization, "Grace@Example.com", "engineer").await;
    invited.assert_redirect_to("/people");
    let secret = secret(&invited);
    let invitation = Invitation::query().first().await?.expect("there is one");
    assert_eq!(invitation.email, "grace@example.com");
    assert_ne!(
        invitation.link_hash.as_deref(),
        Some(secret.as_str()),
        "only a hash is stored"
    );

    // The link says where it leads, and nothing about anybody else.
    app.get(format!("/join/{secret}"))
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Join")
        .equals("invitation.organization", organization.name.clone())
        .equals("invitation.email", "grace@example.com")
        .equals("invitation.account", "new");

    app.post(format!("/join/{secret}"))
        .form(account())
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated();
    let grace = User::first_where(User::email.eq("grace@example.com")).await?.unwrap();
    assert_eq!(role_of(&organization, &grace).await?, Some(Role::Engineer));
    assert!(!organization.people().await?.alone());
    assert!(Organization::find_or_fail(organization.id).await?.shared_at.is_some());

    // It opened once.
    app.get(format!("/join/{secret}"))
        .await
        .assert_inertia()
        .equals("invitation", Value::Null);
    app.post(format!("/join/{secret}")).form(account()).await.assert_guest();
    assert_eq!(User::query().count().await?, 2);
    assert_eq!(
        kinds(&organization).await?,
        ["person.invited", "person.joined", "person.signed_in"]
    );
    app::actions::journal::verify_organization(organization.id).await?;
    Ok(())
}

#[laravel::test(app = common::app)]
async fn in_a_team_a_say_takes_a_second_person(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let engineer = member(&organization, Role::Engineer).await?;

    // Someone who only reads needs nobody else.
    let viewer = invite(&app, &chief, &organization, "reads@example.com", "viewer").await;
    assert!(!secret(&viewer).is_empty());

    let asked = invite(&app, &chief, &organization, "made-up@example.com", "engineer").await;
    asked.assert_session_missing("invitation_link");
    let invitation = Invitation::query().latest(Invitation::id).first().await?.unwrap();
    assert_eq!(invitation.state, InvitationState::Asked);
    assert!(
        invitation.link_hash.is_none(),
        "there is no link to use before someone agrees"
    );

    // Not whoever asked, nor anyone whose role doesn't approve rules.
    let approval = format!("/invitations/{}/approval", invitation.id);
    app.post(&approval).acting_as(&chief).await.assert_forbidden();
    app.post(&approval).acting_as(&engineer).await.assert_forbidden();
    app.post(format!("/invitations/{}/link", invitation.id))
        .acting_as(&chief)
        .await
        .assert_session_missing("invitation_link");
    assert_eq!(
        Invitation::find_or_fail(invitation.id).await?.state,
        InvitationState::Asked
    );

    let code = agree(&app, &approver, invitation.id).await;
    let stored = Invitation::find_or_fail(invitation.id).await?.code_hash;
    assert_ne!(stored.as_deref(), Some(code.as_str()), "only a hash is stored");
    let linked = app
        .post(format!("/invitations/{}/link", invitation.id))
        .acting_as(&chief)
        .await;
    let address = format!("/join/{}", secret(&linked));

    // Whoever asked has the link, and can't come in as the person with it.
    app.get(&address)
        .await
        .assert_dont_see(&code)
        .assert_inertia()
        .equals("invitation.code_from", approver.name.clone());
    app.post(&address).form(account()).await.assert_guest();
    assert_eq!(User::query().count().await?, 3);

    let mut with_code = account().to_vec();
    with_code.push(("code", &code));
    app.post(&address).form(with_code).await.assert_authenticated();

    let joined = Invitation::find_or_fail(invitation.id).await?;
    assert_eq!(joined.state, InvitationState::Accepted);
    assert_eq!(joined.approved_by_id, Some(approver.id));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn raising_a_role_waits_and_lowering_it_does_not(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let person = member(&organization, Role::Viewer).await?;
    let address = format!("/memberships/{}", membership(&organization, &person).await?.id);

    app.put(&address)
        .acting_as(&chief)
        .form([("role", "engineer")])
        .await
        .assert_session_present("status");
    assert_eq!(
        role_of(&organization, &person).await?,
        Some(Role::Viewer),
        "nobody agreed yet"
    );
    let asked = Invitation::query().first().await?.unwrap();
    assert_eq!(asked.user_id, Some(person.id));

    let code = agree(&app, &approver, asked.id).await;
    assert_eq!(
        role_of(&organization, &person).await?,
        Some(Role::Viewer),
        "whoever agreed didn't reach them yet"
    );
    app.get("/dashboard")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "code");
    app.get("/people")
        .acting_as(&person)
        .await
        .assert_inertia()
        .equals("organizations.0.your_role.role", "engineer")
        .equals("organizations.0.your_role.agreed_by", approver.name.clone());
    let take = format!("/invitations/{}/acceptance", asked.id);
    // Nobody takes it for them, and the code is typed as people type.
    app.post(&take)
        .acting_as(&chief)
        .form([("code", code.as_str())])
        .await
        .assert_not_found();
    let typed = code.replace('-', " ").to_uppercase();
    app.post(&take)
        .acting_as(&person)
        .form([("code", typed.as_str())])
        .await
        .assert_session_present("status");
    assert_eq!(role_of(&organization, &person).await?, Some(Role::Engineer));

    app.put(&address).acting_as(&chief).form([("role", "auditor")]).await;
    assert_eq!(role_of(&organization, &person).await?, Some(Role::Auditor), "at once");
    assert_eq!(
        kinds(&organization).await?,
        [
            "person.role_asked",
            "person.approved",
            "person.role_changed",
            "person.role_changed"
        ]
    );

    // Only whoever is in charge.
    app.put(&address)
        .acting_as(&approver)
        .form([("role", "viewer")])
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_newer_wish_replaces_the_one_that_waits(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let person = member(&organization, Role::Engineer).await?;
    let address = format!("/memberships/{}", membership(&organization, &person).await?.id);

    app.put(&address)
        .acting_as(&chief)
        .form([("role", "chief_engineer")])
        .await;
    let asked = Invitation::query().first().await?.unwrap();
    app.put(&address).acting_as(&chief).form([("role", "viewer")]).await;
    app.post(format!("/invitations/{}/approval", asked.id))
        .acting_as(&approver)
        .await
        .assert_session_present("problem");
    assert_eq!(role_of(&organization, &person).await?, Some(Role::Viewer));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn somebody_always_stays_in_charge(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let other = member(&organization, Role::Engineer).await?;
    let own = format!("/memberships/{}", membership(&organization, &chief).await?.id);

    app.put(&own)
        .acting_as(&chief)
        .form([("role", "viewer")])
        .await
        .assert_session_present("problem");
    app.delete(&own)
        .acting_as(&chief)
        .await
        .assert_session_present("problem");
    assert_eq!(role_of(&organization, &chief).await?, Some(Role::ChiefEngineer));

    app.delete(format!("/memberships/{}", membership(&organization, &other).await?.id))
        .acting_as(&other)
        .await
        .assert_forbidden();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn whoever_is_removed_is_out_at_once_with_their_tokens(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let person = member(&organization, Role::Engineer).await?;
    let (_, token) = tokens::issue(&person, "ci", vec![Scope::ReadRuns], 30).await?;
    app.get("/api/runs/1").token(&token).await.assert_not_found();

    app.delete(format!("/memberships/{}", membership(&organization, &person).await?.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    assert_eq!(role_of(&organization, &person).await?, None);
    assert_eq!(ApiToken::query().count().await?, 0);
    app.get("/api/runs/1").token(&token).await.assert_unauthorized();

    // Removing everybody else doesn't make one person alone: two still have to agree.
    let organization = Organization::find_or_fail(organization.id).await?;
    let people = organization.people().await?;
    assert_eq!(people.members, 1);
    assert!(!people.alone());
    invite(&app, &chief, &organization, "made-up@example.com", "rule_approver")
        .await
        .assert_session_missing("invitation_link");

    // Whoever runs Tollgate can say it is one person's own again.
    app.command("tollgate:work-alone").await.assert_successful();
    assert!(
        Organization::find_or_fail(organization.id)
            .await?
            .people()
            .await?
            .alone()
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_invitation_ends_and_can_be_taken_back(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let old = secret(&invite(&app, &chief, &organization, "a@example.com", "engineer").await);
    let invitation = Invitation::query().first().await?.unwrap();
    let new = secret(
        &app.post(format!("/invitations/{}/link", invitation.id))
            .acting_as(&chief)
            .await,
    );
    app.post(format!("/join/{old}")).form(account()).await.assert_guest();

    let gone = secret(&invite(&app, &chief, &organization, "b@example.com", "engineer").await);
    let taken = Invitation::query().latest(Invitation::id).first().await?.unwrap();
    app.delete(format!("/invitations/{}", taken.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    app.post(format!("/join/{gone}")).form(account()).await.assert_guest();

    app.travel(8.days());
    app.post(format!("/join/{new}")).form(account()).await.assert_guest();
    assert_eq!(User::query().count().await?, 1);
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_invitation_is_for_one_person(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let elsewhere = common_organization().await?;
    let known = member(&elsewhere, Role::Engineer).await?;
    let stranger = member(&elsewhere, Role::Engineer).await?;
    let secret = secret(&invite(&app, &chief, &organization, &known.email, "engineer").await);
    let address = format!("/join/{secret}");

    // Nobody makes a second account for an address that has one, or joins with their own.
    app.get(&address)
        .await
        .assert_inertia()
        .equals("invitation.account", "log_in");
    app.post(&address).form(account()).await.assert_guest();
    app.get(&address)
        .acting_as(&stranger)
        .await
        .assert_inertia()
        .equals("invitation.account", "other");
    app.post(&address)
        .acting_as(&stranger)
        .await
        .assert_session_present("problem");
    assert_eq!(role_of(&organization, &stranger).await?, None);

    app.post(&address)
        .acting_as(&known)
        .await
        .assert_redirect_to("/dashboard");
    assert_eq!(role_of(&organization, &known).await?, Some(Role::Engineer));
    assert_eq!(role_of(&elsewhere, &known).await?, Some(Role::Engineer));
    Ok(())
}

async fn common_organization() -> laravel::Result<Organization> {
    Organization::factory().create().await
}

#[laravel::test(app = common::app)]
async fn everyone_sees_who_belongs_and_only_who_is_in_charge_sees_more(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let engineer = member(&organization, Role::Engineer).await?;
    tokens::issue(&engineer, "laptop", vec![Scope::ReadRuns], 30).await?;
    invite(&app, &chief, &organization, "new@example.com", "viewer").await;

    app.get("/people")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .component("People/Index")
        .equals("organizations.0.may_manage", true)
        .equals("organizations.0.members.1.email", engineer.email.clone())
        .equals("organizations.0.members.1.tokens.0.name", "laptop")
        .equals("organizations.0.invitations.0.email", "new@example.com")
        .equals(
            "organizations.0.second_person.new",
            json!(["chief_engineer", "rule_approver", "engineer"]),
        )
        .equals("organizations.0.second_person.members.chief_engineer", json!([]));
    app.get("/people")
        .acting_as(&engineer)
        .await
        .assert_dont_see(&chief.email)
        .assert_dont_see("new@example.com")
        .assert_inertia()
        .equals("organizations.0.may_manage", false)
        .equals("organizations.0.members.0.two_steps", Value::Null)
        .equals("organizations.0.members.1.two_steps", false)
        .equals("organizations.0.members.0.limited_projects", Value::Null)
        .equals("organizations.0.members.0.name", chief.name.clone());

    let outsider = User::factory().create().await?;
    app.get("/people")
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_dont_see(&organization.name);
    app.post(format!("/organizations/{}/invitations", organization.id))
        .acting_as(&outsider)
        .form([("email", "x@example.com"), ("role", "viewer")])
        .await
        .assert_not_found();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn whoever_runs_tollgate_lets_people_in_at_the_terminal(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    member(&organization, Role::ChiefEngineer).await?;
    member(&organization, Role::Engineer).await?;

    app.command("tollgate:invite second@example.com --role rule_approver")
        .await
        .assert_successful()
        .assert_output_contains("/join/");
    let invitation = Invitation::query().first().await?.unwrap();
    assert_eq!(
        (invitation.role, invitation.state),
        (Role::RuleApprover, InvitationState::Open)
    );
    app.command("tollgate:invite second@example.com --role boss")
        .await
        .assert_failed();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_dashboard_says_what_waits_for_a_second_person(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    invite(&app, &chief, &organization, "new@example.com", "engineer").await;

    app.get("/dashboard")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "person");
    app.get("/dashboard")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("waiting.for_you", json!([]));

    // Once they agree, whoever is in charge has a link to make, until it is made.
    let asked = Invitation::query().first().await?.unwrap();
    agree(&app, &approver, asked.id).await;
    app.get("/dashboard")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "link");
    app.get("/dashboard")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("waiting.for_you", json!([]));
    app.post(format!("/invitations/{}/link", asked.id))
        .acting_as(&chief)
        .await
        .assert_redirect();
    app.get("/dashboard")
        .acting_as(&chief)
        .await
        .assert_inertia()
        .equals("waiting.for_you", json!([]));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn whoever_agreed_never_gets_the_link(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let other = member(&organization, Role::ChiefEngineer).await?;
    invite(&app, &chief, &organization, "new@example.com", "rule_approver").await;
    let asked = latest().await?.id;
    agree(&app, &other, asked).await;

    let link = format!("/invitations/{asked}/link");
    app.post(&link).acting_as(&other).await.assert_forbidden();
    app.get("/dashboard")
        .acting_as(&other)
        .await
        .assert_inertia()
        .equals("waiting.for_you", json!([]));
    // Nor does whoever has the link get a code.
    let code = format!("/invitations/{asked}/code");
    app.post(&code).acting_as(&chief).await.assert_forbidden();
    app.post(&link)
        .acting_as(&chief)
        .await
        .assert_session_present("invitation_link");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_code_is_not_found_by_trying(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let approver = member(&organization, Role::RuleApprover).await?;
    let person = member(&organization, Role::Viewer).await?;
    app.put(format!("/memberships/{}", membership(&organization, &person).await?.id))
        .acting_as(&chief)
        .form([("role", "chief_engineer")])
        .await;
    let asked = latest().await?.id;
    let first = agree(&app, &approver, asked).await;
    let take = format!("/invitations/{asked}/acceptance");
    for _ in 0..5 {
        app.post(&take).acting_as(&person).form([("code", "aaaaa-aaaaa")]).await;
    }
    // Not even the right one opens it now.
    app.post(&take)
        .acting_as(&person)
        .form([("code", first.as_str())])
        .await;
    assert_eq!(role_of(&organization, &person).await?, Some(Role::Viewer));

    let again = code(
        &app.post(format!("/invitations/{asked}/code"))
            .acting_as(&approver)
            .await,
    );
    assert_ne!(again, first);
    app.post(&take)
        .acting_as(&person)
        .form([("code", again.as_str())])
        .await;
    assert_eq!(role_of(&organization, &person).await?, Some(Role::ChiefEngineer));
    // It opens once.
    app.post(&take)
        .acting_as(&person)
        .form([("code", again.as_str())])
        .await
        .assert_session_present("problem");
    Ok(())
}

#[laravel::test(app = common::app)]
async fn someone_removed_or_without_a_say_leaves_no_way_in(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    let leaving = member(&organization, Role::ChiefEngineer).await?;
    let lowered = member(&organization, Role::ChiefEngineer).await?;

    // Links someone made for themselves, before they were removed or lost their say.
    let kept = secret(&invite(&app, &leaving, &organization, "back@example.com", "auditor").await);
    let also = secret(&invite(&app, &lowered, &organization, "again@example.com", "auditor").await);
    let fine = secret(&invite(&app, &chief, &organization, "fine@example.com", "auditor").await);
    app.delete(format!(
        "/memberships/{}",
        membership(&organization, &leaving).await?.id
    ))
    .acting_as(&chief)
    .await
    .assert_redirect();
    app.put(format!(
        "/memberships/{}",
        membership(&organization, &lowered).await?.id
    ))
    .acting_as(&chief)
    .form([("role", "viewer")])
    .await
    .assert_redirect();

    for gone in [kept, also] {
        app.post(format!("/join/{gone}")).form(account()).await.assert_guest();
    }
    app.post(format!("/join/{fine}"))
        .form(account())
        .await
        .assert_authenticated();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn an_invitation_from_when_one_worked_alone_is_not_renewed(app: Application) -> laravel::Result<()> {
    let organization = organization().await?;
    let chief = member(&organization, Role::ChiefEngineer).await?;
    invite(&app, &chief, &organization, "later@example.com", "chief_engineer")
        .await
        .assert_session_present("invitation_link");
    let invitation = latest().await?.id;
    let approver = member(&organization, Role::RuleApprover).await?;

    // Now that others are here, a new link takes one of them too.
    app.post(format!("/invitations/{invitation}/link"))
        .acting_as(&chief)
        .await
        .assert_session_missing("invitation_link");
    assert_eq!(
        Invitation::find_or_fail(invitation).await?.state,
        InvitationState::Asked
    );
    app.get("/dashboard")
        .acting_as(&approver)
        .await
        .assert_inertia()
        .equals("waiting.for_you.0.kind", "person");
    Ok(())
}
