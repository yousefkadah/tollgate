use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

/// A GitHub App that was made for an organization, until someone chooses the repositories
/// it may use. Its key is encrypted at rest and is never sent to a browser.
#[model]
pub struct GithubAppSetup {
    pub id: u64,
    pub organization_id: u64,
    pub app_id: String,
    /// The app's name in GitHub's addresses.
    pub slug: String,
    /// The GitHub account the app was made on, the only one it may be installed on.
    pub owner: String,
    #[serde(skip)]
    pub private_key: Encrypted<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
