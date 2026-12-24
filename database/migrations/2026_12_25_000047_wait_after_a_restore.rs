use laravel::db::Transaction;

/// When this Tollgate was put back from a backup, and who said that it may go on by itself.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("restorations", |table| {
            table.id();
            table.string("version").length(32);
            table.timestamp("made_at");
            table.foreign_id("went_on_by_id").nullable().references("users").null_on_delete();
            table.timestamp("went_on_at").nullable();
            table.timestamps();
        })
        .await
}
