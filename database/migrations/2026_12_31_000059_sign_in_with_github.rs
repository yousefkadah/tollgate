use laravel::db::Transaction;

/// The company's GitHub lets people in beside its Microsoft. Both go through an app the company
/// has there, so one table keeps those of either, a row for each app: the one in force, and the
/// one that is to take its place.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("sign_in_apps", |table| {
            table.id();
            table.foreign_id("organization_id").constrained().cascade_on_delete();
            table.string("door").length(20);
            table.string("company").length(40);
            table.string("named");
            table.string("client_id").length(100);
            table.text("client_secret").nullable();
            table.string("page_url").nullable();
            table.string("address").nullable();
            table.boolean("in_force").default(false);
            table
                .foreign_id("asked_by_id")
                .nullable()
                .references("users")
                .null_on_delete();
            table.timestamp("tried_at").nullable();
            table.timestamps();
            table.unique(["door", "in_force"]);
        })
        .await?;
    tx.query(
        "INSERT INTO sign_in_apps (organization_id, door, company, named, client_id, in_force, created_at, updated_at) \
         SELECT organization_id, 'microsoft', tenant_id, domain, client_id, TRUE, created_at, updated_at \
         FROM microsoft_sign_ins WHERE client_id IS NOT NULL",
    )
    .statement()
    .await?;
    tx.query(
        "INSERT INTO sign_in_apps (organization_id, door, company, named, client_id, in_force, asked_by_id, tried_at, \
         created_at, updated_at) \
         SELECT organization_id, 'microsoft', tenant_id, domain, asked_client_id, FALSE, asked_by_id, tried_at, \
         created_at, updated_at FROM microsoft_sign_ins WHERE asked_client_id IS NOT NULL",
    )
    .statement()
    .await?;
    tx.schema().drop("microsoft_sign_ins").await?;
    tx.schema()
        .alter("arrivals", |table| {
            table.string("door").length(20).default("microsoft");
            table.string("login").nullable();
        })
        .await
}
