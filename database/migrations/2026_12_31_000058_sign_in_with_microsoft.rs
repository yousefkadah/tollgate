use laravel::db::Transaction;

/// The company's own Microsoft, whose accounts sign in here, and whoever came from there and
/// waits for a role.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("microsoft_sign_ins", |table| {
            table.id();
            table
                .foreign_id("organization_id")
                .unique()
                .constrained()
                .cascade_on_delete();
            table.string("tenant_id").length(36);
            table.string("domain");
            table.string("client_id").length(36).nullable();
            table.string("asked_client_id").length(36).nullable();
            table
                .foreign_id("asked_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("tried_at").nullable();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("arrivals", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("identity").length(80).unique();
            table.string("name");
            table.string("email");
            table.boolean("guest").default(false);
            table.timestamp("seen_at");
            table.timestamp("turned_away_at").nullable();
            table.timestamps();
        })
        .await?;
    // It goes with whoever it is for, so it never turns into an invitation for an address.
    tx.schema()
        .alter("invitations", |table| {
            table
                .foreign_id("arrival_id")
                .nullable()
                .references("arrivals")
                .cascade_on_delete();
        })
        .await
}
