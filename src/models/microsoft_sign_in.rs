use laravel::model::model;
use laravel::time::Timestamp;

/// The company's own Microsoft, whose people sign in here with their work account. It takes no
/// secret: both IDs are public, and Microsoft signs what it says.
#[model]
pub struct MicrosoftSignIn {
    pub id: u64,
    pub organization_id: u64,
    /// The ID of the company at Microsoft.
    pub tenant_id: String,
    /// The domain the company was found by.
    pub domain: String,
    /// The ID Tollgate has as an app in the company's Microsoft.
    pub client_id: String,
    /// Since when it is on: someone in charge came back from Microsoft with it.
    pub works_since: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
