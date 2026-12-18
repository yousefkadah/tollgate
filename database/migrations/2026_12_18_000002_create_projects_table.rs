use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("projects", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name");
            table.string("team").nullable();
            table.string("code_host").length(32);
            table.string("repo");
            table.string("default_branch");
            table.string("data_class").length(32);
            table.string("image");
            table.json("agent_command");
            table.timestamps();

            table.unique(["organization_id", "name"]);
        })
        .await
}
