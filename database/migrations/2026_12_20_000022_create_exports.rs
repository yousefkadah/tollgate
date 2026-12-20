use laravel::db::Transaction;

/// Where an organization's record is exported, the organization's own hash-chained
/// journal of rule and export changes, and how long exported objects stay locked.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .alter("organizations", |table| {
            table.big_integer("retention_days").nullable();
        })
        .await?;
    tx.schema()
        .create("organization_events", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.big_integer("seq");
            table.string("kind");
            table.long_text("payload");
            table.string("prev_hash").length(64);
            table.string("hash").length(64);
            table.timestamp("created_at").nullable();

            table.unique(["organization_id", "seq"]);
        })
        .await?;
    tx.schema()
        .create("export_destinations", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("kind").length(16);
            table.string("name").length(100);
            table.string("endpoint").length(2048);
            table.json("settings");
            // Encrypted: the collector's token or API key, or the bucket's secret key.
            table.text("credential").nullable();
            // Encrypted: the secret each HTTPS delivery is signed with.
            table.text("secret").nullable();
            // The last run event and organization event delivered, by ID.
            table.big_integer("run_event_cursor").default(0);
            table.big_integer("organization_event_cursor").default(0);
            table.big_integer("exported").default(0);
            table.big_integer("failures").default(0);
            table.text("last_error").nullable();
            table.timestamp("last_attempt_at").nullable();
            table.timestamp("last_success_at").nullable();
            table.timestamp("next_attempt_at").nullable();
            table.timestamp("claimed_until").nullable();
            table.foreign_id("created_by_id").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await
}
