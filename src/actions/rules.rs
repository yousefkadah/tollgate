use std::cmp::Reverse;

use laravel::model::{create, update};
use laravel::time::ToSpan;
use serde::Serialize;
use tollgate_core::automatic::{self, Automatic, Label};
use tollgate_core::hash::Digest;
use tollgate_core::own_computer;
use tollgate_core::request::{self, CheckName, OpensAs, RequestRules};
use tollgate_core::review::{HighRisk, PathRule, Review, ReviewRules, ReviewerRule, SecurityRule, Severity};
use tollgate_core::routing;
use tollgate_core::rules::{DataClass, EffectiveScope, ScopeRules};
use tollgate_core::sandbox::{Image, Service, Services};
use tollgate_core::scope;
use tollgate_core::shortening::Shortening;
use tollgate_core::solo::ApprovedBy;
use tollgate_core::team::{self, Part};
use tollgate_core::test_writer::{self, TestPlaces};
use tollgate_core::tree::Change;
use tollgate_core::verify::{self, Checks, RequiredCheck};

use crate::actions::agents::Agent;
use crate::actions::{journal, notifications, studies, teams};
use crate::models::{
    AgentRun, ChallengerDocument, GuideSpec, ImprovementKind, ImprovementsDocument, Organization, Project,
    ReviewerSpec, Role, RuleDocument, RuleLevel, RuleSet, RuleStatus, RuleVersion, SecuritySpec, StudiedProject, User,
};

/// The levels that give one kind of proposal paths, each with its paths.
pub type ProposalPaths = Vec<(String, Vec<String>)>;

/// The rules in force for one run, combined across every level by the trust core.
pub struct Rules {
    /// What the run is held to. In one with a test writer that is the whole change, with both
    /// sides in it, until it is narrowed to a part.
    pub scope: EffectiveScope,
    /// Where tests are.
    pub tests: TestPlaces,
    /// Whether every run that makes a change gets a test writer.
    pub tests_always: bool,
    /// What the rules allow a change that a test writer has a hand in: `scope` before anyone is
    /// kept off the tests.
    open: EffectiveScope,
    pub checks: Checks,
    /// The services the checks run beside, from every level.
    pub services: Services,
    /// Whether the agent gets its own copies of `services`.
    pub agent_services: bool,
    /// Whether people may run Claude Code on their own computer, outside the sandbox.
    pub own_computer: bool,
    /// How many agents may share one task. One means there are no teams. Not in the
    /// fingerprint: a team's change is checked and approved like any other.
    pub team_size: usize,
    /// Whether agents leave lessons and are told the kept ones. Not in the fingerprint: they
    /// change nothing about how a change is checked or approved.
    pub lessons: bool,
    /// The part of its team's task the run does, which `scope` is narrowed to.
    pub part: Option<Part>,
    /// Agents every level allows. `None` when no level restricts agents.
    pub agents: Option<Vec<String>>,
    /// Models every level allows. `None` when no level restricts models.
    pub models: Option<Vec<String>>,
    /// Sandboxes every level accepts. `None` when no level restricts sandboxes.
    pub sandboxes: Option<Vec<String>>,
    /// The most sensitive code runs may handle: the strictest level's limit.
    pub max_data_class: Option<DataClass>,
    pub requester_may_approve: bool,
    pub budget_cents: Option<u64>,
    /// Who must approve a change. Not in the fingerprint: it is worked out again from
    /// the run's rule versions, which can't change, at approval and at delivery.
    pub review: Review,
    /// The reviewers every change goes to, in the order of `review.reviewers()`.
    pub reviewers: Vec<ReviewerSpec>,
    /// Who writes each change's review guide, if anyone. Not in the fingerprint: a guide
    /// counts for nothing.
    pub guide: Option<GuideSpec>,
    /// Who checks changes against the security lists they touch, if a level asks for that.
    /// What an open point needs is in `review`.
    pub security: Option<SecuritySpec>,
    /// Who studies how the project is built, if anyone does in the sandbox. Not in the
    /// fingerprint: a study counts for nothing.
    pub study: Option<GuideSpec>,
    /// For each kind of proposal, each level that gives it paths, with its paths.
    pub proposal_paths: Vec<(ImprovementKind, ProposalPaths)>,
    /// What the candidate binds: scope rules, checks and services.
    pub fingerprint: Digest,
    /// The challenger build runs draw for, if the rules name one.
    pub challenger: Option<NamedChallenger>,
    /// What Tollgate may start by itself. Not in the fingerprint: it changes nothing about
    /// how a change is checked or approved.
    pub automatic: Automatic,
    /// How a delivered change's request opens, and which checks there must pass.
    pub request: RequestRules,
}

/// The challenger the rules name: the most specific level's that names one, unless it
/// gives it no share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedChallenger {
    /// The level that names it.
    pub level: String,
    pub agent: Option<String>,
    pub route: Option<String>,
    /// Percent of build runs, from 1 to 100.
    pub share: u8,
}

impl Rules {
    /// These rules for a run with a test writer, whose change holds both sides. Each of its
    /// agents is held to its own.
    pub fn with_test_writer(mut self) -> Rules {
        self.scope = self.open.clone();
        self.fingerprint = verify::rules_fingerprint(&self.scope, &self.checks, &self.services);
        self
    }

    /// These rules for a run that shortens an instruction file, and may change nothing else.
    pub fn with_shortening(mut self, shortening: &Shortening) -> laravel::Result<Rules> {
        self.scope = shortening.narrow(&self.scope)?;
        self.fingerprint = verify::rules_fingerprint(&self.scope, &self.checks, &self.services);
        Ok(self)
    }

    /// What whoever writes the code beside a test writer may change.
    pub fn coder(&self) -> EffectiveScope {
        self.tests.coder(&self.open)
    }

    /// What a test writer may change.
    pub fn writer(&self) -> EffectiveScope {
        self.tests.writer(&self.open)
    }

    /// Why the run can't have a test writer, if the rules leave it nowhere to write.
    pub fn test_writer_refusal(&self) -> Option<String> {
        self.tests.refusal(&self.open)
    }

    /// The protected paths that keep a test writer from the project's tests.
    pub fn closed_tests(&self) -> Vec<&str> {
        self.tests.closed(&self.open)
    }

    /// Each level that gives proposals of `kind` paths, with its paths. Empty when the
    /// rules propose nothing of that kind.
    pub fn improvement_paths(&self, kind: ImprovementKind) -> &[(String, Vec<String>)] {
        paths_of(&self.proposal_paths, kind)
    }

    pub fn allows_agent(&self, agent: &str) -> bool {
        self.agents
            .as_ref()
            .is_none_or(|agents| agents.iter().any(|a| a == agent))
    }

    /// A sandbox on another company's machines is accepted only where the rules name it.
    pub fn allows_sandbox(&self, sandbox: &str) -> bool {
        match &self.sandboxes {
            None => !tollgate_core::sandbox::hosted(sandbox),
            Some(sandboxes) => sandboxes.iter().any(|s| s == sandbox),
        }
    }

    /// Why no run may start on `project`'s code under these rules, if it is too sensitive.
    pub fn class_refusal(&self, project: &Project) -> Option<String> {
        let class = project.class();
        let limit = self.max_data_class.filter(|_| !class.within(self.max_data_class))?;
        Some(format!(
            "The rules allow runs on {limit} code at most, and this project is {class}."
        ))
    }

    /// Why nothing may run in `sandbox` under these rules, if it may not.
    pub fn sandbox_refusal(&self, sandbox: &str) -> Option<String> {
        if self.allows_sandbox(sandbox) {
            return None;
        }
        Some(match self.sandboxes.as_deref() {
            None => format!(
                "A run in {sandbox} hands the code to another company's machines, so the rules must name {sandbox} among the sandboxes they accept."
            ),
            Some([]) => format!("The rules' levels share no sandbox, so nothing may run, not even in {sandbox}."),
            Some(accepted) => format!(
                "The rules accept only {} sandboxes, not {sandbox}.",
                accepted.join(" or ")
            ),
        })
    }
}

/// Combines rule versions, most general first. Fails if a version was edited after it
/// was proposed, or if the levels contradict each other.
pub fn combine(levels: &[(RuleSet, RuleVersion)]) -> laravel::Result<Rules> {
    combine_for(levels, None)
}

/// [`combine`] for a run proposed as `improvement`, if it was: its writable paths are
/// narrowed to the ones every level gives that kind. Fails as well if no level does.
pub fn combine_for(levels: &[(RuleSet, RuleVersion)], improvement: Option<ImprovementKind>) -> laravel::Result<Rules> {
    combine_documents(&documents_of(levels, RuleSet::label)?, improvement)
}

/// [`combine_for`] with each level called by its set's ID, for telling which set refuses
/// something: an organization can have several, and all of them are `org` otherwise.
pub fn combine_by_set(
    levels: &[(RuleSet, RuleVersion)],
    improvement: Option<ImprovementKind>,
) -> laravel::Result<Rules> {
    combine_documents(&documents_of(levels, |set| set.id.to_string())?, improvement)
}

/// The patterns `document` protects that keep a test writer from the usual tests, going by
/// this level alone. A chief engineer could make them places for tests.
pub fn closes_tests(document: &RuleDocument) -> Vec<String> {
    combine_documents(&[("these rules".to_string(), document)], None)
        .map(|rules| rules.closed_tests().into_iter().map(String::from).collect())
        .unwrap_or_default()
}

/// What a project of the organization would be held to if `document` were its own rules.
pub async fn with(organization_id: u64, name: &str, document: &RuleDocument) -> laravel::Result<Rules> {
    let levels = organization_levels(organization_id).await?;
    let mut documents = documents_of(&levels, RuleSet::label)?;
    documents.push((format!("repo:{name}"), document));
    combine_documents(&documents, None)
}

fn documents_of(
    levels: &[(RuleSet, RuleVersion)],
    called: fn(&RuleSet) -> String,
) -> laravel::Result<Vec<(String, &RuleDocument)>> {
    let mut documents = Vec::new();
    for (set, version) in levels {
        if !version.is_intact() {
            return Err(laravel::abort_with(
                409,
                format!("Rule version {} was changed after it was proposed.", version.id),
            ));
        }
        documents.push((called(set), &version.document));
    }
    Ok(documents)
}

fn combine_documents(
    levels: &[(String, &RuleDocument)],
    improvement: Option<ImprovementKind>,
) -> laravel::Result<Rules> {
    let mut scopes = Vec::new();
    let mut checks = Vec::new();
    let mut services = Vec::new();
    let mut agent_services = None;
    let mut own_levels = Vec::new();
    let mut team_levels = Vec::new();
    let mut test_levels: Vec<(&str, Vec<&str>)> = Vec::new();
    let mut tests_always = Vec::new();
    let mut lessons = true;
    let mut automatic_levels = Vec::new();
    let mut request_levels = Vec::new();
    let mut reviews = Vec::new();
    let mut reviewers = Vec::new();
    let mut guide: Option<GuideSpec> = None;
    let mut security: Option<SecuritySpec> = None;
    let mut study: Option<GuideSpec> = None;
    let mut agents: Option<Vec<String>> = None;
    let mut models: Option<Vec<String>> = None;
    let mut sandboxes: Option<Vec<String>> = None;
    let mut max_data_class: Option<DataClass> = None;
    let mut requester_may_approve = None;
    let mut budget_cents: Option<u64> = None;
    let mut challenger: Option<NamedChallenger> = None;
    let mut proposal_paths: Vec<(ImprovementKind, ProposalPaths)> =
        ImprovementKind::ALL.iter().map(|kind| (*kind, Vec::new())).collect();

    for (label, document) in levels {
        scopes.push(scope_rules(label, document)?);
        if let Some(improvements) = improvement_paths(label, document)? {
            for (kind, named) in &mut proposal_paths {
                let paths = improvements.paths(*kind);
                if !paths.is_empty() {
                    named.push((label.clone(), paths.to_vec()));
                }
            }
        }
        checks.push((label.clone(), required_checks(document)?));
        services.push((label.clone(), declared_services(document)?));
        if let Some(allowed) = document.agent_services {
            agent_services = Some(agent_services.unwrap_or(true) && allowed);
        }
        own_levels.push(own_computer::Level {
            says: document.own_computer,
            restricts: !document.sandboxes.is_empty() || !document.models.is_empty(),
        });
        team_levels.push(document.team_size);
        lessons &= document.lessons.unwrap_or(true);
        if let Some(tests) = &document.tests {
            tests_always.push(tests.always);
            if !tests.paths.is_empty() {
                test_levels.push((label, tests.paths.iter().map(String::as_str).collect()));
            }
        }
        automatic_levels.push(automatic_level(document)?);
        request_levels.push(request_level(document)?);
        let (review, specs) = review_rules(label, document)?;
        reviews.push(review);
        reviewers.extend(specs);
        if let Some(named) = document.review.as_ref().and_then(|review| review.guide.as_ref()) {
            runnable("The review guide", &named.agent, named.image.as_deref(), &named.command)?;
            guide = Some(named.clone());
        }
        if let Some(named) = document.review.as_ref().and_then(|review| review.security.as_ref()) {
            runnable(
                "The security check",
                &named.agent,
                named.image.as_deref(),
                &named.command,
            )?;
            security = Some(named.clone());
        }
        if let Some(named) = &document.study {
            runnable(
                "The study of the structure",
                &named.agent,
                named.image.as_deref(),
                &named.command,
            )?;
            study = Some(named.clone());
        }

        if !document.agents.is_empty() {
            agents = Some(match agents {
                None => document.agents.clone(),
                Some(allowed) => allowed.into_iter().filter(|a| document.agents.contains(a)).collect(),
            });
        }
        if !document.models.is_empty() {
            models = Some(match models {
                None => document.models.clone(),
                Some(allowed) => allowed.into_iter().filter(|m| document.models.contains(m)).collect(),
            });
        }
        if !document.sandboxes.is_empty() {
            sandboxes = Some(match sandboxes {
                None => document.sandboxes.clone(),
                Some(accepted) => accepted
                    .into_iter()
                    .filter(|s| document.sandboxes.contains(s))
                    .collect(),
            });
        }
        if let Some(class) = limit_of(document) {
            max_data_class = Some(max_data_class.map_or(class, |current| current.min(class)));
        }
        if let Some(allowed) = document.requester_may_approve {
            requester_may_approve = Some(requester_may_approve.unwrap_or(true) && allowed);
        }
        if let Some(limit) = document.budget_cents {
            budget_cents = Some(budget_cents.map_or(limit, |current| current.min(limit)));
        }
        if let Some(named) = &document.challenger {
            challenger = challenger_rule(label, named)?;
        }
    }

    if let Some(kind) = improvement {
        let borrowed: Vec<(&str, Vec<&str>)> = paths_of(&proposal_paths, kind)
            .iter()
            .map(|(label, paths)| (label.as_str(), paths.iter().map(String::as_str).collect()))
            .collect();
        let narrowed = tollgate_core::improvement::scope_levels(kind.core(), &borrowed).map_err(|_| {
            laravel::abort_with(
                422,
                format!("The rules give {} proposals no paths.", kind.core().as_str()),
            )
        })?;
        scopes.extend(narrowed);
    }
    let open = EffectiveScope::resolve(&scopes).map_err(invalid_rules)?;
    let test_levels: Vec<(&str, &[&str])> = test_levels.iter().map(|(l, paths)| (*l, &paths[..])).collect();
    let tests = TestPlaces::resolve(&test_levels).map_err(invalid_rules)?;
    // The usual places count only in a run with a test writer.
    let scope = match improvement {
        _ if !tests.named() => open.clone(),
        Some(ImprovementKind::Test) => tests.writer(&open),
        _ => tests.coder(&open),
    };
    let labelled: Vec<(&str, Vec<RequiredCheck>)> = checks.iter().map(|(l, c)| (l.as_str(), c.clone())).collect();
    let checks = Checks::resolve(&labelled).map_err(invalid_rules)?;
    let labelled: Vec<(&str, Vec<Service>)> = services.iter().map(|(l, s)| (l.as_str(), s.clone())).collect();
    let services = Services::resolve(&labelled).map_err(invalid_rules)?;
    let fingerprint = verify::rules_fingerprint(&scope, &checks, &services);
    let review = Review::resolve(reviews).map_err(invalid_rules)?;

    let rules = Rules {
        scope,
        tests,
        tests_always: test_writer::always(&tests_always),
        open,
        checks,
        agent_services: agent_services.unwrap_or(false) && !services.is_empty(),
        services,
        own_computer: own_computer::allowed(&own_levels),
        team_size: team::most(&team_levels).map_err(invalid_rules)?,
        lessons,
        part: None,
        agents,
        models,
        sandboxes,
        max_data_class,
        requester_may_approve: requester_may_approve.unwrap_or(false),
        budget_cents,
        review,
        reviewers,
        guide,
        security,
        study,
        proposal_paths,
        fingerprint,
        challenger,
        automatic: Automatic::resolve(&automatic_levels).map_err(invalid_rules)?,
        request: RequestRules::resolve(&request_levels).map_err(invalid_rules)?,
    };
    // A reviewer is an agent on the code like any other.
    if let Some(reviewer) = rules.reviewers.iter().find(|r| !rules.allows_agent(&r.agent)) {
        return Err(laravel::abort_with(
            422,
            format!(
                "The {} reviewer runs {}, an agent the rules don't allow.",
                reviewer.name, reviewer.agent
            ),
        ));
    }
    if let Some(guide) = rules.guide.iter().find(|guide| !rules.allows_agent(&guide.agent)) {
        return Err(laravel::abort_with(
            422,
            format!(
                "The review guide is written by {}, an agent the rules don't allow.",
                guide.agent
            ),
        ));
    }
    if let Some(security) = rules.security.iter().find(|named| !rules.allows_agent(&named.agent)) {
        return Err(laravel::abort_with(
            422,
            format!(
                "The security check is done by {}, an agent the rules don't allow.",
                security.agent
            ),
        ));
    }
    if let Some(study) = rules.study.iter().find(|study| !rules.allows_agent(&study.agent)) {
        return Err(laravel::abort_with(
            422,
            format!(
                "The structure is studied by {}, an agent the rules don't allow.",
                study.agent
            ),
        ));
    }
    Ok(rules)
}

/// The active rule versions for a project: organization, then team, then repository.
pub async fn in_force(project: &Project) -> laravel::Result<Vec<(RuleSet, RuleVersion)>> {
    versions_for(project, RuleStatus::Active).await
}

/// What the organization's own rules say, without any team's or project's.
pub async fn of_organization(organization_id: u64) -> laravel::Result<Rules> {
    combine(&organization_levels(organization_id).await?)
}

async fn organization_levels(organization_id: u64) -> laravel::Result<Vec<(RuleSet, RuleVersion)>> {
    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.eq(organization_id) & RuleSet::level.eq(RuleLevel::Org))
        .get()
        .await?;
    let mut levels = Vec::new();
    for set in sets {
        if let Some(version) = active(&set).await? {
            levels.push((set, version));
        }
    }
    Ok(levels)
}

/// The version of `set` in force, if one is.
pub async fn active(set: &RuleSet) -> laravel::Result<Option<RuleVersion>> {
    RuleVersion::first_where(RuleVersion::rule_set_id.eq(set.id) & RuleVersion::status.eq(RuleStatus::Active)).await
}

/// What `version` of `set` is read beside: a pending one is compared with the one it would
/// replace, any other with the last that took effect before it.
pub async fn compared_with(set: &RuleSet, version: &RuleVersion) -> laravel::Result<Option<RuleVersion>> {
    if version.status == RuleStatus::Pending {
        return active(set).await;
    }
    RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(set.id))
        .filter(RuleVersion::number.lt(version.number))
        .filter(RuleVersion::activated_at.is_not_null())
        .order_by(RuleVersion::number.desc())
        .first()
        .await
}

/// The versions of `set` that wait to take the place of the one `in_force`, newest first. One
/// that came before it would take back what it changed, and one that would only be tried
/// changes nothing, so neither is here.
pub async fn waiting(set: &RuleSet, in_force: Option<&RuleVersion>) -> laravel::Result<Vec<RuleVersion>> {
    let mut waiting = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(set.id))
        .filter(RuleVersion::status.eq(RuleStatus::Pending) & RuleVersion::shadow.eq(false))
        .filter(RuleVersion::number.gt(in_force.map_or(0, |version| version.number)))
        .order_by(RuleVersion::number.desc())
        .get()
        .await?;
    waiting.retain(RuleVersion::is_intact);
    Ok(waiting)
}

/// The versions that wait for approval, newest first, each with what the levels of `project`,
/// now `levels`, would be with it in force.
pub async fn proposed(
    project: &Project,
    levels: &[(RuleSet, RuleVersion)],
) -> laravel::Result<Vec<(RuleVersion, Vec<(RuleSet, RuleVersion)>)>> {
    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.eq(project.organization_id))
        .get()
        .await?;
    let mut proposed = Vec::new();
    for set in sets.into_iter().filter(|set| applies_to(set, project)) {
        let in_force = levels.iter().find(|(other, _)| other.id == set.id);
        for version in waiting(&set, in_force.map(|(_, version)| version)).await? {
            let mut with: Vec<_> = levels.iter().filter(|(other, _)| other.id != set.id).cloned().collect();
            with.push((set.clone(), version.clone()));
            with.sort_by_key(|(set, version)| (set.level, version.id));
            proposed.push((version, with));
        }
    }
    proposed.sort_by_key(|(version, _)| Reverse(version.id));
    Ok(proposed)
}

/// Versions running in shadow mode for a project.
pub async fn in_shadow(project: &Project) -> laravel::Result<Vec<(RuleSet, RuleVersion)>> {
    versions_for(project, RuleStatus::Shadow).await
}

/// [`combine_for`] for another attempt at `run`'s change, or for that change under other rules.
pub fn combine_like(levels: &[(RuleSet, RuleVersion)], run: &AgentRun) -> laravel::Result<Rules> {
    let rules = combine_for(levels, run.improvement)?;
    if let Some(shortening) = run.shortening() {
        return rules.with_shortening(&shortening);
    }
    Ok(match run.tests_first {
        true => rules.with_test_writer(),
        false => rules,
    })
}

/// The rules a run started with, rebuilt from the versions it recorded.
pub async fn for_run(run: &AgentRun) -> laravel::Result<Rules> {
    let mut rules = combine_like(&pinned(&run.rule_version_ids).await?, run)?;
    if let Some(study) = studies::done_by(run).await? {
        narrow_to(&mut rules, &study.projects).await?;
    }
    if let Some(part) = teams::part_of(run, &rules).await? {
        rules.scope = part.narrow(&rules.scope)?;
        rules.part = Some(part);
    }
    Ok(rules)
}

/// Rule versions by ID, each with its set.
async fn pinned(ids: &[u64]) -> laravel::Result<Vec<(RuleSet, RuleVersion)>> {
    let mut levels = Vec::new();
    for id in ids {
        let version = RuleVersion::find_or_fail(*id).await?;
        let set = RuleSet::find_or_fail(version.rule_set_id).await?;
        levels.push((set, version));
    }
    Ok(levels)
}

/// Narrows the rules of a study's run to what every project in `studied` allows. One agent
/// reads them all at once, so each one's limits hold for the whole run.
pub async fn narrow_to(rules: &mut Rules, studied: &[StudiedProject]) -> laravel::Result<()> {
    for project in studied {
        let other = combine(&pinned(&project.rule_version_ids).await?)?;
        if other.study != rules.study {
            return Err(laravel::abort_with(
                422,
                "The projects' rules name different agents to study them, so they can't be read together.",
            ));
        }
        shared(&mut rules.agents, other.agents);
        shared(&mut rules.models, other.models);
        shared(&mut rules.sandboxes, other.sandboxes);
        rules.max_data_class = [rules.max_data_class, other.max_data_class].into_iter().flatten().min();
        rules.budget_cents = [rules.budget_cents, other.budget_cents].into_iter().flatten().min();
        rules.agent_services = false;
    }
    Ok(())
}

/// Keeps in `allowed` only what `also` allows too. `None` allows everything.
fn shared(allowed: &mut Option<Vec<String>>, also: Option<Vec<String>>) {
    let Some(also) = also else { return };
    *allowed = Some(match allowed.take() {
        None => also,
        Some(names) => names.into_iter().filter(|name| also.contains(name)).collect(),
    });
}

/// Checks that `document` is one the trust core accepts as `set`'s rules on its own.
pub fn validate(set: &RuleSet, document: &RuleDocument) -> laravel::Result<()> {
    combine_documents(&[(set.label(), document)], None).map(|_| ())
}

/// Proposes a new version of a rule set. It changes nothing until it is approved.
pub async fn propose(set: &RuleSet, user: &User, document: RuleDocument, shadow: bool) -> laravel::Result<RuleVersion> {
    propose_from(set, user, document, shadow, None).await
}

/// [`propose`], recording the policy repository commit the document was drafted at.
pub async fn propose_from(
    set: &RuleSet,
    user: &User,
    document: RuleDocument,
    shadow: bool,
    policy_commit: Option<String>,
) -> laravel::Result<RuleVersion> {
    validate(set, &document)?;

    let number = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(set.id))
        .max(RuleVersion::number)
        .await?
        .unwrap_or(0)
        + 1;
    let fingerprint = document.fingerprint();

    let version = create!(RuleVersion {
        rule_set_id: set.id,
        number,
        document,
        fingerprint,
        status: RuleStatus::Pending,
        shadow,
        proposed_by_id: user.id,
        policy_commit,
    })
    .await?;
    journal::record_organization(
        set.organization_id,
        "rule_version.proposed",
        serde_json::json!({
            "rule_set": rule_set_record(set),
            "version": {
                "id": version.id,
                "number": version.number,
                "fingerprint": version.fingerprint,
                "shadow": version.shadow,
                "policy_commit": version.policy_commit,
            },
            "by": { "id": user.id, "name": user.name },
        }),
    )
    .await?;
    notifications::rule_version_waiting(set, &version).await;
    Ok(version)
}

/// What to tell someone who just proposed a version.
pub async fn what_next(organization_id: u64) -> laravel::Result<&'static str> {
    Ok(if Organization::people_of(organization_id).await?.alone() {
        "Proposed. Read what changes, then put it in force."
    } else {
        "Proposed. A second admin must approve it."
    })
}

/// A rule set as the organization's journal names it.
fn rule_set_record(set: &RuleSet) -> serde_json::Value {
    serde_json::json!({
        "id": set.id,
        "name": set.name,
        "level": set.level,
        "team": set.team,
        "project_id": set.project_id,
    })
}

/// Activates a pending version, live or in shadow mode, retiring the one it replaces.
/// Callers authorize first; this refuses an approval by the proposer regardless, unless
/// they are alone in the organization, and then records it as their own.
pub async fn activate(mut version: RuleVersion, approver: &User) -> laravel::Result<RuleVersion> {
    if version.status != RuleStatus::Pending {
        return Err(laravel::abort_with(409, "Only a pending rule version can be approved."));
    }
    let self_approved = match version.approval_by(approver).await? {
        Ok(approved_by) => approved_by == ApprovedBy::Proposer,
        Err(refusal) => return Err(laravel::abort_with(403, refusal.to_string())),
    };

    let status = if version.shadow {
        RuleStatus::Shadow
    } else {
        RuleStatus::Active
    };
    let replaced = RuleVersion::query()
        .filter(RuleVersion::rule_set_id.eq(version.rule_set_id))
        .filter(RuleVersion::status.eq(status));
    let retired = replaced.clone().pluck(RuleVersion::id).await?;
    update!(replaced {
        status: RuleStatus::Retired
    })
    .await?;

    update!(version {
        status,
        approved_by_id: approver.id,
        self_approved,
        activated_at: laravel::now(),
    })
    .await?;

    let set = RuleSet::find_or_fail(version.rule_set_id).await?;
    journal::record_organization(
        set.organization_id,
        "rule_version.approved",
        serde_json::json!({
            "rule_set": rule_set_record(&set),
            "version": {
                "id": version.id,
                "number": version.number,
                "fingerprint": version.fingerprint,
                "status": status,
                "proposed_by": version.proposed_by_id,
            },
            "self_approved": self_approved,
            "retired": retired,
            "by": { "id": approver.id, "name": approver.name },
        }),
    )
    .await?;
    Ok(version)
}

/// How far down a version's limit on the code's sensitivity reaches.
#[derive(Debug, Serialize)]
pub struct Reach {
    /// The most sensitive code runs may handle under it.
    pub limit: &'static str,
    /// The projects it is for, by name.
    pub projects: Vec<Classed>,
}

/// A project, and whether a limit would stop its runs.
#[derive(Debug, Serialize)]
pub struct Classed {
    pub id: u64,
    pub name: String,
    pub data_class: &'static str,
    pub stopped: bool,
}

/// The projects among `seen` that `version` is for, if its limit would stop the runs of any that
/// may run today. That happens to a whole project at once, so whoever approves the version is
/// told first.
pub async fn reach(set: &RuleSet, version: &RuleVersion, seen: Vec<Project>) -> laravel::Result<Option<Reach>> {
    let Some(limit) = limit_of(&version.document) else {
        return Ok(None);
    };
    let reached = seen.into_iter().filter(|project| applies_to(set, project)).collect();
    let projects = stopped_by(limit, set.organization_id, reached).await?;
    Ok(projects.iter().any(|project| project.stopped).then(|| Reach {
        limit: limit.as_str(),
        projects,
    }))
}

/// Which of `projects`, all of the organization, would have no more runs once `limit` holds for
/// them too. One the rules in force stop already isn't stopped by this.
pub async fn stopped_by(
    limit: DataClass,
    organization_id: u64,
    projects: Vec<Project>,
) -> laravel::Result<Vec<Classed>> {
    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.eq(organization_id))
        .get()
        .await?;
    let in_force = RuleVersion::query()
        .filter(
            RuleVersion::rule_set_id.is_in(sets.iter().map(|set| set.id).collect::<Vec<_>>())
                & RuleVersion::status.eq(RuleStatus::Active),
        )
        .get()
        .await?;
    let limits: Vec<(&RuleSet, DataClass)> = in_force
        .iter()
        .filter_map(|version| {
            let set = sets.iter().find(|set| set.id == version.rule_set_id)?;
            Some((set, limit_of(&version.document)?))
        })
        .collect();
    let stops = |project: &Project| {
        let mut now = limits.iter().filter(|(set, _)| applies_to(set, project));
        !project.class().within(Some(limit)) && now.all(|(_, limit)| project.class().within(Some(*limit)))
    };
    Ok(projects
        .into_iter()
        .map(|project| Classed {
            id: project.id,
            stopped: stops(&project),
            data_class: project.class().as_str(),
            name: project.name,
        })
        .collect())
}

/// The most sensitive code runs may handle, as far as `document` says.
pub fn limit_of(document: &RuleDocument) -> Option<DataClass> {
    document.data_class.as_deref().and_then(DataClass::parse)
}

/// What a draft rule would have decided for one recent run.
#[derive(Debug, Serialize)]
pub struct Replay {
    pub run_id: u64,
    pub ticket: String,
    pub passed_then: bool,
    pub passes_now: bool,
    pub violations: Vec<String>,
}

/// Replays `version` against the scope of every run in the last 30 days that it would
/// apply to, and against how sensitive its project's code is now, alongside the other levels
/// each run used. Only runs of the projects in `seen`:
/// what they were for and which files they changed is for those who see them.
pub async fn replay(version: &RuleVersion, seen: &[u64]) -> laravel::Result<Vec<Replay>> {
    let set = RuleSet::find_or_fail(version.rule_set_id).await?;
    let since = laravel::now() - 30.days();
    let runs = AgentRun::whole()
        .filter(AgentRun::project_id.is_in(seen.to_vec()))
        .filter(AgentRun::created_at.ge(since))
        .filter(AgentRun::changes.is_not_null())
        .latest(AgentRun::created_at)
        .limit(500)
        .get()
        .await?;

    let mut replays = Vec::new();
    for run in runs {
        let project = Project::find_or_fail(run.project_id).await?;
        if !applies_to(&set, &project) {
            continue;
        }

        let mut levels = Vec::new();
        for id in run.rule_version_ids.iter() {
            let other = RuleVersion::find_or_fail(*id).await?;
            if other.rule_set_id != set.id {
                levels.push((RuleSet::find_or_fail(other.rule_set_id).await?, other));
            }
        }
        levels.push((set.clone(), version.clone()));
        levels.sort_by_key(|(set, _)| set.level);

        let rules = combine_for(&levels, run.improvement)?;
        let changes = stored_changes(&run)?;
        let violations = violations(&rules, &project, &changes);

        replays.push(Replay {
            run_id: run.id,
            ticket: run.ticket.clone(),
            passed_then: run.violations.as_ref().is_none_or(|v| v.is_empty()),
            passes_now: violations.is_empty(),
            violations,
        });
    }

    Ok(replays)
}

/// What `rules` have against a run on `project` that made `changes`: that it may not start at
/// all, or what it changed.
pub fn violations(rules: &Rules, project: &Project, changes: &[Change]) -> Vec<String> {
    let report = scope::check(&rules.scope, changes);
    rules
        .class_refusal(project)
        .into_iter()
        .chain(report.violations.iter().map(ToString::to_string))
        .collect()
}

/// The role `user` holds in the rule set's organization, if any.
pub async fn role_in(set: &RuleSet, user: &User) -> laravel::Result<Option<Role>> {
    Organization::find_or_fail(set.organization_id)
        .await?
        .role_of(user)
        .await
}

pub fn stored_changes(run: &AgentRun) -> laravel::Result<Vec<Change>> {
    let Some(stored) = &run.changes else {
        return Ok(Vec::new());
    };
    Ok(stored.iter().map(Change::try_from).collect::<Result<_, _>>()?)
}

async fn versions_for(project: &Project, status: RuleStatus) -> laravel::Result<Vec<(RuleSet, RuleVersion)>> {
    let sets = RuleSet::query()
        .filter(RuleSet::organization_id.eq(project.organization_id))
        .get()
        .await?;

    let mut levels = Vec::new();
    for set in sets.into_iter().filter(|set| applies_to(set, project)) {
        let version = RuleVersion::query()
            .filter(RuleVersion::rule_set_id.eq(set.id))
            .filter(RuleVersion::status.eq(status))
            .first()
            .await?;
        if let Some(version) = version {
            levels.push((set, version));
        }
    }
    levels.sort_by_key(|(set, version)| (set.level, version.id));
    Ok(levels)
}

/// Whether the rules in `set` hold for `project`.
pub fn applies_to(set: &RuleSet, project: &Project) -> bool {
    if set.organization_id != project.organization_id {
        return false;
    }
    match set.level {
        RuleLevel::Org => true,
        RuleLevel::Team => set.team.is_some() && set.team == project.team,
        RuleLevel::Repo => set.project_id == Some(project.id),
    }
}

fn scope_rules(label: &str, document: &RuleDocument) -> laravel::Result<ScopeRules> {
    if let Some(class) = &document.data_class
        && DataClass::parse(class).is_none()
    {
        return Err(laravel::abort_with(422, format!("{class:?} is not a data class.")));
    }
    if let Some(sandbox) = document.sandboxes.iter().find(|s| !tollgate_core::sandbox::known(s)) {
        return Err(laravel::abort_with(
            422,
            format!("{sandbox:?} is not a sandbox. Use docker, gvisor, kata or e2b."),
        ));
    }
    // A place for tests is one a test writer may write. Everyone else is kept off it anyway.
    let tests = document.tests.iter().flat_map(|tests| &tests.paths);
    let writable: Option<Vec<&str>> = document
        .writable
        .as_ref()
        .map(|w| w.iter().chain(tests).map(String::as_str).collect());
    let protected: Vec<&str> = document.protected.iter().map(String::as_str).collect();
    ScopeRules::new(label, writable.as_deref(), &protected, document.max_changed_files).map_err(invalid_rules)
}

fn paths_of(all: &[(ImprovementKind, ProposalPaths)], kind: ImprovementKind) -> &[(String, Vec<String>)] {
    all.iter()
        .find(|(named, _)| *named == kind)
        .map_or(&[], |(_, levels)| levels.as_slice())
}

/// The paths a level gives each kind of proposal, checked as patterns the trust core
/// accepts.
fn improvement_paths<'a>(label: &str, document: &'a RuleDocument) -> laravel::Result<Option<&'a ImprovementsDocument>> {
    let Some(improvements) = &document.improvements else {
        return Ok(None);
    };
    if ImprovementKind::ALL
        .iter()
        .all(|kind| improvements.paths(*kind).is_empty())
    {
        return Err(laravel::abort_with(
            422,
            "`improvements` must give at least one path to `tests`, `alerts` or `docs`. Leave `improvements` out \
             to propose nothing.",
        ));
    }
    for kind in ImprovementKind::ALL {
        let paths: Vec<&str> = improvements.paths(kind).iter().map(String::as_str).collect();
        if !paths.is_empty() {
            tollgate_core::improvement::scope_levels(kind.core(), &[(label, paths)]).map_err(invalid_rules)?;
        }
    }
    Ok(Some(improvements))
}

fn review_rules(label: &str, document: &RuleDocument) -> laravel::Result<(ReviewRules, Vec<ReviewerSpec>)> {
    let mut rules = ReviewRules::new(label);
    let Some(review) = &document.review else {
        return Ok((rules, Vec::new()));
    };
    if let Some(approvals) = review.approvals {
        rules = rules.approvals(approvals).map_err(invalid_rules)?;
    }
    let sensitive: Vec<&str> = review.sensitive.iter().map(String::as_str).collect();
    rules = rules.sensitive(&sensitive).map_err(invalid_rules)?;
    for rule in &review.require {
        let paths: Vec<&str> = rule.paths.iter().map(String::as_str).collect();
        let role = approving_role(rule.role)?;
        rules = rules.require(PathRule::new(&paths, rule.approvals, role).map_err(invalid_rules)?);
    }
    if let Some(high) = &review.high_risk {
        let role = approving_role(high.role)?;
        rules = rules.high_risk(HighRisk::new(high.score, high.approvals, role).map_err(invalid_rules)?);
    }
    for reviewer in &review.reviewers {
        rules = rules.reviewer(reviewer_rule(reviewer)?);
    }
    if let Some(security) = &review.security {
        let role = approving_role(security.role)?;
        rules = rules.security(SecurityRule::new(security.approvals, role).map_err(invalid_rules)?);
    }
    if let Some(attempts) = review.attempts {
        rules = rules.attempts(attempts).map_err(invalid_rules)?;
    }
    Ok((rules, review.reviewers.clone()))
}

fn request_level(document: &RuleDocument) -> laravel::Result<request::Level> {
    let Some(named) = &document.request else {
        return Ok(request::Level::default());
    };
    Ok(request::Level {
        opens_as: named
            .open_as
            .as_deref()
            .map(OpensAs::parse)
            .transpose()
            .map_err(invalid_rules)?,
        checks: named
            .checks
            .iter()
            .map(|name| CheckName::new(name))
            .collect::<Result<_, _>>()
            .map_err(invalid_rules)?,
    })
}

fn automatic_level(document: &RuleDocument) -> laravel::Result<automatic::Level> {
    let Some(automatic) = &document.automatic else {
        return Ok(automatic::Level::default());
    };
    Ok(automatic::Level {
        retry_checks: automatic.retry_checks,
        start_marked: automatic.start_marked,
        follow_requests: automatic.follow_requests,
        label: automatic
            .label
            .as_deref()
            .map(Label::new)
            .transpose()
            .map_err(invalid_rules)?,
        at_once: automatic.at_once,
    })
}

/// The challenger a level names, if it gives it a share. Whether it may run is decided
/// for each run it's drawn for, since routes and other levels change.
fn challenger_rule(label: &str, named: &ChallengerDocument) -> laravel::Result<Option<NamedChallenger>> {
    let refuse = |why: String| Err(laravel::abort_with(422, format!("{label}: {why}")));
    let share = match u8::try_from(named.share) {
        Ok(share) if share <= routing::MAX_SHARE => share,
        _ => {
            return refuse(format!(
                "a challenger takes at most {}% of build runs.",
                routing::MAX_SHARE
            ));
        }
    };
    if share > 0 && named.agent.is_none() && named.route.is_none() {
        return refuse("a challenger names an agent, a model route or both.".to_string());
    }
    if let Some(agent) = &named.agent
        && Agent::sandboxed(agent).is_none()
    {
        return refuse(format!(
            "the challenger names {agent:?}, which is not an agent Tollgate can run by itself. Use one of {}.",
            Agent::SANDBOXED.join(", ")
        ));
    }
    if let Some(route) = &named.route
        && (route.trim().is_empty() || route.trim() != route || route.len() > 100)
    {
        return refuse("the challenger's model route needs its name, as the organization gives it.".to_string());
    }
    Ok((share > 0).then(|| NamedChallenger {
        level: label.to_string(),
        agent: named.agent.clone(),
        route: named.route.clone(),
        share,
    }))
}

/// The trust core's rule for a reviewer, once Tollgate can run it as written.
fn reviewer_rule(reviewer: &ReviewerSpec) -> laravel::Result<ReviewerRule> {
    let who = format!("The {} reviewer", reviewer.name);
    runnable(&who, &reviewer.agent, reviewer.image.as_deref(), &reviewer.command)?;
    let at = match reviewer.on.as_deref() {
        None => None,
        Some(on) => match Severity::parse(on) {
            Some(severity) => Some(severity),
            None => {
                return Err(laravel::abort_with(
                    422,
                    format!("{who} asks for its requirement on {on:?}. Use low, medium, high or critical."),
                ));
            }
        },
    };
    let role = approving_role(reviewer.role)?;
    ReviewerRule::new(&reviewer.name, at, reviewer.approvals, role).map_err(invalid_rules)
}

/// Refuses an agent Tollgate can't run beside a change by itself. `who` names it.
fn runnable(who: &str, agent: &str, image: Option<&str>, command: &[String]) -> laravel::Result<()> {
    let refuse = |why: String| Err(laravel::abort_with(422, format!("{who} {why}")));
    let Some(known) = Agent::sandboxed(agent) else {
        return refuse(format!(
            "names {agent:?}, which is not an agent Tollgate can run by itself. Use one of {}.",
            Agent::SANDBOXED.join(", ")
        ));
    };
    if matches!(known, Agent::Command | Agent::Acp) && command.is_empty() {
        return refuse(format!("needs a command to run as a {agent} agent."));
    }
    if let Some(image) = image
        && Image::pinned(image).is_err()
    {
        return refuse(format!("runs in {image:?}, which is not an image pinned by digest."));
    }
    Ok(())
}

/// A review rule may only ask for a role whose holders approve changes, or nobody could
/// ever meet it.
fn approving_role(role: Option<Role>) -> laravel::Result<Option<&'static str>> {
    match role {
        Some(role) if !role.approves_changes() => Err(laravel::abort_with(
            422,
            format!(
                "A review rule can't ask for a {}: only chief engineers and engineers approve changes.",
                role.label()
            ),
        )),
        role => Ok(role.map(Role::label)),
    }
}

fn required_checks(document: &RuleDocument) -> laravel::Result<Vec<RequiredCheck>> {
    document
        .checks
        .iter()
        .map(|check| {
            let command: Vec<&str> = check.command.iter().map(String::as_str).collect();
            RequiredCheck::new(&check.name, &command).map_err(invalid_rules)
        })
        .collect()
}

fn declared_services(document: &RuleDocument) -> laravel::Result<Vec<Service>> {
    document
        .services
        .iter()
        .map(|service| service.core().map_err(invalid_rules))
        .collect()
}

fn invalid_rules(error: tollgate_core::Error) -> laravel::Error {
    laravel::abort_with(422, format!("These rules are not valid: {error}"))
}
