use laravel::db::Transaction;

/// What became of each proposal's signal after its change merged.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("improvements", |table| {
            table.string("outcome").length(16).nullable();
            table.timestamp("followed_up_at").nullable();
            table.timestamp("came_back_at").nullable();
            table.big_integer("resolve_minutes_before").nullable();
            table.big_integer("resolve_minutes_after").nullable();
        })
        .await
}
