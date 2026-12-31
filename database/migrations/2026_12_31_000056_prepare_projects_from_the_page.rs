use laravel::db::Transaction;

/// A person's own Claude Code works out how a project is checked, started from the page. It may
/// read a repository on a code host that is in no folder here, through a connected account.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("project_suggestions", |table| {
            table.text("folder").nullable().change();
            table.foreign_id("integration_id").nullable().constrained().null_on_delete();
        })
        .await?;
    tx.schema()
        .create("preparations", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("asked_by_id").references("users").cascade_on_delete();
            table.string("name");
            table.string("branch");
            table.text("folder").nullable();
            table.string("code_host").nullable();
            table.string("host_repo").nullable();
            table.foreign_id("integration_id").nullable().constrained().null_on_delete();
            table
                .foreign_id("project_suggestion_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.integer("attempt");
            table.timestamp("began_at").nullable();
            table.timestamp("asked_to_stop_at").nullable();
            table.timestamp("ended_at").nullable();
            table.text("problem").nullable();
            table.text("said").nullable();
            table.timestamps();
        })
        .await
}
