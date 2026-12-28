use laravel::crypt::Encrypted;
use laravel::model::model;
use laravel::time::Timestamp;

use crate::integrations::github_app::GITHUB;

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
    /// The app's own page at the GitHub that made it. None on github.com, for one made
    /// before Tollgate kept it.
    pub page_url: Option<String>,
    #[serde(skip)]
    pub private_key: Encrypted<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl GithubAppSetup {
    /// The GitHub it was made at: everyone's, or a company's own.
    pub fn server(&self) -> String {
        let page = self.page_url.as_deref().unwrap_or(GITHUB);
        page.split('/').take(3).collect::<Vec<_>>().join("/")
    }

    /// The page where the person chooses the repositories it may use.
    pub fn install_url(&self) -> String {
        match &self.page_url {
            Some(page) => format!("{page}/installations/new"),
            None => format!("{GITHUB}/apps/{}/installations/new", self.slug),
        }
    }
}
