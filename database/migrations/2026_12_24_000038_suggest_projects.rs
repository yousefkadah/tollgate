use laravel::db::Transaction;

/// Projects the owner's own Claude Code prepared, waiting to be read and added.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("project_suggestions", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.integer("position");
            table.text("folder");
            table.string("name");
            table.text("about");
            table.text("why_here").nullable();
            table.string("branch");
            table.string("code_host").nullable();
            table.string("host_repo").nullable();
            table.text("dockerfile").nullable();
            table.string("image").nullable();
            table.json("document");
            table.json("watch_out");
            table.json("uses");
            table.json("trial").nullable();
            table.string("doing").nullable();
            table.foreign_id("project_id").nullable().constrained().null_on_delete();
            table.timestamps();
        })
        .await
}
