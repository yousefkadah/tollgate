use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.integer("attempt").default(1);
            // At most one next attempt answers a run sent back.
            table
                .foreign_id("previous_run_id")
                .nullable()
                .unique()
                .references("agent_runs")
                .null_on_delete();
            table.text("notes").nullable();
        })
        .await
}
