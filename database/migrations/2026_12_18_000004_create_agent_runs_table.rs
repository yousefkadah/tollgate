use laravel::db::Transaction;

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("agent_runs", |table| {
            table.id();
            table.foreign_id("project_id").constrained().cascade_on_delete();
            table.foreign_id("requested_by_id").references("users");
            table.text("ticket");
            table.string("mode").length(16);
            table.string("status").length(32);
            table.json("rule_version_ids");
            table.string("agent");
            table.string("route").nullable();
            table.string("base_ref");
            table.string("base_commit").length(64).nullable();
            table.string("seal_hash").length(64).nullable();
            table.json("changes").nullable();
            table.json("violations").nullable();
            table.binary("patch").nullable();
            table.string("patch_hash").length(64).nullable();
            table.string("patch_tree").length(64).nullable();
            table.json("report").nullable();
            table.string("report_hash").length(64).nullable();
            table.string("rules_fingerprint").length(64).nullable();
            table.string("candidate_hash").length(64).nullable();
            table.text("findings").nullable();
            table.text("failure").nullable();
            table.big_integer("budget_reserved_cents").default(0);
            table.big_integer("budget_spent_cents").default(0);
            table.uuid("workflow_run_id").nullable();
            table.timestamps();

            table.index(["project_id", "created_at"]);
        })
        .await?;

    tx.schema()
        .create("run_events", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.big_integer("seq");
            table.string("kind");
            table.long_text("payload");
            table.string("prev_hash").length(64);
            table.string("hash").length(64);
            table.timestamp("created_at").nullable();

            table.unique(["agent_run_id", "seq"]);
        })
        .await?;

    tx.schema()
        .create("approvals", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.foreign_id("approver_id").references("users");
            table.string("candidate_hash").length(64);
            table.timestamp("created_at").nullable();

            table.unique(["agent_run_id", "candidate_hash"]);
        })
        .await
}
