use laravel::db::Transaction;

/// A change may need more than one approval, so a candidate takes one per person
/// rather than one in all.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("approvals", |table| {
            table.unique(["agent_run_id", "candidate_hash", "approver_id"]);
        })
        .await?;
    tx.schema()
        .alter("approvals", |table| {
            table.drop_unique(["agent_run_id", "candidate_hash"]);
        })
        .await
}
