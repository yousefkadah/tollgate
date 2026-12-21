use laravel::db::{Transaction, col};

/// Someone alone in their organization may approve the rule version they proposed. The
/// version then says so, and the database keeps the mark true both ways: no own approval
/// without it, and none on an approval by someone else.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("rule_versions", |table| {
            table.boolean("self_approved").default(false);
        })
        .await?;
    tx.schema()
        .alter("rule_versions", |table| {
            table.drop_check("rule_versions_second_approver_check");
            table.check(
                "rule_versions_approver_check",
                (col("approved_by_id").is_null() & col("self_approved").eq(false))
                    | (col("approved_by_id").ne(col("proposed_by_id")) & col("self_approved").eq(false))
                    | (col("approved_by_id").eq(col("proposed_by_id")) & col("self_approved").eq(true)),
            );
        })
        .await
}
