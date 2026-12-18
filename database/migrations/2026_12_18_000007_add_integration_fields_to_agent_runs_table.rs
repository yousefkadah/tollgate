use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("ticket_source").nullable();
            table.json("review").nullable();
            table.json("delivery").nullable();
        })
        .await
}
