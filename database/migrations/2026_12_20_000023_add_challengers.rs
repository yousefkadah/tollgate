use laravel::db::Transaction;

/// What a build run drew when its rules named a challenger: which challenger, whether its
/// change went to it, and why not if it couldn't.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("challenger").nullable();
        })
        .await?;
    Ok(())
}
