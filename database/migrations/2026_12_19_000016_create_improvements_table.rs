use laravel::db::Transaction;

/// Improvements proposed from production signals, which Sentry project each project
/// reads, and which kind of proposal a run came from.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("improvements", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("kind").length(16);
            table.string("provider").length(32);
            table.string("external_id").length(64);
            table.string("reference").length(64);
            table.string("url").length(2048);
            table.string("title").length(255);
            table.text("task");
            table.json("hidden");
            table.string("digest").length(64);
            table.string("state").length(16);
            table.foreign_id("agent_run_id").nullable().references("agent_runs").null_on_delete();
            table.foreign_id("decided_by_id").nullable().references("users").null_on_delete();
            table.timestamp("decided_at").nullable();
            table.timestamps();

            table.unique(["project_id", "provider", "external_id"]);
        })
        .await?;
    tx.schema()
        .alter("projects", |table| {
            table.string("sentry_project").length(100).nullable();
        })
        .await?;
    tx.schema()
        .alter("agent_runs", |table| {
            table.string("improvement").length(16).nullable();
        })
        .await
}
