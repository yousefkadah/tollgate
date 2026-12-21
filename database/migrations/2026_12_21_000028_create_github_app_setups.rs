use laravel::db::Transaction;

/// A GitHub App made for an organization that is not on any repository yet. Its key moves
/// to the integration once it is, so what worked before keeps working until then.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("github_app_setups", |table| {
            table.id();
            table
                .foreign_id("organization_id")
                .unique()
                .constrained()
                .cascade_on_delete();
            table.string("app_id").length(32);
            table.string("slug").length(100);
            table.string("owner").length(100);
            table.text("private_key");
            table.timestamps();
        })
        .await
}
