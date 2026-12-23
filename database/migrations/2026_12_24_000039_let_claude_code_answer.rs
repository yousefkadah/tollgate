use laravel::db::Transaction;

/// Which of the helper's messages the person's own Claude Code handed in.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("helper_messages", |table| {
            table.boolean("by_claude_code").default(false);
        })
        .await?;
    Ok(())
}
