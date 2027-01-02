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

It prints the worker's token once. On the worker, which needs Docker and Git, unpack the same release and put this into its `.env`:

```ini
TOLLGATE_COORDINATOR_URL=https://tollgate.example.com
TOLLGATE_WORKER_TOKEN=<the token>
TOLLGATE_GATEWAY_HOST=10.0.0.5
TOLLGATE_GATEWAY_PORT=8000
```

Then `./tollgate tollgate:worker` asks for work until you stop it. Workers call the server. Nothing calls them, so they need no open port.

**5. Name your models' keys** in the server's `.env`, such as `ANTHROPIC_API_KEY`, then `docker compose up --detach` again. Agents never see them.

## One Linux machine

You need Docker and Git on it, and a web server in front for `https`. [Caddy](https://caddyserver.com) does that with two lines. With Postgres instead of SQLite, backups need its client programs too.

```sh
sudo useradd --system --home-dir /opt/tollgate/storage --groups docker tollgate
sudo tar -xzf tollgate-<version>-x86_64-unknown-linux-gnu.tar.gz \
    --no-same-owner --strip-components 1 --one-top-level=/opt/tollgate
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

With `TOLLGATE_BACKUP_DIR` set, as it is in the Compose file, Tollgate makes a backup every day while it runs, and those of the last 14 days stay. The **Exports** page shows them, and your dashboard says so if they stop. To make one now:

```sh
docker compose run --rm server tollgate:backup     # with Compose
sudo -u tollgate ./tollgate tollgate:backup        # on one machine
```

One file holds the whole database and every delivered change. It has what the database has: people's addresses, hashed passwords, encrypted tokens and your tasks. Keep it as safe as the database. The keys in `.env` aren't in it, and neither are files attached to a wish whose tasks haven't started.

**Copy them to another computer**, because a server that is lost takes its backups with it. With Compose, get them out first with `docker compose cp server:/backups/. ./backups`. Then fetch the folder from the other computer, with `scp -r` for example.

### Putting one back

A backup goes only into an empty Tollgate with the same `APP_KEY`, and never writes over anything. So put the one you have aside first.

With Compose, once the backup is in `./backups` and on another computer:

```sh
docker compose down
docker volume rm tollgate_database tollgate_storage
docker compose run --rm --no-TTY server tollgate:restore - < backups/tollgate-2027-01-31-120000.tar.gz
docker compose up --detach
```

Don't use `docker compose down --volumes` here: it removes the backups too.

On one machine, in `/opt/tollgate`:

```sh
sudo systemctl stop tollgate
sudo mv storage storage-before
sudo mkdir -p storage/app storage/logs && sudo chown -R tollgate storage
sudo -u tollgate ./tollgate tollgate:restore storage-before/backups/tollgate-2027-01-31-120000.tar.gz
sudo systemctl start tollgate
```

With Postgres there, name a new database in `DATABASE_URL` as well.

**Then it waits.** It starts nothing, sends nothing and renews no sign-in until a chief engineer presses **Go on from here** on the dashboard. That way you can try a backup on another computer without two Tollgates doing the same work. Do that once before you need it.

What happened after the backup is undone:

- People you removed and tokens you cancelled are back, so look at the **People** page first. Everyone signs in again.
- Runs that were under way are stopped. New ones get much higher numbers, so none has the number of a run that isn't in the backup.
- Marked tickets no longer start by themselves, because those that did since would start again. Switch them on again on the **Autopilot** page.
- A service may have ended a sign-in that was renewed since. The **Integrations** page says which, and you connect it again there.

## A new version

Read its part of [CHANGELOG.md](../CHANGELOG.md) and make a backup. With Compose, set `TOLLGATE_VERSION` in `.env` and run `docker compose up --detach`. On one machine:

```sh
sudo systemctl stop tollgate
sudo tar -xzf tollgate-<version>-x86_64-unknown-linux-gnu.tar.gz \
    --no-same-owner --exclude '*/storage' --strip-components 1 --one-top-level=/opt/tollgate
sudo systemctl start tollgate
```

Both bring the database up to date before Tollgate starts. Update the workers to the same version right after. To go back, restore the backup with the version that made it: an older Tollgate doesn't read a newer database.

## Connecting your services

A chief engineer connects services on the Integrations page, as on a computer of their own. A service sends people back to the address they opened Tollgate at, and only to addresses it knows. Three things make that one press for everyone on the server:

- **GitLab, Linear, Azure DevOps and PagerDuty** have to be told about your Tollgate once, because they send people back only to addresses they were told. Press **Connect** there, and the page says where to do that and what to enter. Put the public ID you get into `.env` as `TOLLGATE_GITLAB_APP_ID`, `TOLLGATE_LINEAR_APP_ID`, `TOLLGATE_AZURE_DEVOPS_APP_ID` or `TOLLGATE_PAGERDUTY_APP_ID`, and start Tollgate again. No secret goes with it.
- **Jira** is connected through Atlassian's server for AI tools, which knows only computers of one's own by itself. An Atlassian administrator allows your server once: in Atlassian Administration, choose your organization, **Connectors**, **Atlassian MCP server**, then **Add domain**, and enter its address, such as `https://tollgate.example.com`. A token works without that.
- **Bitbucket and Slack** let only an app with a secret sign people in. Register one of your own at each, put its ID and its secret into `.env`, and start Tollgate again. Without them Bitbucket takes a token there, and Slack the address of a channel.
  - **Bitbucket:** open your workspace's settings, then **OAuth clients** and **Create OAuth client**. Choose **Authorization code**. The callback URL is `https://tollgate.example.com/integrations/callback/bitbucket.org`. Under **Scopes**, tick **Account: Read**, **Repositories: Write** and **Pull requests: Write**. Its client ID is `TOLLGATE_BITBUCKET_APP_ID`, and its secret `TOLLGATE_BITBUCKET_APP_SECRET`.
  - **Slack:** [create an app](https://api.slack.com/apps?new_app=1). Under **OAuth & Permissions**, add the redirect URL `https://tollgate.example.com/notifications/slack` and the bot scope `incoming-webhook`. Its client ID is `TOLLGATE_SLACK_APP_ID`, and its client secret `TOLLGATE_SLACK_APP_SECRET`. Slack sends people back only over `https`.

[A system you built yourself](GUIDE.md#a-system-you-built-yourself) may send people back only to addresses it knows too. Then whoever runs it allows your server's, which the page shows. In `.env` you can give it [its name and its logo](GUIDE.md#a-system-you-built-yourself), so that everyone finds it under that name and connects it with one press.

GitHub, Datadog and Sentry need neither. Sentry can't send people back to your server, so there they allow a short code that is already filled in, and the page goes on by itself. Tell them to allow only a code that your Tollgate shows, never one that somebody sent them. If you set `TOLLGATE_SENTRY_APP_ID`, your own app is used as before.

On a computer of one's own, Bitbucket and Slack are connected through [Tollgate's sign-in server](https://github.com/yousefkadah/tollgate/tree/main/sign-in-server). It sends nobody back to a server like yours. If you move a Tollgate from a computer to your server with a backup, a Bitbucket that was connected there goes on being renewed through it, until you connect it again. With `TOLLGATE_SIGN_IN_SERVER=off`, Tollgate uses it nowhere.

## Let your team sign in with Microsoft or GitHub

If your company has Microsoft 365, a chief engineer sets this up under **People**. [The guide](GUIDE.md#sign-in-with-microsoft) says how. Microsoft sends people back to `https://tollgate.example.com/auth/microsoft/callback`, so `APP_URL` has to be the address your team opens. If you tried it on your own computer first, add the server's address to the same app at Microsoft.

With GitHub, the members of your organization there come in. [The guide](GUIDE.md#sign-in-with-github) says how. GitHub makes the app for the address in `APP_URL`, so set that first. If you tried it on your own computer, let GitHub make a new app from the server's page. Whoever does that needs a password there, which `tollgate:reset-password <email> --without-github` gives them if they signed in with GitHub before.

A sign-in holds for `TOLLGATE_SSO_HOURS`, 12 by default. With `TOLLGATE_PASSWORD_SIGN_IN=false`, nobody new gets a password once a chief engineer has connected their Microsoft or GitHub account. Whoever has a password keeps it until they connect theirs.

The app at Microsoft or GitHub decides who may sign in as whom. Let someone own it who looks after your accounts there and approves nothing in Tollgate. If Microsoft doesn't let anyone in any more, `tollgate:reset-password <email> --without-microsoft` gives someone a password, and `--without-github` does so for GitHub.

## What is open, and to whom

| Port | Who reaches it | What it is |
| --- | --- | --- |
| 80, 443 | Everyone who should open Tollgate | Caddy, `https` |
| 8000 on the private address | Your workers only | The model gateway and the worker routes, without `https` |
| Postgres | Nobody outside the Compose file | |

Tollgate answers only the host in `APP_URL` and those in `TOLLGATE_HOSTS`. Where `APP_URL` is on `localhost`, it answers to `127.0.0.1` too, because some services send people back only there. It believes only the proxies in `TOLLGATE_TRUSTED_PROXIES` about who is asking. The container runs as a user without rights, writes only to its own two folders, and has no way to Docker.
