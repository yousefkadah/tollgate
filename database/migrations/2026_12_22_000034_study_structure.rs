use laravel::db::Transaction;

/// What the person's Claude Code found about how projects are built, and what it suggests.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("studies", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table
                .foreign_id("requested_by_id")
                .references("users")
                .cascade_on_delete();
            table.json("projects");
            table.text("answer").nullable();
            table.text("failure").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("suggestions", |table| {
            table.id();
            table.foreign_id("study_id").constrained().cascade_on_delete();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.string("title");
            table.text("why");
            table.text("change");
            table.string("size");
            table.json("places");
            table.string("state");
            table.string("reason").nullable();
            table
                .foreign_id("agent_run_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table
                .foreign_id("decided_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("decided_at").nullable();
            table.timestamps();
        })
        .await
}
