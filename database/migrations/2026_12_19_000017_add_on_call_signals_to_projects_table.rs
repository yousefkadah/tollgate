use laravel::db::Transaction;

/// Which PagerDuty service and which Datadog monitors each project reads, to propose
/// alerts and runbooks.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("projects", |table| {
            table.string("pagerduty_service").length(32).nullable();
            table.string("datadog_monitor_tag").length(200).nullable();
        })
        .await
}
