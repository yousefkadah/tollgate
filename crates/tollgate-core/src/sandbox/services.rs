//! Services beside a run, such as PostgreSQL or Redis for a project's checks.
//!
//! The rules declare each [`Service`]: a name the run reaches it by, an image pinned by
//! digest, the port it listens on, its own environment, and the variables a run gets to
//! connect to it. [`PASSWORD`] in any of those values stands for a password made for
//! that run alone, so no credential is ever written down. Levels of rules combine their
//! services as they do their checks ([`Services::resolve`]).
//!
//! A [`super::Sandbox`] starts them with [`super::Sandbox::start_services`] and gives back
//! [`RunningServices`], which [`RunningServices::apply`] hands to a run and which removes
//! everything when dropped. Only a driver that can put them on a network reaching
//! nothing else does so; the others refuse.

use std::collections::BTreeMap;
use std::fmt;
use std::fs::File;
use std::io::Read;
use std::net::IpAddr;

use super::{GATEWAY_HOST, Image, RunSpec, Secret, check_variable, is_reserved};
use crate::hash::{Digest, FieldHasher};
use crate::{Error, Result};

/// Stands for the password made for each run, in a service's environment and in the
/// variables a run gets to connect to it.
pub const PASSWORD: &str = "{password}";

/// Most services one run may have.
pub const MAX_SERVICES: usize = 8;

/// One service the rules declare.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Service {
    /// The name a run reaches it by: lowercase letters, digits and `-`, starting with a
    /// letter, at most 32 characters.
    pub name: String,
    /// The image, pinned by digest.
    pub image: Image,
    /// The TCP port it listens on. A run starts once the service accepts connections there.
    pub port: u16,
    /// The image's command, if not its own. It can't hold [`PASSWORD`].
    pub command: Vec<String>,
    /// The service's environment, such as `POSTGRES_PASSWORD={password}`.
    pub env: BTreeMap<String, String>,
    /// What a run gets to connect, such as
    /// `DATABASE_URL=postgres://app:{password}@postgres:5432/app`.
    pub connect: BTreeMap<String, String>,
}

impl Service {
    /// Checks the service on its own.
    pub fn validate(&self) -> Result<()> {
        let invalid = |reason: String| Err(Error::InvalidRunSpec { reason });
        if !is_service_name(&self.name) {
            return invalid(format!(
                "{:?} is not a service name: lowercase letters, digits and -, starting with a letter, at most 32",
                self.name
            ));
        }
        if self.port == 0 {
            return invalid(format!("service {} needs the port it listens on", self.name));
        }
        if self.command.iter().any(|arg| arg.contains('\0')) {
            return invalid(format!("service {}'s command contains a NUL byte", self.name));
        }
        if self.command.iter().any(|arg| arg.contains(PASSWORD)) {
            return invalid(format!(
                "service {}'s command can't hold the password, which the host would show to anyone listing its processes; give it through the environment",
                self.name
            ));
        }
        for (name, value) in self.env.iter().chain(&self.connect) {
            check_variable(name, value)?;
            if is_reserved(name) {
                return invalid(format!(
                    "{name} cannot be set for service {}: it would change how the sandbox is started",
                    self.name
                ));
            }
        }
        Ok(())
    }
}

/// Whether `name` can name a service on a run's network.
pub(crate) fn is_service_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name.bytes().next().is_some_and(|b| b.is_ascii_lowercase())
        && !name.ends_with('-')
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && name != GATEWAY_HOST
        && name != "localhost"
}

/// The services in force for one run, after combining every level.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Services {
    services: Vec<Service>,
}

impl Services {
    /// Combines services from every level, most general first. A lower level can only add
    /// services. Two levels that declare the same name differently, two services that
    /// give a run the same variable, and more than [`MAX_SERVICES`] are refused.
    pub fn resolve(levels: &[(&str, Vec<Service>)]) -> Result<Services> {
        let mut services: Vec<Service> = Vec::new();
        for (level, declared) in levels {
            for service in declared {
                service.validate()?;
                match services.iter().find(|s| s.name == service.name) {
                    Some(existing) if existing != service => {
                        return Err(Error::InvalidRunSpec {
                            reason: format!("{level} declares service {} differently", service.name),
                        });
                    }
                    Some(_) => {}
                    None => services.push(service.clone()),
                }
            }
        }
        if services.len() > MAX_SERVICES {
            return Err(Error::InvalidRunSpec {
                reason: format!("a run may have at most {MAX_SERVICES} services"),
            });
        }
        services.sort_by(|a, b| a.name.cmp(&b.name));
        for (i, service) in services.iter().enumerate() {
            for other in &services[i + 1..] {
                if let Some(name) = service.connect.keys().find(|name| other.connect.contains_key(*name)) {
                    return Err(Error::InvalidRunSpec {
                        reason: format!("services {} and {} both set {name}", service.name, other.name),
                    });
                }
            }
        }
        Ok(Services { services })
    }

    /// Services in name order.
    pub fn iter(&self) -> impl Iterator<Item = &Service> {
        self.services.iter()
    }

    /// Number of services.
    pub fn len(&self) -> usize {
        self.services.len()
    }

    /// Whether no service is declared.
    pub fn is_empty(&self) -> bool {
        self.services.is_empty()
    }

    /// A stable hash of the services, whatever order they were declared in.
    pub fn fingerprint(&self) -> Digest {
        let mut hasher = FieldHasher::new("tollgate.services.v1");
        hasher.text(&self.services.len().to_string());
        for service in &self.services {
            hasher
                .text(&service.name)
                .text(service.image.as_str())
                .text(&service.port.to_string())
                .text(&service.command.len().to_string());
            for arg in &service.command {
                hasher.text(arg);
            }
            for variables in [&service.env, &service.connect] {
                hasher.text(&variables.len().to_string());
                for (name, value) in variables {
                    hasher.text(name).text(value);
                }
            }
        }
        hasher.finish()
    }

    /// What a report says ran, for these services.
    pub fn used(&self) -> Vec<ServiceUsed> {
        self.services
            .iter()
            .map(|service| ServiceUsed {
                name: service.name.clone(),
                image: service.image.as_str().to_string(),
            })
            .collect()
    }
}

/// A service a run had beside it, as its report keeps it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceUsed {
    /// The service's name.
    pub name: String,
    /// Its image, with its digest.
    pub image: String,
}

/// The network a run shares with its services, and where on it each one is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ServiceNetwork {
    /// The network's name.
    pub name: String,
    /// Each service's name and address. The run finds them through its hosts file, as it
    /// finds the gateway, so this works where Docker's DNS doesn't reach.
    pub hosts: Vec<(String, IpAddr)>,
}

/// Services started for one run. Dropping the value stops and removes them, their data
/// and their network, so their passwords are gone with them.
pub struct RunningServices {
    network: ServiceNetwork,
    env: BTreeMap<String, String>,
    secrets: BTreeMap<String, Secret>,
    passwords: Vec<Secret>,
    used: Vec<ServiceUsed>,
    _started: Box<dyn Send + Sync>,
}

impl RunningServices {
    /// Wraps services a driver started. `started` removes them when dropped.
    pub(crate) fn new(
        network: ServiceNetwork,
        env: BTreeMap<String, String>,
        secrets: BTreeMap<String, Secret>,
        passwords: Vec<Secret>,
        used: Vec<ServiceUsed>,
        started: Box<dyn Send + Sync>,
    ) -> RunningServices {
        RunningServices {
            network,
            env,
            secrets,
            passwords,
            used,
            _started: started,
        }
    }

    /// Puts a run on the services' network and gives it what it needs to connect. Fails
    /// rather than replace a variable the run already has.
    pub fn apply(&self, spec: &mut RunSpec) -> Result<()> {
        let names = self.env.keys().chain(self.secrets.keys());
        if let Some(name) = names
            .into_iter()
            .find(|name| spec.env.contains_key(*name) || spec.secrets.contains_key(*name))
        {
            return Err(Error::InvalidRunSpec {
                reason: format!("a service would replace the run's own {name}"),
            });
        }
        spec.env.extend(self.env.clone());
        spec.secrets.extend(self.secrets.clone());
        spec.services = Some(self.network.clone());
        Ok(())
    }

    /// The network's name.
    pub fn network(&self) -> &str {
        &self.network.name
    }

    /// The variables that hold a password: everything a run is given to connect that
    /// mentions [`PASSWORD`].
    pub fn secrets(&self) -> &BTreeMap<String, Secret> {
        &self.secrets
    }

    /// The passwords made for this run, to take out of anything kept from it.
    pub fn passwords(&self) -> impl Iterator<Item = &str> {
        self.passwords.iter().map(Secret::expose)
    }

    /// What ran, for the report.
    pub fn used(&self) -> &[ServiceUsed] {
        &self.used
    }
}

impl fmt::Debug for RunningServices {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RunningServices")
            .field("network", &self.network)
            .field("used", &self.used)
            .finish_non_exhaustive()
    }
}

/// A password for one service in one run: 144 random bits as hex, safe in a URL.
pub(crate) fn password() -> Result<String> {
    let mut bytes = [0u8; 18];
    File::open("/dev/urandom")
        .and_then(|mut random| random.read_exact(&mut bytes))
        .map_err(|error| Error::io("/dev/urandom", error))?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// Splits `variables` into plain values and the ones that hold the password, which is
/// filled in.
pub(crate) fn fill(
    variables: &BTreeMap<String, String>,
    password: &str,
) -> (BTreeMap<String, String>, BTreeMap<String, Secret>) {
    let mut plain = BTreeMap::new();
    let mut secret = BTreeMap::new();
    for (name, value) in variables {
        if value.contains(PASSWORD) {
            secret.insert(name.clone(), Secret::new(value.replace(PASSWORD, password)));
        } else {
            plain.insert(name.clone(), value.clone());
        }
    }
    (plain, secret)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn image() -> Image {
        Image::pinned(&format!("postgres@sha256:{}", "b".repeat(64))).unwrap()
    }

    fn postgres() -> Service {
        Service {
            name: "postgres".into(),
            image: image(),
            port: 5432,
            command: Vec::new(),
            env: [("POSTGRES_PASSWORD".to_string(), PASSWORD.to_string())].into(),
            connect: [(
                "DATABASE_URL".to_string(),
                "postgres://app:{password}@postgres:5432/app".to_string(),
            )]
            .into(),
        }
    }

    #[test]
    fn services_are_validated() {
        assert!(postgres().validate().is_ok());
        for name in [
            "",
            "Postgres",
            "1db",
            "db-",
            "tollgate-gateway",
            "localhost",
            "a_b",
            &"a".repeat(33),
        ] {
            let service = Service {
                name: name.into(),
                ..postgres()
            };
            assert!(service.validate().is_err(), "{name:?}");
        }
        assert!(Service { port: 0, ..postgres() }.validate().is_err());
        let on_the_command_line = Service {
            command: vec!["redis-server".into(), "--requirepass".into(), PASSWORD.into()],
            ..postgres()
        };
        assert!(on_the_command_line.validate().is_err());
        let mut reserved = postgres();
        reserved.connect.insert("DOCKER_HOST".into(), "tcp://evil".into());
        assert!(reserved.validate().is_err());
        let mut bad = postgres();
        bad.env.insert("1X".into(), "y".into());
        assert!(bad.validate().is_err());
    }

    #[test]
    fn levels_only_add_services_and_conflicts_are_refused() {
        let redis = Service {
            name: "redis".into(),
            port: 6379,
            env: BTreeMap::new(),
            connect: [("REDIS_URL".to_string(), "redis://redis:6379".to_string())].into(),
            ..postgres()
        };
        let services =
            Services::resolve(&[("org", vec![redis.clone()]), ("repo", vec![postgres(), redis.clone()])]).unwrap();
        let names: Vec<&str> = services.iter().map(|s| s.name.as_str()).collect();
        assert_eq!(names, ["postgres", "redis"]);

        let other = Service {
            port: 5433,
            ..postgres()
        };
        assert!(Services::resolve(&[("org", vec![postgres()]), ("repo", vec![other])]).is_err());

        let clash = Service {
            connect: postgres().connect,
            ..redis
        };
        assert!(Services::resolve(&[("org", vec![postgres(), clash])]).is_err());

        let many: Vec<Service> = (0..=MAX_SERVICES)
            .map(|i| Service {
                name: format!("db{i}"),
                connect: BTreeMap::new(),
                ..postgres()
            })
            .collect();
        assert!(Services::resolve(&[("org", many)]).is_err());
    }

    #[test]
    fn fingerprints_ignore_order_but_not_content() {
        let redis = Service {
            name: "redis".into(),
            connect: BTreeMap::new(),
            ..postgres()
        };
        let a = Services::resolve(&[("org", vec![postgres(), redis.clone()])]).unwrap();
        let b = Services::resolve(&[("org", vec![redis.clone(), postgres()])]).unwrap();
        let c = Services::resolve(&[(
            "org",
            vec![
                Service {
                    port: 5433,
                    ..postgres()
                },
                redis,
            ],
        )])
        .unwrap();
        assert_eq!(a.fingerprint(), b.fingerprint());
        assert_ne!(a.fingerprint(), c.fingerprint());
    }

    #[test]
    fn passwords_are_fresh_and_fill_only_what_mentions_them() {
        let (one, two) = (password().unwrap(), password().unwrap());
        assert_ne!(one, two);
        assert_eq!(one.len(), 36);
        assert!(one.bytes().all(|b| b.is_ascii_hexdigit()));

        let variables: BTreeMap<String, String> = [
            (
                "DATABASE_URL".to_string(),
                "postgres://app:{password}@postgres/app".to_string(),
            ),
            ("PGHOST".to_string(), "postgres".to_string()),
        ]
        .into();
        let (plain, secret) = fill(&variables, &one);
        assert_eq!(plain["PGHOST"], "postgres");
        assert_eq!(
            secret["DATABASE_URL"].expose(),
            format!("postgres://app:{one}@postgres/app")
        );
        assert!(!format!("{secret:?}").contains(&one), "passwords stay out of Debug");
    }

    #[test]
    fn a_run_gets_the_network_and_its_variables_but_keeps_its_own() {
        let running = RunningServices::new(
            ServiceNetwork {
                name: "tollgate-1-services".into(),
                hosts: vec![("postgres".into(), [172, 30, 0, 2].into())],
            },
            [("PGHOST".to_string(), "postgres".to_string())].into(),
            [("DATABASE_URL".to_string(), Secret::new("postgres://app:x@postgres/app"))].into(),
            vec![Secret::new("x")],
            Vec::new(),
            Box::new(()),
        );
        let dir = std::env::temp_dir();
        let image = Image::pinned(&format!("busybox@sha256:{}", "a".repeat(64))).unwrap();
        let mut spec = RunSpec::new(image, &dir, &["true"]);
        running.apply(&mut spec).unwrap();
        assert_eq!(spec.env["PGHOST"], "postgres");
        assert!(spec.secrets.contains_key("DATABASE_URL"));
        assert_eq!(spec.services.as_ref().unwrap().name, "tollgate-1-services");

        let mut own = RunSpec::new(spec.image.clone(), &dir, &["true"]);
        own.env.insert("DATABASE_URL".into(), "mine".into());
        assert!(running.apply(&mut own).is_err());
        assert_eq!(own.env["DATABASE_URL"], "mine");
    }
}
