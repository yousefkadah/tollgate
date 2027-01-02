use laravel::auth::{Authenticate, RedirectIfAuthenticated};
use laravel::cookie::EncryptCookies;
use laravel::http::middleware::{LimitUploads, PreventRequestForgery, Throttle, ValidateSignature};
use laravel::prelude::*;
use laravel::session::StartSession;

use crate::http::handlers::{
    accounts, activity, api_tokens, arrival_memberships, arrivals, autopilot, chatgpt_accounts, chatgpt_sign_ins,
    claude_accounts, claude_skills, dashboard, door_accounts, door_sessions, entrances, export_attempts, exports,
    github_apps, github_installations, github_sessions, github_sign_ins, harness, helper_messages,
    improvement_dismissals, improvement_runs, improvements, integration_checks, integration_returns,
    integration_sign_in_choices, integration_sign_ins, integrations, invitation_acceptances, invitation_approvals,
    invitation_codes, invitation_links, invitations, joins, lesson_keeps, lessons, memberships, metrics,
    microsoft_sessions, microsoft_sign_ins, model_route_approvals, model_routes, notification_channels,
    notification_settings, notifications, organization_budgets, organization_exports, organization_policy_repositories,
    organization_retention, organization_rule_packs, password_resets, passwords, people, policy_repository_checks,
    project_accounts, project_people, project_preparations, project_restorations, project_signal_checks,
    project_signals, project_suggestions, project_tickets, project_uses, projects, restorations, rule_draft_proposals,
    rule_drafts, rule_sets, rule_version_approvals, rule_version_files, rule_version_replays, rule_versions,
    run_approvals, run_claude_sessions, run_declines, run_evidence, run_follows, run_send_backs, run_stops, run_teams,
    runs, second_steps, security, security_checkups, security_topics, session_codes, sessions, setups,
    sign_in_app_approvals, sign_in_apps, single_sign_on, slack_sign_ins, studies, suggested_projects,
    suggestion_dismissals, system_logos, ticket_watch_checks, ticket_watches, wish_plans, wish_starts, wish_tasks,
    wishes, you,
};
use crate::http::middleware::{require_browser_session, still_vouched_for};

pub fn routes(route: &mut Router) {
    // Only the link `tollgate:setup` prints carries the signature, for the form and for
    // sending it.
    route
        .middleware(require_browser_session)
        .middleware(RedirectIfAuthenticated)
        .middleware(ValidateSignature)
        .group(|route| {
            route.get("/setup", setups::create);
            route.post("/setup", setups::store);
        });

    route.middleware(RedirectIfAuthenticated).group(|route| {
        route.get("/login", sessions::create);
        route.post("/login", sessions::store);
        route.get("/login/code", session_codes::create);
        route.post("/login/code", session_codes::store);
        route.get("/auth/sso/redirect", single_sign_on::redirect);
        route.get("/auth/sso/callback", single_sign_on::callback);
        route.get("/auth/{door}/redirect", door_sessions::create);
    });

    // Microsoft's page posts here, and a browser sends none of our cookies along with that. So
    // this one has no session either: a new one would take the place of the person's own.
    route
        .post("/auth/microsoft/callback", microsoft_sessions::store)
        .without_middleware::<PreventRequestForgery>()
        .without_middleware::<StartSession>()
        .without_middleware::<EncryptCookies>();
    route
        .middleware(require_browser_session)
        .middleware(Throttle::per_minute(300).bucket("welcome"))
        .group(|route| {
            route.get("/auth/microsoft/callback/{key}", microsoft_sessions::show);
            route.get("/auth/github/callback", github_sessions::show);
            route.get("/welcome", entrances::show);
            route.post("/welcome", entrances::store);
        });

    // Only the link `tollgate:reset-password` prints carries the signature.
    route
        .middleware(require_browser_session)
        .middleware(ValidateSignature)
        .group(|route| {
            route.get("/reset/{user}/{stamp}", password_resets::create);
            route.post("/reset/{user}/{stamp}", password_resets::store);
        });

    // For whoever holds an invitation's link, with or without an account.
    route
        .middleware(require_browser_session)
        .middleware(Throttle::per_minute(30).bucket("join"))
        .group(|route| {
            route.get("/join/{secret}", joins::show);
            route.post("/join/{secret}", joins::store);
        });

    // Not behind `Authenticate`: OpenAI returns people to 127.0.0.1, where someone using
    // Tollgate at localhost has no session yet.
    route
        .get("/auth/callback", chatgpt_sign_ins::show)
        .middleware(require_browser_session);
    // Neither is this, for services that do the same.
    route
        .get("/integrations/back/{server?}", integration_returns::show)
        .middleware(require_browser_session);

    route
        .middleware(require_browser_session)
        .middleware(Authenticate)
        .middleware(still_vouched_for)
        .group(|route| {
            route.post("/logout", sessions::destroy);

            route.get("/you", you::index);
            route
                .put("/you/password", passwords::update)
                .middleware(Throttle::per_minute(10).bucket("password"));
            route
                .post("/you/second-step", second_steps::store)
                .middleware(Throttle::per_minute(10).bucket("password"));
            route
                .put("/you/second-step", second_steps::update)
                .middleware(Throttle::per_minute(10).bucket("password"));
            route
                .delete("/you/second-step", second_steps::destroy)
                .middleware(Throttle::per_minute(10).bucket("password"));
            route.get("/you/{door}", door_accounts::create);
            route
                .post("/you/{door}", door_accounts::store)
                .middleware(Throttle::per_minute(10).bucket("password"));
            route.post("/api-tokens", api_tokens::store);
            route.delete("/api-tokens/{api_token}", api_tokens::destroy);

            route.get("/people", people::index);
            route.post("/organizations/{organization}/invitations", invitations::store);
            route.delete("/invitations/{invitation}", invitations::destroy);
            route.post("/invitations/{invitation}/link", invitation_links::store);
            route.post("/invitations/{invitation}/approval", invitation_approvals::store);
            route.post("/invitations/{invitation}/code", invitation_codes::store);
            route.post("/invitations/{invitation}/acceptance", invitation_acceptances::store);
            route.put("/memberships/{membership}", memberships::update);
            route.delete("/memberships/{membership}", memberships::destroy);
            route.post("/arrivals/{arrival}/membership", arrival_memberships::store);
            route.delete("/arrivals/{arrival}", arrivals::destroy);
            route.get("/people/microsoft", microsoft_sign_ins::edit);
            route.post("/organizations/{organization}/microsoft", microsoft_sign_ins::store);
            route.get("/people/github", github_sign_ins::edit);
            route.get("/organizations/{organization}/github-sign-in", github_sign_ins::show);
            route.post("/organizations/{organization}/github-sign-in", github_sign_ins::store);
            // GitHub sends whoever put the app there back, and adds what anyone could type.
            route.redirect("/people/github/installed", "/you/github?from=setup");
            route.delete("/sign-in-apps/{sign_in_app}", sign_in_apps::destroy);
            route.post("/sign-in-apps/{sign_in_app}/approval", sign_in_app_approvals::store);
            route.delete("/sign-in-apps/{sign_in_app}/approval", sign_in_app_approvals::destroy);
            route.get("/activity", activity::index);

            route.redirect("/", "/dashboard");
            route.get("/dashboard", dashboard::index);
            route.get("/runs", runs::index);
            route.get("/runs/create", runs::create);
            route.post("/runs", runs::store);
            route.get("/runs/{agent_run}", runs::show);
            route.post("/runs/{agent_run}/approval", run_approvals::store);
            route.post("/runs/{agent_run}/decline", run_declines::store);
            route.post("/runs/{agent_run}/send-back", run_send_backs::store);
            route.get("/runs/{agent_run}/evidence", run_evidence::show);
            route.post("/runs/{agent_run}/stop", run_stops::store);
            route.post("/runs/{agent_run}/team", run_teams::store);
            route.post("/runs/{agent_run}/claude", run_claude_sessions::store);
            route.delete("/runs/{agent_run}/claude", run_claude_sessions::destroy);
            route.delete("/runs/{agent_run}/follows", run_follows::destroy);

            route.get("/autopilot", autopilot::index);
            route.post("/ticket-watches", ticket_watches::store);
            route.delete("/ticket-watches/{ticket_watch}", ticket_watches::destroy);
            route.post("/ticket-watches/{ticket_watch}/checks", ticket_watch_checks::store);

            route.get("/improvements", improvements::index);
            route.get("/improvements/{improvement}", improvements::show);
            route.post("/improvements/{improvement}/run", improvement_runs::store);
            route.post("/improvements/{improvement}/dismissal", improvement_dismissals::store);

            route.get("/harness", harness::index);
            route.get("/lessons", lessons::index);
            route.post("/lessons", lessons::store);
            route.post("/lessons/{lesson}/keep", lesson_keeps::store);
            route.delete("/lessons/{lesson}", lessons::destroy);

            route.get("/rule-sets", rule_sets::index);
            route.get("/rule-sets/{rule_set}", rule_sets::show);
            route.get("/rule-sets/{rule_set}/versions/create", rule_versions::create);
            route.post("/rule-sets/{rule_set}/versions", rule_versions::store);
            route.get("/rule-versions/{rule_version}", rule_versions::show);
            route.post("/rule-versions/{rule_version}/approval", rule_version_approvals::store);
            route.get("/rule-versions/{rule_version}/replay", rule_version_replays::show);
            route.get("/rule-versions/{rule_version}/file", rule_version_files::show);
            route.get("/rule-drafts/{rule_draft}", rule_drafts::show);
            route.post("/rule-drafts/{rule_draft}/proposal", rule_draft_proposals::store);

            route.get("/helper/messages", helper_messages::index);
            route
                .post("/helper/messages", helper_messages::store)
                .middleware(Throttle::per_minute(30).bucket("helper"));
            route.delete("/helper/messages", helper_messages::destroy);

            route.get("/accounts", accounts::index);
            route.post("/accounts/chatgpt/sign-in", chatgpt_sign_ins::store);
            route.put("/accounts/chatgpt/sign-in", chatgpt_sign_ins::update);
            route.delete("/accounts/chatgpt/sign-in", chatgpt_sign_ins::destroy);
            route.put("/accounts/chatgpt", chatgpt_accounts::update);
            route.delete("/accounts/chatgpt", chatgpt_accounts::destroy);
            route.put("/accounts/claude", claude_accounts::update);

            route.get("/integrations", integrations::index);
            route.get("/integrations/system-logo", system_logos::show);
            route.post("/integrations", integrations::store);
            route.delete("/integrations/{integration}", integrations::destroy);
            route.post("/integrations/sign-in", integration_sign_ins::store);
            route.put("/integrations/sign-in", integration_sign_ins::update);
            route.post("/integrations/sign-in/choice", integration_sign_in_choices::store);
            route.delete("/integrations/sign-in/choice", integration_sign_in_choices::destroy);
            route.get("/integrations/callback/{server?}", integration_sign_ins::show);
            route.post("/integrations/{integration}/check", integration_checks::store);
            route.post("/organizations/{organization}/github-app", github_apps::store);
            route.get("/organizations/{organization}/github-app", github_apps::show);
            route.get(
                "/organizations/{organization}/github-installation",
                github_installations::show,
            );
            route.get("/notifications", notifications::index);
            route.post("/notifications/slack", slack_sign_ins::store);
            route.get("/notifications/slack", slack_sign_ins::show);
            route.put("/notification-settings", notification_settings::update);
            route.post("/notification-channels", notification_channels::store);
            route.delete(
                "/notification-channels/{notification_channel}",
                notification_channels::destroy,
            );
            route.get("/metrics", metrics::index);
            route.get("/routes", model_routes::index);
            route.post("/routes", model_routes::store);
            route.delete("/routes/{model_route}", model_routes::destroy);
            route.post("/routes/{model_route}/approval", model_route_approvals::store);
            route.delete("/routes/{model_route}/approval", model_route_approvals::destroy);
            route.put("/organizations/{organization}/budget", organization_budgets::update);
            route.get("/projects", projects::index);
            route.get("/projects/{project}/edit", projects::edit);
            route.put("/projects/{project}", projects::update);
            route.delete("/projects/{project}", projects::destroy);
            route.put("/projects/{project}/account", project_accounts::update);
            route.put("/projects/{project}/people", project_people::update);
            route.post("/projects/{project}/restoration", project_restorations::store);
            route.put("/projects/{project}/signals/{source}", project_signals::update);
            route.delete("/projects/{project}/signals/{source}", project_signals::destroy);
            route.post("/projects/{project}/signals/checks", project_signal_checks::store);
            route.post(
                "/organizations/{organization}/project-preparations",
                project_preparations::store,
            );
            route.delete("/project-preparations/{preparation}", project_preparations::destroy);
            route.delete(
                "/project-suggestions/{project_suggestion}",
                project_suggestions::destroy,
            );
            route.post(
                "/project-suggestions/{project_suggestion}/project",
                suggested_projects::store,
            );
            route.post("/claude-skill", claude_skills::store);
            route.get("/projects/{project}/tickets", project_tickets::index);
            route.post("/project-uses", project_uses::store);
            route.delete("/project-uses/{project_use}", project_uses::destroy);
            route.get("/structure", studies::index);
            route.post("/studies", studies::store);
            route.post("/suggestions/{suggestion}/dismissal", suggestion_dismissals::store);
            route.get("/wishes", wishes::index);
            // More than a wish takes, so that the page can say so.
            route
                .post("/wishes", wishes::store)
                .middleware(LimitUploads::megabytes(64));
            route.get("/wishes/{wish}", wishes::show);
            route.delete("/wishes/{wish}", wishes::destroy);
            route
                .post("/wishes/{wish}/plan", wish_plans::store)
                .middleware(LimitUploads::megabytes(64));
            route.delete("/wishes/{wish}/plan", wish_plans::destroy);
            route.post("/wishes/{wish}/start", wish_starts::store);
            route.delete("/wishes/{wish}/start", wish_starts::destroy);
            route.put("/wish-tasks/{wish_task}", wish_tasks::update);
            route.delete("/wish-tasks/{wish_task}", wish_tasks::destroy);
            route.get("/security", security::index);
            route.post("/security/checkups", security_checkups::store);
            route
                .post("/security/topics", security_topics::store)
                .middleware(Throttle::per_minute(120).bucket("topics"));
            route.get("/organizations/{organization}/projects/create", projects::create);
            route.post("/organizations/{organization}/projects", projects::store);
            route.post(
                "/organizations/{organization}/rule-packs",
                organization_rule_packs::store,
            );
            route.post(
                "/organizations/{organization}/policy-repository",
                organization_policy_repositories::store,
            );
            route.delete(
                "/organizations/{organization}/policy-repository",
                organization_policy_repositories::destroy,
            );
            route.post(
                "/organizations/{organization}/policy-repository/checks",
                policy_repository_checks::store,
            );
            route.get("/exports", exports::index);
            route.post("/organizations/{organization}/exports", organization_exports::store);
            route.delete("/exports/{export_destination}", exports::destroy);
            route.post("/exports/{export_destination}/attempts", export_attempts::store);
            route.patch("/restorations/{restoration}", restorations::update);
            route.put(
                "/organizations/{organization}/retention",
                organization_retention::update,
            );
        });

    route.fallback(async || laravel::abort(404));
}
