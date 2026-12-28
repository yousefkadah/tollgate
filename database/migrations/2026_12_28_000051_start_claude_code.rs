use laravel::db::Transaction;

/// Each time a person starts their own Claude Code from a run's page: what they asked it, whether
/// they want it to stop, and why it did. And whether they would rather open it in a terminal.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("claude_sessions", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.foreign_id("started_by_id").references("users").cascade_on_delete();
            table.text("note").nullable();
            table.boolean("afresh").default(false);
            table.timestamp("began_at").nullable();
            table.timestamp("asked_to_stop_at").nullable();
            table.timestamp("ended_at").nullable();
            table.string("stopped").length(32).nullable();
            table.string("agent_title").nullable();
            table.text("detail").nullable();
            table.text("said").nullable();
            table.json("changed").nullable();
            table.timestamps();

            table.index("agent_run_id");
        })
        .await?;
    tx.schema()
        .alter("agent_runs", |table| {
            table.boolean("in_terminal").default(false);
        })
        .await
}
