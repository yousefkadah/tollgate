use laravel::db::Transaction;

/// The run whose report another one was started from, and which of its points.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.big_integer("report_run_id").nullable();
            table.json("report_points").nullable();
            table.index("report_run_id");
        })
        .await
}
