use laravel::db::Transaction;

/// What each person wants to hear about, and where, and the Slack, Teams and webhook
/// channels an organization or team shares. Addresses and secrets are stored encrypted.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("notification_settings", |table| {
            table.id();
            table.foreign_id("user_id").unique().constrained().cascade_on_delete();
            table.json("choices");
            table.text("slack_webhook").nullable();
            table.text("teams_webhook").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("notification_channels", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("kind").length(16);
            table.string("name").length(100);
            table.string("team").length(100).nullable();
            table.text("url");
            table.text("secret").nullable();
            table.string("hint").length(255);
            table.json("events");
            table.foreign_id("created_by_id").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await
}
