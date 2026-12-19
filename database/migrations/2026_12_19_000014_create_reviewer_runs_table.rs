use laravel::db::Transaction;

/// One AI reviewer's pass over one run's verified change, with its own gateway token
/// and budget, and what it answered. Gateway requests say which reviewer sent them.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("reviewer_runs", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.string("name").length(32);
            table.string("agent").length(32);
            table.string("tree").length(64);
            table.string("route").nullable();
            table.string("budget_month").length(7).nullable();
            table.big_integer("budget_reserved_cents").default(0);
            table.big_integer("budget_spent_cents").default(0);
            table.string("gateway_token_hash").length(64).nullable().unique();
            table.timestamp("settled_at").nullable();
            table.string("sandbox").length(32).nullable();
            table.string("exit").length(32).nullable();
            table.big_integer("duration_ms").nullable();
            table.text("answer").nullable();
            table.text("failure").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();

            table.unique(["agent_run_id", "name"]);
        })
        .await?;
    tx.schema()
        .alter("gateway_requests", |table| {
            table
                .foreign_id("reviewer_run_id")
                .nullable()
                .references("reviewer_runs")
                .null_on_delete();
        })
        .await
}
