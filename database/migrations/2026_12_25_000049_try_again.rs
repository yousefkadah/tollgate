use laravel::db::Transaction;

/// The run that was turned back and whose task a person tries again with this one.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.big_integer("tries_again_run_id").nullable();
            table.index("tries_again_run_id");
        })
        .await
}
