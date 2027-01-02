use laravel::db::Transaction;

/// A wish that touches several projects is read by an agent, which plans tasks for it. A person
/// corrects the plan and says yes, and each task becomes a run once the ones before it are merged.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("wishes", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.foreign_id("asked_by_id").references("users").cascade_on_delete();
            table.text("words");
            table.json("ticket_source").nullable();
            table.json("files");
            table.json("projects");
            table.string("place");
            table.integer("readings").default(0);
            table.timestamp("asked_at");
            table.timestamp("began_at").nullable();
            table.timestamp("asked_to_stop_at").nullable();
            table.timestamp("ended_at").nullable();
            table.text("problem").nullable();
            table.text("said").nullable();
            table.text("answer").nullable();
            table.json("absent").nullable();
            table.json("chosen").nullable();
            table
                .foreign_id("started_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.string("agent").nullable();
            table.timestamp("started_at").nullable();
            table.timestamp("finished_at").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("wish_tasks", |table| {
            table.id();
            table.foreign_id("wish_id").constrained().cascade_on_delete();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.integer("number");
            table.string("title");
            table.text("task");
            table.json("waits_for");
            table
                .foreign_id("agent_run_id")
                .nullable()
                .constrained()
                .null_on_delete();
            table.timestamp("claimed_at").nullable();
            table.text("problem").nullable();
            table.timestamp("merged_at").nullable();
            table.timestamp("left_out_at").nullable();
            table.timestamps();
            table.unique(["wish_id", "number"]);
        })
        .await?;
    tx.schema()
        .alter("studies", |table| {
            table.foreign_id("wish_id").nullable().constrained().cascade_on_delete();
        })
        .await
}
