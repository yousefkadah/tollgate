# Tollgate on a server

For one person, `./tollgate serve` on your own computer is all there is to it. This page is for a team that opens one Tollgate in the browser.

There are two ways. Both keep everything on machines of yours.

| | One Linux machine | A server and workers |
| --- | --- | --- |
| Good for | A few people | A company, or projects that need machines of their own |
| Agents run | On the same machine, in its Docker | On other machines, the workers |
| Database | SQLite, or Postgres | Postgres |
| What you start | One service | One Compose file |
| `https` | A web server you put in front | Included |

```mermaid
flowchart LR
    people([People]) -- https --> web[Caddy]
    subgraph server [Your server]
        web --> tollgate[Tollgate]
        queue[Queue] --- database[(Postgres)]
        tollgate --- database
    end
    subgraph private [Your own network]
        one[Worker 1<br>Docker] 
        two[Worker 2<br>Docker]
    end
    one -- asks for work --> tollgate
    two -- asks for work --> tollgate
    tollgate -- pull requests --> host[(GitHub, GitLab, …)]
```

## A server and workers

You need a Linux server with [Docker](https://docs.docker.com/engine/install/), a domain that leads to it, and ports 80 and 443 open.

**1. Get the Compose file.** It is `deploy/compose.yaml` in every release. Put it into an empty folder on the server.

**2. Make the settings.** This writes new keys and a database password into `.env`:

```sh
docker run --rm ghcr.io/yousefkadah/tollgate/server:<version> \
    tollgate:server-settings tollgate.example.com --private-address 10.0.0.5 > .env
chmod 600 .env
```

The private address is the server's own on your network, where the workers reach it. Agents' traffic to the model gateway goes there without `https`, so it must never be one the internet reaches: use your private network, a VPN or a tunnel.

Keep a copy of `.env` somewhere else. Nothing can open a backup's tokens without its `APP_KEY`.

**3. Start it, and make your account:**

```sh
docker compose up --detach
docker compose run --rm server tollgate:setup
```

The second one prints a link that works for an hour. Caddy gets a certificate for your domain by itself.

**4. Register at least two workers.** The checks of a run never go to the worker that ran its agent.

```sh
docker compose run --rm server tollgate:add-worker 1 --name build-1 --location private --max-data-class internal
```

It prints the worker's token once. On the worker, which needs Docker, unpack the same release and put this into its `.env`:

```ini
TOLLGATE_COORDINATOR_URL=https://tollgate.example.com
TOLLGATE_WORKER_TOKEN=<the token>
TOLLGATE_GATEWAY_HOST=10.0.0.5
TOLLGATE_GATEWAY_PORT=8000
```

Then `./tollgate tollgate:worker` asks for work until you stop it. Workers call the server. Nothing calls them, so they need no open port.

**5. Name your models' keys** in the server's `.env`, such as `ANTHROPIC_API_KEY`, then `docker compose up --detach` again. Agents never see them.

## One Linux machine

You need Docker on it, and a web server in front for `https`. [Caddy](https://caddyserver.com) does that with two lines.

```sh
sudo useradd --system --home-dir /opt/tollgate --groups docker tollgate
sudo tar -xzf tollgate-<version>-x86_64-unknown-linux-gnu.tar.gz --strip-components 1 --one-top-level=/opt/tollgate
cd /opt/tollgate
sudo cp .env.example .env
```

Set these in `.env`, and the two keys that `./tollgate key:generate --show` and `./tollgate tollgate:evidence-key` print:

```ini
APP_ENV=production
APP_DEBUG=false
APP_URL=https://tollgate.example.com
TOLLGATE_TRUSTED_PROXIES=127.0.0.1
TOLLGATE_BACKUP_DIR=storage/backups
```

Then:

```sh
sudo chown -R tollgate storage
sudo chown tollgate .env && sudo chmod 600 .env
sudo cp deploy/tollgate.service /etc/systemd/system/
sudo systemctl enable --now tollgate
sudo -u tollgate ./tollgate tollgate:setup
```

Tollgate listens on `127.0.0.1:8000`, so point your web server there. Agents reach its model gateway through a listener opened for each run alone. If your firewall blocks containers, let `docker0` in. The user `tollgate` may use Docker, which is as good as being root on that machine, so let it run nothing else.

## Backups

With `TOLLGATE_BACKUP_DIR` set, as it is in the Compose file, Tollgate makes a backup every day while it runs, and keeps the last 14. The **Exports** page shows them, and your dashboard says so if they stop. To make one now:

```sh
docker compose run --rm server tollgate:backup      # or ./tollgate tollgate:backup
docker compose cp server:/backups ./backups         # copy them off the server
```

One file holds the whole database and every delivered change. It has what the database has: people's addresses, hashed passwords, encrypted tokens and your tasks. Keep it as safe as the database. The keys in `.env` aren't in it.

To put one back, start with an empty Tollgate that has the same `APP_KEY`. It never writes over anything:

```sh
docker compose up --detach database
docker compose run --rm --no-TTY server tollgate:restore - < tollgate-2027-01-31-120000.tar.gz
docker compose up --detach
```

What happened after the backup is undone. That includes people you removed and tokens you cancelled, so look at the **People** page first. Runs that were under way are stopped, and everyone signs in again. Try it once before you need it.

## A new version

Read its part of [CHANGELOG.md](../CHANGELOG.md), make a backup, then:

- **Compose:** set `TOLLGATE_VERSION` in `.env` and run `docker compose up --detach`. The database is brought up to date before the server starts.
- **One machine:** put the new files over the old ones and `sudo systemctl restart tollgate`.

Update the workers to the same version right after. To go back, restore the backup with the version that made it: an older Tollgate doesn't read a newer database.

## What is open, and to whom

| Port | Who reaches it | What it is |
| --- | --- | --- |
| 80, 443 | Everyone who should open Tollgate | Caddy, `https` |
| 8000 on the private address | Your workers only | The model gateway and the worker routes, without `https` |
| Postgres | Nobody outside the Compose file | |

Tollgate answers only the host in `APP_URL` and those in `TOLLGATE_HOSTS`. It believes only the proxies in `TOLLGATE_TRUSTED_PROXIES` about who is asking. The container runs as a user without rights, writes only to its own two folders, and has no way to Docker.
