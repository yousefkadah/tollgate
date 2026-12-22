use laravel::db::Transaction;

/// The change in another project a run's change waits for, so the two merge in order.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.big_integer("follows_run_id").nullable();
            table.index("follows_run_id");
        })
        .await
}
