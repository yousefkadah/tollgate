use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("audit").nullable();
            table.timestamp("audited_at").nullable();
        })
        .await
}
