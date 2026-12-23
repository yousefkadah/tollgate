use laravel::db::Transaction;

/// The paths a run's source links to other repositories at, which its copy leaves out.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("submodules").nullable();
        })
        .await?;
    Ok(())
}
