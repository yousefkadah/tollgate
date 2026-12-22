use laravel::db::Transaction;

/// Which projects use which, so a change to one says what else it may touch.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("project_uses", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table
                .foreign_id("used_project_id")
                .references("projects")
                .cascade_on_delete();
            table.string("how").nullable();
            table.timestamps();

            table.unique(["project_id", "used_project_id"]);
        })
        .await
}
