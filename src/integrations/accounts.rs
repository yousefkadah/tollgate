//! Which of an organization's accounts something goes through. It can connect several of
//! one code host, such as a person's own GitHub and their company's.
//!
//! A project's code goes through the account the project names and no other: one that was
//! disconnected isn't replaced by whatever else is connected, and the trust core checks
//! that the account may carry the repository at all. A ticket is only read and commented
//! on, so it goes through the account that owns its repository, or else the project's.

use serde_json::Value;
use tollgate_core::connect::{self, Account, Mismatch, Repository};

use super::{Connection, place_of, sign_in};
use crate::models::{CodeHost, Integration, PolicyRepository, Project, Provider};

/// Whose account a connection's `settings` are for, once its service said so.
pub fn account_in(settings: &Value) -> Option<&str> {
    ["account", "who"]
        .into_iter()
        .filter_map(|key| settings[key].as_str())
        .find(|name| !name.trim().is_empty())
}

/// The server a connection with `settings` is on, in one spelling.
pub fn server_in(provider: Provider, settings: &Value) -> String {
    Connection::new(provider, settings, None).web_url.to_lowercase()
}

impl Integration {
    /// Whose account it is, as its service names it. None until the service said so.
    pub fn account(&self) -> Option<&str> {
        account_in(&self.settings)
    }

    /// The server it is on, such as `https://github.com` or a company's own.
    pub fn server(&self) -> String {
        server_in(self.provider, &self.settings)
    }

    /// Its account's name for people, with the server where that is a company's own: the
    /// same name on two servers is two accounts. The service's name before it is known.
    pub fn named(&self) -> String {
        let Some(account) = self.account() else {
            return self.provider.label().to_string();
        };
        let server = self.server();
        // On Azure DevOps the server's address ends with the account.
        match self.provider {
            Provider::AzureDevops => account.to_string(),
            provider if server == provider.default_url() => account.to_string(),
            _ => format!("{account} on {}", server.trim_start_matches("https://")),
        }
    }

    /// [`Self::named`], if its name is known.
    pub fn called(&self) -> Option<String> {
        self.account().map(|_| self.named())
    }

    /// Whether `name` means it: its account's name, or that with the server.
    pub fn goes_by(&self, name: &str) -> bool {
        let is = |one: &str| one.eq_ignore_ascii_case(name.trim());
        self.account().is_some_and(is) || is(&self.named())
    }

    /// Whether the trust core lets it carry the code of `repo` on `host` for an organization.
    pub fn carries(&self, organization_id: u64, host: CodeHost, repo: &str) -> Result<(), Mismatch> {
        let service = |provider: Option<Provider>| provider.map_or("", Provider::service);
        connect::carries(
            &Account {
                organization: self.organization_id,
                host: service(Some(self.provider)),
                // Such a one carries nothing until its account has a name. What a token
                // reaches, its host decides.
                only: self.is_for_one_account().then(|| self.account().unwrap_or_default()),
            },
            &Repository {
                organization: organization_id,
                host: service(host.provider()),
                path: repo,
            },
        )
    }

    /// Whether it is for its own account's repositories only: an app is on one account, and who
    /// signed in to Bitbucket chose one of the workspaces they are in.
    fn is_for_one_account(&self) -> bool {
        let chose = self.provider == Provider::Bitbucket && sign_in::is_one(&self.settings);
        chose || self.settings["app_id"].is_string()
    }

    /// Whether `repo` belongs to an account of its name. On another server that is somebody
    /// else's, and which server a repository is on its path doesn't say.
    pub fn owns(&self, repo: &str) -> bool {
        // A path on Azure DevOps starts with a project, which any organization can have.
        if self.provider == Provider::AzureDevops {
            return false;
        }
        let owner = repo.split_once('/').map(|(owner, _)| owner);
        owner
            .zip(self.account())
            .is_some_and(|(owner, account)| owner.eq_ignore_ascii_case(account))
    }
}

/// The accounts among `connected` that something at `repo` on `provider` could go through:
/// the only one, or those that own it, or else all of them for a person to choose from.
pub fn candidates<'a>(connected: &'a [Integration], provider: Provider, repo: Option<&str>) -> Vec<&'a Integration> {
    let there: Vec<&Integration> = connected.iter().filter(|one| one.provider == provider).collect();
    let owners: Vec<&Integration> = there
        .iter()
        .copied()
        .filter(|one| repo.is_some_and(|repo| one.owns(repo)))
        .collect();
    if owners.is_empty() { there } else { owners }
}

/// Which account of [`candidates`] is meant, if only one can be. `Err` says why not, ending
/// with `what_to_do`.
pub fn meant<'a>(
    connected: &'a [Integration],
    provider: Provider,
    repo: Option<&str>,
    what_to_do: &str,
) -> Result<&'a Integration, String> {
    let there = candidates(connected, provider, repo);
    match there.as_slice() {
        [] if provider == Provider::OwnSystem => {
            Err(format!("Connect {} on the Integrations page first.", provider.within()))
        }
        [] => Err(format!("Set up the {} integration first.", provider.label())),
        [only] => Ok(only),
        [_, others @ ..] => {
            let two = others.len() == 1;
            let owns = match repo {
                Some(repo) if there[0].owns(repo) && two => format!(", and both own {repo}"),
                Some(repo) if there[0].owns(repo) => format!(", and each of them owns {repo}"),
                Some(repo) if provider != Provider::AzureDevops && two => format!(", and neither owns {repo}"),
                Some(repo) if provider != Provider::AzureDevops => format!(", and none of them owns {repo}"),
                _ => String::new(),
            };
            Err(format!(
                "{} are connected to {}{owns}. {what_to_do}",
                listed(&there),
                provider.label()
            ))
        }
    }
}

/// The account among `connected` that a repository someone adds goes through: the one they
/// `chose`, or else the one that is meant. `Err` says what is wrong, for them.
pub fn for_repository<'a>(
    connected: &'a [Integration],
    host: CodeHost,
    repo: &str,
    chose: Option<u64>,
) -> Result<&'a Integration, String> {
    let Some(provider) = host.provider() else {
        return Err("That isn't a code host.".to_string());
    };
    let account = match chose {
        Some(id) => connected
            .iter()
            .find(|one| one.id == id && one.provider == provider)
            .ok_or_else(|| format!("Choose one of your accounts on {}.", provider.label()))?,
        None => meant(connected, provider, Some(repo), "Choose the account it goes through.")?,
    };
    match account.carries(account.organization_id, host, repo) {
        Ok(()) => Ok(account),
        Err(_) => Err(format!(
            "{repo} isn't one of {}'s repositories on {}.",
            account.named(),
            provider.label()
        )),
    }
}

/// The account among `connected` that a ticket of `project` at `place` is read with.
/// A `place` is a repository on a code host, and anything else on a tracker.
pub fn for_ticket<'a>(
    connected: &'a [Integration],
    provider: Provider,
    project: &Project,
    place: &str,
) -> Result<&'a Integration, String> {
    let repo = provider.is_code_host().then_some(place);
    let there = candidates(connected, provider, repo);
    if there.len() > 1
        && let Some(own) = there.iter().find(|one| Some(one.id) == project.integration_id)
    {
        return Ok(own);
    }
    let what_to_do = match repo {
        Some(repo) if there.iter().any(|one| one.owns(repo)) => "Tollgate can't tell which one has the ticket.",
        Some(_) if provider == Provider::AzureDevops => "Tollgate can't tell which one has the ticket.",
        _ => "Connect the account that does.",
    };
    meant(connected, provider, repo, what_to_do)
}

/// `dev`, `dev and acme`, or `dev, acme and other`.
pub fn listed(accounts: &[&Integration]) -> String {
    together(&accounts.iter().map(|one| one.named()).collect::<Vec<_>>())
}

/// The names in a sentence, as [`listed`] puts them.
pub fn together(names: &[String]) -> String {
    match names.split_last() {
        Some((last, [])) => last.clone(),
        Some((last, others)) => format!("{} and {last}", others.join(", ")),
        None => String::new(),
    }
}

/// Everything an organization connected, the oldest first.
pub async fn of_organization(organization_id: u64) -> laravel::Result<Vec<Integration>> {
    Integration::query()
        .filter(Integration::organization_id.eq(organization_id))
        .order_by(Integration::id.asc())
        .get()
        .await
}

/// What goes through an account, for saying what is wrong with it.
struct Through<'a> {
    organization_id: u64,
    integration_id: Option<u64>,
    host: CodeHost,
    repo: &'a str,
    /// Such as the project's name.
    what: &'a str,
    /// Where a person changes it.
    page: &'a str,
}

impl Through<'_> {
    async fn connection(self) -> laravel::Result<Connection> {
        let Through { what, repo, page, .. } = self;
        let refuse = |why: String| laravel::abort_with(422, why);
        let provider = self
            .host
            .provider()
            .ok_or_else(|| laravel::Error::msg("a folder has no code host"))?;
        let service = provider.label();
        let account = match self.integration_id {
            Some(id) => Integration::find(id).await?,
            None => None,
        };
        let Some(account) = account else {
            let connected = of_organization(self.organization_id).await?;
            return Err(refuse(match candidates(&connected, provider, None).is_empty() {
                true => format!("Set up the {service} integration first."),
                false => format!("{what} has no {service} account to go through. Choose one on the {page} page."),
            }));
        };
        match account.carries(self.organization_id, self.host, repo) {
            Ok(()) => Connection::of(&account).await,
            Err(Mismatch::Account) if account.account().is_none() => Err(refuse(format!(
                "{service} hasn't said yet which account its app is on. Let it use a repository there, then press \
                 Check now on the Integrations page."
            ))),
            Err(Mismatch::Account) => Err(refuse(format!(
                "{repo} isn't one of {}'s repositories on {service}. Choose another account for {what} on the {page} \
                 page.",
                account.named()
            ))),
            Err(Mismatch::Organization | Mismatch::Host) => Err(refuse(format!(
                "{what} is set to an account that isn't one of yours on {service}. Choose another on the {page} page."
            ))),
        }
    }
}

impl Connection {
    /// The organization's connection to `provider`, or a 422 naming what to set up. For
    /// services it connects once: a code host's accounts each carry their own.
    pub async fn for_organization(organization_id: u64, provider: Provider) -> laravel::Result<Connection> {
        let connected = of_organization(organization_id).await?;
        let account = meant(&connected, provider, None, "Say which one is meant.")
            .map_err(|problem| laravel::abort_with(422, problem))?;
        Connection::of(account).await
    }

    /// The account `project`'s code goes through on its code host, or a 422 saying why it
    /// has none.
    pub async fn for_project(project: &Project) -> laravel::Result<Connection> {
        Through {
            organization_id: project.organization_id,
            integration_id: project.integration_id,
            host: project.code_host,
            repo: &project.repo,
            what: &project.name,
            page: "Projects",
        }
        .connection()
        .await
    }

    /// The account the organization's rules are read with.
    pub async fn for_rules(link: &PolicyRepository) -> laravel::Result<Connection> {
        Through {
            organization_id: link.organization_id,
            integration_id: link.integration_id,
            host: link.code_host,
            repo: &link.repo,
            what: "The rules' repository",
            page: "Rules",
        }
        .connection()
        .await
    }

    /// The account a ticket of `project` is read with, and told about its run. `reference`
    /// is the ticket, or the place its tracker keeps it in.
    pub async fn for_ticket(project: &Project, provider: Provider, reference: &str) -> laravel::Result<Connection> {
        let connected = of_organization(project.organization_id).await?;
        let account = for_ticket(&connected, provider, project, place_of(reference))
            .map_err(|problem| laravel::abort_with(422, problem))?;
        Connection::of(account).await
    }
}
