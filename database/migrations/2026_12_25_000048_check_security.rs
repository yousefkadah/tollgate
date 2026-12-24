use laravel::db::Transaction;

/// The security lists a run was told and its change touches, what a check was asked, and
/// check-ups of whole projects, which are kept like studies of their structure.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("security").nullable();
        })
        .await?;
    tx.schema()
        .alter("reviewer_runs", |table| {
            table.json("asked").nullable();
        })
        .await?;
    tx.schema()
        .alter("studies", |table| {
            table.string("kind").length(16).default("structure");
            table.json("asked").nullable();
        })
        .await?;
    tx.schema()
        .alter("suggestions", |table| {
            table.string("point").length(64).nullable();
            table.string("weight").length(16).nullable();
        })
        .await?;
    Ok(())
}
