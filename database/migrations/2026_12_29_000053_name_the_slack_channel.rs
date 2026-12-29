use laravel::db::Transaction;

/// What a person's Slack channel is called, where they chose it at Slack.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("notification_settings", |table| {
            table.text("slack_channel").nullable();
        })
        .await
}
