use laravel::db::Transaction;

/// What runs learned about a project, what later runs said of it, and what each run was told.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("lessons", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("agent_run_id").nullable().references("agent_runs").null_on_delete();
            table.foreign_id("part_run_id").nullable().references("agent_runs").null_on_delete();
            table.text("text");
            table.text("path").nullable();
            table.string("state").length(16);
            table.boolean("edited").default(false);
            table.foreign_id("written_by_id").nullable().references("users").null_on_delete();
            table.foreign_id("decided_by_id").nullable().references("users").null_on_delete();
            table.timestamp("decided_at").nullable();
            table.timestamps();

            table.index(["project_id", "state"]);
            table.index(["agent_run_id"]);
        })
        .await?;
    tx.schema()
        .create("lesson_doubts", |table| {
            table.id();
            table.foreign_id("lesson_id").constrained().cascade_on_delete();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.foreign_id("part_run_id").nullable().references("agent_runs").null_on_delete();
            table.text("why");
            table.timestamps();
        })
        .await?;
    tx.schema()
        .alter("agent_runs", |table| {
            table.json("lessons").nullable();
        })
        .await?;
    Ok(())
}
