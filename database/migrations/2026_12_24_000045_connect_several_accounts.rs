use laravel::db::Transaction;

/// An organization connects several accounts of one code host, and each project and the
/// rules' repository say which one they go through. Trackers and signals are still
/// connected once.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("integrations", |table| {
            table.drop_unique(["organization_id", "provider"]);
            table.index(["organization_id", "provider"]);
        })
        .await?;
    tx.query(
        "CREATE UNIQUE INDEX integrations_connected_once ON integrations (organization_id, provider) \
         WHERE provider IN ('jira', 'linear', 'sentry', 'pagerduty', 'datadog')",
    )
    .statement()
    .await?;
    // Until now each host had one connection at most, and everything there used it.
    tx.schema()
        .alter("projects", |table| {
            table.foreign_id("integration_id").nullable().constrained().null_on_delete();
            table.string("waits_on").nullable();
        })
        .await?;
    tx.query(
        "UPDATE projects SET integration_id = (SELECT integrations.id FROM integrations \
         WHERE integrations.organization_id = projects.organization_id \
         AND integrations.provider = projects.code_host)",
    )
    .statement()
    .await?;
    tx.schema()
        .alter("policy_repositories", |table| {
            table.foreign_id("integration_id").nullable().constrained().null_on_delete();
            table.string("waits_on").nullable();
        })
        .await?;
    tx.query(
        "UPDATE policy_repositories SET integration_id = (SELECT integrations.id FROM integrations \
         WHERE integrations.organization_id = policy_repositories.organization_id \
         AND integrations.provider = policy_repositories.code_host)",
    )
    .statement()
    .await?;
    Ok(())
}
