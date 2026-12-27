use laravel::db::Transaction;

/// A try at showing the bug a run fixes: the steps with what came out on the code before its
/// change and with it, or why there are none.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("proofs", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.string("agent").length(32);
            table.json("proof").nullable();
            table.text("why_not").nullable();
            table.timestamps();

            table.index("agent_run_id");
        })
        .await
}
