use laravel::config::Section;

/// Single sign-on through an OpenID Connect identity provider (Okta, Entra ID, Keycloak,
/// Auth0, Google Workspace and the like). Off until the three endpoints and the
/// `SSO_CLIENT_ID` and `SSO_CLIENT_SECRET` variables are set.
#[derive(Debug, Clone, Section)]
pub struct Sso {
    #[env("TOLLGATE_SSO_AUTHORIZE_URL")]
    pub authorize_url: Option<String>,
    #[env("TOLLGATE_SSO_TOKEN_URL")]
    pub token_url: Option<String>,
    #[env("TOLLGATE_SSO_USERINFO_URL")]
    pub userinfo_url: Option<String>,
    /// Space-separated scopes. Add `groups` for providers that need it to send groups.
    #[env("TOLLGATE_SSO_SCOPES", default = "openid profile email")]
    pub scopes: String,
    /// The slug of the organization people who sign in this way belong to.
    #[env("TOLLGATE_SSO_ORGANIZATION")]
    pub organization: Option<String>,
    /// The claim that lists the person's groups.
    #[env("TOLLGATE_SSO_GROUPS_CLAIM", default = "groups")]
    pub groups_claim: String,
    /// Which group grants which role, as `group=role` pairs separated by commas, most
    /// privileged first: `eng-leads=chief_engineer,security=rule_approver,eng=engineer`.
    /// The first pair whose group the person is in decides their role.
    #[env("TOLLGATE_SSO_ROLES")]
    pub roles: Option<String>,
}

impl Sso {
    pub fn enabled(&self) -> bool {
        [
            &self.authorize_url,
            &self.token_url,
            &self.userinfo_url,
            &self.organization,
        ]
        .iter()
        .all(|value| value.as_deref().is_some_and(|v| !v.trim().is_empty()))
    }
}
