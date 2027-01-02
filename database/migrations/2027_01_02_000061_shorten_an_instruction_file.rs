use laravel::db::Transaction;

/// The instruction file a run shortens.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.string("shortens").nullable();
        })
        .await
}
