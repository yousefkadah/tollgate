use laravel::db::Transaction;

/// What people and the setup helper said to each other, and every call the helper made.
/// The calls stay when a person starts a new conversation, since their plan or the
/// organization paid for them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("helper_messages", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // One conversation, from one "Start over" to the next.
            table.string("talk").length(36);
            table.boolean("from_person");
            table.text("text");
            // What the model asked to fill in, and what Tollgate made of it.
            table.json("suggestion").nullable();
            table.json("draft").nullable();
            table.text("refused").nullable();
            table.timestamps();

            table.index(["user_id", "organization_id"]);
        })
        .await?;
    tx.schema()
        .create("helper_calls", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.string("talk").length(36);
            table.string("route");
            table.string("model");
            table.integer("status");
            table.big_integer("input_tokens").nullable();
            table.big_integer("output_tokens").nullable();
            // What was held of the month's budget, and then what the call cost.
            table.string("month").length(7).nullable();
            table.big_integer("held_cents").default(0);
            table.big_integer("cost_cents").nullable();
            // Set when the person's own plan paid.
            table.big_integer("plan_tokens").nullable();
            table.timestamps();

            table.index(["user_id", "created_at"]);
            table.index(["organization_id", "status"]);
        })
        .await
}
