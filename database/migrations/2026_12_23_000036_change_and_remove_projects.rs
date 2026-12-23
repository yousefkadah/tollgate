use laravel::db::Transaction;

/// When a project was removed, and the image each run started with, which its project may
/// have changed since.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("projects", |table| {
            table.timestamp("removed_at").nullable();
        })
        .await?;
    tx.schema()
        .alter("agent_runs", |table| {
            table.string("image").nullable();
        })
        .await?;
    tx.query(
        "UPDATE agent_runs SET image = (SELECT projects.image FROM projects WHERE projects.id = agent_runs.project_id)",
    )
    .statement()
    .await?;
    Ok(())
}
