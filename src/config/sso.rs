use laravel::config::Section;

/// Single sign-on through an OpenID Connect identity provider that sends each person's groups
/// (Okta, Keycloak, Auth0 and the like). Off until the three endpoints and the `SSO_CLIENT_ID`
/// and `SSO_CLIENT_SECRET` variables are set. Microsoft is set up on the People page instead.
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
    /// How many hours a sign-in through the identity provider holds. Then the person is sent
    /// there again, so someone removed there is out within that time.
    #[env("TOLLGATE_SSO_HOURS", default = 12)]
    pub hours: u64,
    /// Whether accounts that never came through the identity provider may still sign in with
    /// their password while single sign-on is on. Beside Microsoft, whether someone new may
    /// still get one.
    #[env("TOLLGATE_PASSWORD_SIGN_IN", default = true)]
    pub passwords: bool,
}

impl Sso {
    /// How long a sign-in holds. At least an hour: with none, nobody would ever be in.
    pub fn holds_for(&self) -> u64 {
        self.hours.max(1)
    }

    /// Whether people join the organization with this slug through single sign-on.
    pub fn speaks_for(&self, slug: &str) -> bool {
        self.enabled() && self.organization.as_deref().map(str::trim) == Some(slug)
    }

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
