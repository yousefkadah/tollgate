//! Acceptance: whoever turns the second step on needs a code after their password, and no
//! code opens twice.

mod common;

use app::actions::second_step;
use app::models::{Role, User};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;

use common::member;

async fn person() -> laravel::Result<User> {
    let organization = app::models::Organization::factory().create().await?;
    member(&organization, Role::ChiefEngineer).await
}

/// Someone whose app is paired, with its key and the codes they put away.
async fn paired(app: &Application) -> laravel::Result<(User, String, Vec<String>)> {
    let person = person().await?;
    app.post("/you/second-step")
        .acting_as(&person)
        .form([("current_password", "password")])
        .await
        .assert_redirect_to("/you");
    let begun = User::find_or_fail(person.id).await?;
    assert!(
        !second_step::on(&begun),
        "nothing asks for a code before the app proved it has one"
    );
    let key = begun.second_step_key.as_ref().unwrap().to_string();
    let turned_on = app
        .put("/you/second-step")
        .acting_as(&begun)
        .form([("code", code(&key).as_str())])
        .await;
    let spare = std::cell::RefCell::new(Vec::new());
    turned_on.assert_session_where("spare_codes", |codes: Vec<String>| {
        *spare.borrow_mut() = codes;
        true
    });
    Ok((User::find_or_fail(person.id).await?, key, spare.into_inner()))
}

fn code(key: &str) -> String {
    second_step::code_for(key, laravel::now().timestamp()).unwrap()
}

async fn password(app: &Application, person: &User) -> TestResponse {
    app.post("/login")
        .form([("email", person.email.as_str()), ("password", "password")])
        .await
}

#[laravel::test(app = common::app)]
async fn a_password_alone_no_longer_opens(app: Application) -> laravel::Result<()> {
    let (person, key, spare) = paired(&app).await?;
    assert_eq!(spare.len(), 8);
    app.travel(1.minutes());

    let half = password(&app, &person).await;
    half.assert_redirect_to("/login/code").assert_guest();
    app.get("/dashboard")
        .with_cookies_from(&half)
        .await
        .assert_redirect_to("/login");
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", "000000")])
        .await
        .assert_guest()
        .assert_invalid(&["code"]);

    let given = code(&key);
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", given.as_str())])
        .await
        .assert_redirect_to("/dashboard")
        .assert_authenticated_as(&person);

    // Someone who saw it can't use it again.
    let again = password(&app, &person).await;
    app.post("/login/code")
        .with_cookies_from(&again)
        .form([("code", given.as_str())])
        .await
        .assert_guest();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn a_code_put_away_opens_once(app: Application) -> laravel::Result<()> {
    let (person, _, spare) = paired(&app).await?;
    let half = password(&app, &person).await;
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", spare[0].to_uppercase().as_str())])
        .await
        .assert_authenticated_as(&person);
    let half = password(&app, &person).await;
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", spare[0].as_str())])
        .await
        .assert_guest();
    assert_eq!(
        User::find_or_fail(person.id)
            .await?
            .spare_codes
            .map(|codes| codes.0.len()),
        Some(7)
    );
    Ok(())
}

#[laravel::test(app = common::app)]
async fn without_the_password_there_is_no_code_to_give(app: Application) -> laravel::Result<()> {
    let (person, key, _) = paired(&app).await?;
    app.get("/login/code").await.assert_redirect_to("/login");
    app.post("/login/code")
        .form([("code", code(&key).as_str())])
        .await
        .assert_guest();

    let half = password(&app, &person).await;
    app.travel(11.minutes());
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", code(&key).as_str())])
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn guessing_codes_is_slowed_down(app: Application) -> laravel::Result<()> {
    let (person, key, _) = paired(&app).await?;
    app.travel(1.minutes());
    app.freeze_time();
    let half = password(&app, &person).await;
    for _ in 0..5 {
        app.post("/login/code")
            .with_cookies_from(&half)
            .form([("code", "111111")])
            .await
            .assert_guest();
    }
    app.post("/login/code")
        .with_cookies_from(&half)
        .form([("code", code(&key).as_str())])
        .await
        .assert_guest();
    Ok(())
}

#[laravel::test(app = common::app)]
async fn it_takes_the_password_to_change_it(app: Application) -> laravel::Result<()> {
    let person = person().await?;
    app.post("/you/second-step")
        .acting_as(&person)
        .form([("current_password", "not it")])
        .await
        .assert_invalid(&["current_password"]);
    assert!(User::find_or_fail(person.id).await?.second_step_key.is_none());

    let (person, _, _) = paired(&app).await?;
    app.delete("/you/second-step")
        .acting_as(&person)
        .form([("current_password", "not it")])
        .await
        .assert_invalid(&["current_password"]);
    assert!(second_step::on(&User::find_or_fail(person.id).await?));
    app.delete("/you/second-step")
        .acting_as(&person)
        .form([("current_password", "password")])
        .await
        .assert_redirect_to("/you");
    assert!(!second_step::on(&User::find_or_fail(person.id).await?));
    Ok(())
}

#[laravel::test(app = common::app)]
async fn whoever_runs_tollgate_helps_someone_who_is_locked_out(app: Application) -> laravel::Result<()> {
    let (person, _, _) = paired(&app).await?;
    let printed = app
        .command(&format!(
            "tollgate:reset-password {} --forget-second-step",
            person.email
        ))
        .await;
    printed.assert_successful();
    let output = printed.output().to_string();
    let link = output
        .lines()
        .find_map(|line| line.trim().split_once("/reset/"))
        .map(|(_, rest)| format!("/reset/{rest}"))
        .expect("it prints a link");

    app.get(&link)
        .await
        .assert_ok()
        .assert_inertia()
        .component("auth/Reset");
    let unsigned = link.split('?').next().unwrap().to_string();
    app.get(&unsigned).await.assert_forbidden();
    let form = [
        ("password", "another-long-one"),
        ("password_confirmation", "another-long-one"),
    ];
    app.post(&link).form(form).await.assert_redirect_to("/login");
    // It opened once.
    app.get(&link).await.assert_not_found();

    app.post("/login")
        .form([("email", person.email.as_str()), ("password", "another-long-one")])
        .await
        .assert_authenticated_as(&person);
    Ok(())
}
