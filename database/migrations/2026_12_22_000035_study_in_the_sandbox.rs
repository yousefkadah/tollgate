use laravel::db::Transaction;

/// The run that does a study in the sandbox, where the rules name an agent for it.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("studies", |table| {
            table.big_integer("agent_run_id").nullable();
            table.index("agent_run_id");
        })
        .await
}
