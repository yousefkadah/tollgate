use laravel::db::Transaction;

/// People's own ChatGPT plans: who connected one, which runs it paid for and how many
/// tokens each of their calls used.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("chatgpt_accounts", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            // What OpenAI issued to this person's registration, kept to sign in again.
            table.string("client_id");
            table.string("subject");
            table.string("host_id").length(64);
            table.string("email").nullable();
            // Encrypted, and gone once the person disconnects.
            table.text("access_token").nullable();
            table.text("refresh_token").nullable();
            table.timestamp("expires_at").nullable();
            table.timestamp("connected_at").nullable();
            table.big_integer("weekly_token_limit").nullable();
            table.text("notice").nullable();
            table.timestamps();

            table.unique("user_id");
        })
        .await?;
    tx.schema()
        .alter("model_routes", |table| {
            // The most tokens one run may use on a person's own plan.
            table.big_integer("run_token_limit").nullable();
        })
        .await?;
    tx.schema()
        .alter("agent_runs", |table| {
            // Set when the requester's own plan pays for the run's calls.
            table.big_integer("plan_token_limit").nullable();
        })
        .await?;
    tx.schema()
        .alter("reviewer_runs", |table| {
            table.big_integer("plan_token_limit").nullable();
        })
        .await?;
    tx.schema()
        .alter("gateway_requests", |table| {
            // Whose plan paid, and the tokens counted against it.
            table
                .foreign_id("plan_user_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.big_integer("plan_tokens").nullable();
            table.index(["plan_user_id", "created_at"]);
        })
        .await
}
