use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("workers", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name").length(64);
            table.string("location").length(16);
            table.string("max_data_class").length(16);
            table.string("token_hash").length(64).unique();
            table.string("sandbox").length(32).nullable();
            table.timestamp("last_seen_at").nullable();
            table.timestamps();

            table.unique(["organization_id", "name"]);
        })
        .await?;

    tx.schema()
        .create("worker_jobs", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("kind").length(16);
            table.string("status").length(16);
            table.foreign_id("worker_id").nullable().references("workers").null_on_delete();
            table.string("sandbox").length(32).nullable();
            table.timestamp("claimed_at").nullable();
            table.timestamp("finished_at").nullable();
            table.json("result").nullable();
            table.timestamps();

            table.unique(["agent_run_id", "kind"]);
        })
        .await
}
