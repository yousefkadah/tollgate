use laravel::db::Transaction;

/// An organization's policy repository, the drafts Tollgate reads from it, and the commit
/// a rule version was drafted at. A draft changes nothing: a person proposes it as a rule
/// version, which a second person approves as always.
pub async fn migrate(tx: &mut Transaction<'_>) -> laravel::Result<()> {
    tx.schema()
        .create("policy_repositories", |table| {
            table.id();
            table.foreign_id("organization_id").unique().constrained().cascade_on_delete();
            table.string("code_host").length(16);
            table.string("repo");
            table.string("branch");
            table.string("directory");
            table.string("last_commit").length(64).nullable();
            // Each rule set's file at the last commit read, by fingerprint.
            table.json("files");
            table.json("problems");
            table.text("error").nullable();
            table.timestamp("checked_at").nullable();
            table.foreign_id("linked_by_id").nullable().references("users").null_on_delete();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .create("rule_drafts", |table| {
            table.id();
            table.foreign_id("rule_set_id").constrained().cascade_on_delete();
            table.string("source_commit").length(64);
            table.string("path");
            table.json("document");
            table.string("fingerprint").length(64);
            table.string("status").length(16);
            table.foreign_id("rule_version_id").nullable().references("rule_versions").null_on_delete();
            table.timestamps();
        })
        .await?;
    tx.schema()
        .alter("rule_versions", |table| {
            table.string("policy_commit").length(64).nullable();
        })
        .await
}
