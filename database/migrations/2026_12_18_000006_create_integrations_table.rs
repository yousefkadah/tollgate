use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("integrations", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("provider").length(32);
            table.json("settings");
            table.text("token").nullable();
            table.timestamps();

            table.unique(["organization_id", "provider"]);
        })
        .await
}
