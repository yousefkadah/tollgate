use laravel::db::Transaction;

/// Following up on pull requests: what a delivered change's request was answered with, and
/// which delivered run's request a later attempt goes to.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("answers").nullable();
            table
                .foreign_id("updates_run_id")
                .nullable()
                .references("agent_runs")
                .null_on_delete();
        })
        .await
}
