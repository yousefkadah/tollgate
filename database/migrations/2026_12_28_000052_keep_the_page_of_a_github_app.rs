use laravel::db::Transaction;

/// Where an app is on GitHub, since a company can have a GitHub of its own.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("github_app_setups", |table| {
            table.text("page_url").nullable();
        })
        .await
}
