use laravel::db::Transaction;

/// Runs whose task a team of agents shares: how the task is split, and the runs that each do
/// a part.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("agent_runs", |table| {
            table.boolean("team").default(false);
            table.boolean("carries_on").default(false);
            table.integer("team_part").nullable();
            table.big_integer("team_run_id").nullable();
            table.unique(["team_run_id", "team_part"]);
        })
        .await?;
    tx.schema()
        .create("team_plans", |table| {
            table.id();
            table.foreign_id("agent_run_id").unique().constrained().cascade_on_delete();
            table.boolean("see_first").default(true);
            table.text("answer").nullable();
            table.json("plan").nullable();
            table.text("failure").nullable();
            table.boolean("changed").default(false);
            table.foreign_id("started_by_id").nullable().references("users");
            table.timestamp("started_at").nullable();
            table.integer("joined_steps").default(0);
            table.string("tree_hash").length(64).nullable();
            table.timestamps();
        })
        .await?;
    Ok(())
}
