use laravel::db::Transaction;

/// The five-hour limit of a person's Claude plan beside the weekly one, and until when they
/// were last told that one of them is reached.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("claude_accounts", |table| {
            table.integer("five_hour_limit_percent").nullable();
            table.integer("five_hour_used_percent").nullable();
            table.timestamp("five_hour_resets_at").nullable();
            table.timestamp("told_until").nullable();
        })
        .await?;
    Ok(())
}
