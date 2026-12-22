use laravel::db::Transaction;

/// Runs Tollgate starts by itself: why each one began, what failed before it, which
/// projects have their marked tickets watched and in whose name, and the tickets found.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.string("by_itself").nullable();
            table.text("failed_checks").nullable();
        })
        .await?;

    tx.schema()
        .create("ticket_watches", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("started_by_id").references("users").cascade_on_delete();
            table.string("provider");
            table.string("place");
            table.string("agent");
            table.timestamp("checked_at").nullable();
            table.text("problem").nullable();
            table.timestamps();

            table.unique("project_id");
        })
        .await?;

    tx.schema()
        .create("marked_tickets", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("provider");
            table.string("reference");
            table.text("url");
            table.text("title");
            table.string("state");
            table.text("reason").nullable();
            table.foreign_id("agent_run_id").nullable().constrained().null_on_delete();
            table.timestamps();

            table.unique(["project_id", "provider", "reference"]);
        })
        .await
}
