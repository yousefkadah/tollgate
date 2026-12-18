use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("rule_sets", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("level").length(16);
            table.string("team").nullable();
            table.foreign_id("project_id").nullable().constrained().cascade_on_delete();
            table.string("name");
            table.timestamps();
        })
        .await?;

    tx.schema()
        .create("rule_versions", |table| {
            table.id();
            table.foreign_id("rule_set_id").constrained().cascade_on_delete();
            table.integer("number");
            table.json("document");
            table.string("fingerprint").length(64);
            table.string("status").length(16);
            table.boolean("shadow").default(false);
            table.foreign_id("proposed_by_id").references("users");
            table.foreign_id("approved_by_id").nullable().references("users");
            table.timestamp("activated_at").nullable();
            table.timestamps();

            table.unique(["rule_set_id", "number"]);
            table.check(
                "rule_versions_second_approver_check",
                col("approved_by_id").is_null() | col("approved_by_id").ne(col("proposed_by_id")),
            );
        })
        .await
}
