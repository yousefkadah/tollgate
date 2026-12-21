use laravel::db::Transaction;

/// How much of their Claude plan's week each person has used, as their own Claude Code
/// reported it, and the share at which it stops for Tollgate. Nothing about their sign-in.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("claude_accounts", |table| {
            table.id();
            table.foreign_id("user_id").constrained().cascade_on_delete();
            table.integer("week_limit_percent").nullable();
            table.integer("week_used_percent").nullable();
            table.timestamp("week_resets_at").nullable();
            table.timestamp("reported_at").nullable();
            table.timestamps();

            table.unique("user_id");
        })
        .await
}
