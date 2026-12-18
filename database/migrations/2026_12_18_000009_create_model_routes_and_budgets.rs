use laravel::db::{Transaction, col};

pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.big_integer("monthly_budget_cents").nullable();
        })
        .await?;

    tx.schema()
        .create("model_routes", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("name").length(64);
            table.string("provider").length(32);
            table.string("model").length(128);
            table.string("base_url").length(2048);
            table.big_integer("input_price");
            table.big_integer("output_price");
            table.string("max_data_class").length(16);
            table.string("credential").length(128);
            table.timestamps();

            table.unique(["organization_id", "name"]);
            table.check(
                "model_routes_prices_check",
                col("input_price").ge(0) & col("output_price").ge(0),
            );
        })
        .await?;

    tx.schema()
        .create("budgets", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("month").length(7);
            table.big_integer("limit_cents").nullable();
            table.big_integer("reserved_cents").default(0);
            table.big_integer("spent_cents").default(0);
            table.timestamps();

            table.unique(["organization_id", "month"]);
            table.check(
                "budgets_amounts_check",
                col("reserved_cents").ge(0) & col("spent_cents").ge(0),
            );
        })
        .await?;

    tx.schema()
        .alter("agent_runs", |table| {
            table.json("routing").nullable();
            table.string("budget_month").length(7).nullable();
            table.string("gateway_token_hash").length(64).nullable().unique();
            table.timestamp("settled_at").nullable();
        })
        .await?;

    tx.schema()
        .create("gateway_requests", |table| {
            table.id();
            table.foreign_id("agent_run_id").constrained().cascade_on_delete();
            table.string("method").length(8);
            table.string("path").length(255);
            table.string("model").length(128).nullable();
            table.integer("status");
            table.big_integer("input_tokens").nullable();
            table.big_integer("output_tokens").nullable();
            table.big_integer("cost_cents").nullable();
            table.string("refused").length(255).nullable();
            table.timestamps();

            table.index(["agent_run_id", "created_at"]);
        })
        .await
}
