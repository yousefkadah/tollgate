use laravel::db::Transaction;

/// What people call the PagerDuty service a project hears from, whose ID says nothing to them,
/// and where each proposal came from. A project can hear from somewhere else by the time a
/// proposal is followed up. Until now that went by what the project hears from.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("projects", |table| {
            table.text("pagerduty_service_name").nullable();
        })
        .await?;
    tx.schema()
        .alter("improvements", |table| {
            table.text("place").nullable();
        })
        .await?;
    tx.query(
        "UPDATE improvements SET place = (SELECT CASE improvements.provider \
         WHEN 'pagerduty' THEN projects.pagerduty_service ELSE projects.datadog_monitor_tag END \
         FROM projects WHERE projects.id = improvements.project_id) \
         WHERE provider IN ('pagerduty', 'datadog')",
    )
    .statement()
    .await?;
    Ok(())
}
