//! Where a Postgres database is, for Postgres's own programs.

use laravel::process::Process;

/// The parts of a database's address its own programs need.
#[derive(Debug, PartialEq, Eq)]
pub struct Address {
    pub database: String,
    /// Everything else, by the variables Postgres's programs read. The password is among them,
    /// because what stands on a command line can be read by everyone on the computer.
    variables: Vec<(&'static str, String)>,
}

impl Address {
    /// Reads `postgres://user:password@host:port/database?sslmode=…`.
    pub fn read(url: &str) -> laravel::Result<Address> {
        let broken = || laravel::Error::msg("DATABASE_URL isn't the address of a Postgres database.");
        let (_, rest) = url.split_once("://").ok_or_else(broken)?;
        let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
        let (place, database) = rest.split_once('/').unwrap_or((rest, ""));
        let (who, server) = place.rsplit_once('@').unwrap_or(("", place));
        let (user, password) = who.split_once(':').unwrap_or((who, ""));
        let (host, port) = match server.rsplit_once(':') {
            // The colons of an IPv6 address stand inside its brackets.
            Some((host, port)) if !port.contains(']') => (host, port),
            _ => (server, ""),
        };
        let host = host.trim_start_matches('[').trim_end_matches(']');
        let mut database = plain(database);
        let mut variables = vec![
            (
                "PGHOST",
                if host.is_empty() {
                    "localhost".into()
                } else {
                    plain(host)
                },
            ),
            ("PGPORT", plain(port)),
            (
                "PGUSER",
                if user.is_empty() {
                    "postgres".into()
                } else {
                    plain(user)
                },
            ),
            ("PGPASSWORD", plain(password)),
        ];
        for (name, value) in query.split('&').filter_map(|pair| pair.split_once('=')) {
            let variable = match name {
                "host" => "PGHOST",
                "port" => "PGPORT",
                "user" => "PGUSER",
                "password" => "PGPASSWORD",
                "sslmode" | "ssl-mode" => "PGSSLMODE",
                "sslrootcert" => "PGSSLROOTCERT",
                "sslcert" => "PGSSLCERT",
                "sslkey" => "PGSSLKEY",
                "options" => "PGOPTIONS",
                "dbname" => {
                    database = plain(value);
                    continue;
                }
                _ => continue,
            };
            variables.retain(|(name, _)| *name != variable);
            variables.push((variable, plain(value)));
        }
        variables.retain(|(_, value)| !value.is_empty());
        if database.is_empty() {
            return Err(broken());
        }
        Ok(Address { database, variables })
    }

    /// `process`, told where the database is.
    pub fn on(&self, process: Process) -> Process {
        process.envs(self.variables.iter().map(|(name, value)| (*name, value.as_str())))
    }
}

/// `text` with its `%40` and the like as what they stand for.
fn plain(text: &str) -> String {
    let mut bytes = Vec::with_capacity(text.len());
    let mut rest = text.as_bytes();
    while let [first, after @ ..] = rest {
        let hex = |byte: u8| (byte as char).to_digit(16);
        match (first, after) {
            (b'%', [high, low, after @ ..]) if hex(*high).is_some() && hex(*low).is_some() => {
                let byte = hex(*high).unwrap_or_default() * 16 + hex(*low).unwrap_or_default();
                bytes.push(byte as u8);
                rest = after;
            }
            _ => {
                bytes.push(*first);
                rest = after;
            }
        }
    }
    String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_read_as_the_database_driver_reads_it() {
        let all = Address::read("postgres://me:p%40ss%3Aword@[::1]:5433/my%20data?sslmode=require&pool=3").unwrap();
        assert_eq!(all.database, "my data");
        assert_eq!(
            all.variables,
            [
                ("PGHOST", "::1".to_string()),
                ("PGPORT", "5433".into()),
                ("PGUSER", "me".into()),
                ("PGPASSWORD", "p@ss:word".into()),
                ("PGSSLMODE", "require".into()),
            ]
        );
        let short = Address::read("postgres://postgres@127.0.0.1/tollgate").unwrap();
        assert_eq!(short.database, "tollgate");
        assert_eq!(
            short.variables,
            [("PGHOST", "127.0.0.1".to_string()), ("PGUSER", "postgres".into())]
        );
        let socket = Address::read("postgres:///tollgate?host=/var/run/postgresql&user=me").unwrap();
        assert_eq!(
            socket.variables,
            [("PGHOST", "/var/run/postgresql".to_string()), ("PGUSER", "me".into())]
        );
        assert!(Address::read("postgres://postgres@127.0.0.1").is_err());
        assert!(Address::read("tollgate").is_err());
    }
}
