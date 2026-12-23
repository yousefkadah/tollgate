use laravel::db::Transaction;

/// Runs whose tests another agent writes before their code, and the run of an earlier attempt
/// whose tests a later one keeps.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.boolean("tests_first").default(false);
        })
        .await?;
    tx.schema()
        .alter("team_plans", |table| {
            table.big_integer("tests_run_id").nullable();
        })
        .await?;
    Ok(())
}
