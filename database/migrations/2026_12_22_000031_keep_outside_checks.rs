use laravel::db::Transaction;

/// The checks other services ran on a delivered change's pull request.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("outside").nullable();
        })
        .await
}
