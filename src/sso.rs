//! Signing in through the organization's identity provider, with roles from its groups.

use laravel::auth::social::{self, Driver, Profile, Tokens};
use serde_json::Value;

use crate::config::sso::Sso;
use crate::models::Role;

/// The name the provider is registered under; its credentials come from `SSO_CLIENT_ID`
/// and `SSO_CLIENT_SECRET`.
pub const PROVIDER: &str = "sso";

pub struct OpenIdConnect {
    authorize_url: String,
    token_url: String,
    userinfo_url: String,
    scopes: Vec<&'static str>,
}

impl OpenIdConnect {
    pub fn new(config: &Sso) -> OpenIdConnect {
        // Registered once at startup, so leaking the scope strings costs a few bytes once.
        let scopes = config
            .scopes
            .split_whitespace()
            .map(|scope| &*Box::leak(scope.to_string().into_boxed_str()))
            .collect();
        OpenIdConnect {
            authorize_url: config.authorize_url.clone().unwrap_or_default(),
            token_url: config.token_url.clone().unwrap_or_default(),
            userinfo_url: config.userinfo_url.clone().unwrap_or_default(),
            scopes,
        }
    }
}

impl Driver for OpenIdConnect {
    fn authorize_url(&self) -> String {
        self.authorize_url.clone()
    }

    fn token_url(&self) -> String {
        self.token_url.clone()
    }

    fn scopes(&self) -> &[&str] {
        &self.scopes
    }

    async fn user(&self, tokens: &Tokens<'_>) -> Result<Profile, social::Error> {
        tokens.user_info(self.userinfo_url.clone()).await
    }
}

/// The role the person's groups grant, from the first matching `group=role` pair.
/// Unknown roles in the configuration are ignored rather than guessed.
pub fn role_for(config: &Sso, claims: &Value) -> Option<Role> {
    let groups: Vec<&str> = match &claims[&config.groups_claim] {
        Value::Array(items) => items.iter().filter_map(Value::as_str).collect(),
        Value::String(single) => vec![single.as_str()],
        _ => Vec::new(),
    };
    config.roles.as_deref()?.split(',').find_map(|pair| {
        let (group, role) = pair.split_once('=')?;
        let role: Role = serde_json::from_value(Value::String(role.trim().to_string())).ok()?;
        groups.contains(&group.trim()).then_some(role)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn config(roles: &str) -> Sso {
        Sso {
            authorize_url: None,
            token_url: None,
            userinfo_url: None,
            scopes: "openid".into(),
            organization: Some("acme".into()),
            groups_claim: "groups".into(),
            roles: Some(roles.into()),
            hours: 12,
            passwords: true,
        }
    }

    #[test]
    fn the_first_matching_pair_decides() {
        let config = config("leads=chief_engineer, eng=engineer ,audit=auditor");
        assert_eq!(
            role_for(&config, &json!({ "groups": ["eng", "leads"] })),
            Some(Role::ChiefEngineer)
        );
        assert_eq!(role_for(&config, &json!({ "groups": ["eng"] })), Some(Role::Engineer));
        assert_eq!(role_for(&config, &json!({ "groups": "audit" })), Some(Role::Auditor));
        assert_eq!(role_for(&config, &json!({ "groups": ["sales"] })), None);
        assert_eq!(role_for(&config, &json!({})), None);
    }

    #[test]
    fn unknown_roles_grant_nothing() {
        let config = config("eng=admin,eng=superuser");
        assert_eq!(role_for(&config, &json!({ "groups": ["eng"] })), None);
    }
}
