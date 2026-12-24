use laravel::db::{self, Transaction};
use laravel::prelude::*;

/// How long a token made before tokens ended still works.
const OLD_TOKENS_DAYS: i64 = 90;

/// People are let in, given a role and removed in the browser, with a second person where
/// that gives someone a say. Projects can be limited to people they name, API tokens end,
/// and a model route that sends code somewhere new waits for a second person.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.timestamp("shared_at").nullable();
        })
        .await?;
    tx.query(
        "UPDATE organizations SET shared_at = updated_at \
         WHERE (SELECT COUNT(*) FROM memberships WHERE memberships.organization_id = organizations.id) > 1",
    )
    .statement()
    .await?;
    tx.schema()
        .alter("users", |table| {
            table.timestamp("signed_in_at").nullable();
            table.text("second_step_key").nullable();
            table.timestamp("second_step_at").nullable();
            table.big_integer("second_step_used").nullable();
            table.json("spare_codes").nullable();
        })
        .await?;

    // Tokens of whoever signs in through the identity provider end some time after they did,
    // which nobody wrote down so far. It counts from now, or their tokens would stop at once.
    let now = laravel::now().timestamp();
    db::query!(tx, "UPDATE users SET signed_in_at = {now} WHERE provider IS NOT NULL")
        .update()
        .await?;

    tx.schema()
        .create("invitations", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").nullable().constrained().cascade_on_delete();
            table.string("email");
            table.string("role").length(32);
            table.string("state").length(16);
            table.foreign_id("asked_by_id").references("users").cascade_on_delete();
            table
                .foreign_id("approved_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("link_hash").length(64).nullable().unique();
            table
                .foreign_id("link_made_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("code_hash").length(64).nullable();
            table.integer("wrong_codes").default(0);
            table.timestamp("expires_at");
            table.timestamps();

            table.index(["organization_id", "state"]);
        })
        .await?;

    tx.schema()
        .alter("projects", |table| {
            table.boolean("limited").default(false);
        })
        .await?;
    tx.schema()
        .create("project_people", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.timestamps();

            table.unique(["project_id", "user_id"]);
        })
        .await?;

    tx.schema()
        .alter("api_tokens", |table| {
            table.timestamp("expires_at").nullable();
        })
        .await?;
    let end = (laravel::now() + OLD_TOKENS_DAYS.days()).timestamp();
    db::query!(tx, "UPDATE api_tokens SET expires_at = {end}")
        .update()
        .await?;

    tx.schema()
        .alter("model_routes", |table| {
            table.boolean("in_force").default(true);
            table.json("asked").nullable();
            table
                .foreign_id("asked_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
        })
        .await
}
