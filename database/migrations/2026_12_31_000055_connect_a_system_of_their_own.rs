use laravel::db::Transaction;

/// An organization has one tracker of its own, as it has one Jira.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.query(
        "CREATE UNIQUE INDEX integrations_own_system_once ON integrations (organization_id) \
         WHERE provider = 'own_system'",
    )
    .statement()
    .await?;
    Ok(())
}
