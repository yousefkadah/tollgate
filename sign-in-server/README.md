# Tollgate's sign-in server

Tollgate connects a service by sending you there: you allow it, and you come back connected. Bitbucket and Slack let only an app with a secret do that. Tollgate runs on your own computer and anyone can read its code, so a secret in it would be none. This small server keeps the secrets instead, and does nothing else.

It is one file, [worker.js](worker.js), without packages.

## What passes through it

| When | What passes through |
| --- | --- |
| You connect Bitbucket | The access Bitbucket gives you |
| Tollgate uses that connection | The renewal of that access, every hour or two |
| You connect Slack | The address of the channel you choose, once |

Your code, your changes and your messages never do. Tollgate talks to Bitbucket and Slack itself, and every other service is connected without this server.

It stores nothing and writes nothing down. It sends people back only to `localhost` or `127.0.0.1`, so a link that somebody made up can't lead your access to them. And only whoever started a sign-in can finish it.

What it can't tell is your Tollgate from another program on your computer, or from a page that one shows. Such a program can send you to Bitbucket in Tollgate's name too, and gets the access if you allow it. So allow Tollgate there only when you have just pressed **Connect** in yours.

## Whom you trust

Whoever runs this server could read what passes through it, and so could someone who breaks into its account. If that isn't for you, Tollgate works without it:

- Connect Bitbucket with a token, and Slack with a channel's address, under **Another way** and **Paste an address instead**.
- Set `TOLLGATE_SIGN_IN_SERVER=off`, and Tollgate no longer offers this way to anyone who uses it.
- If you run Tollgate as a server, [register apps of your own](../docs/SERVER.md#connecting-your-services). Then nothing passes through this one.

## Putting it online

Tollgate's own server is at `https://connect.tollgate-app.workers.dev`. Only the people who release Tollgate need what follows, or who release a version of their own. It runs on a free Cloudflare account, which takes 100,000 requests a day.

1. Put it online, from this folder. Cloudflare's tool asks you to allow it in your browser, and then names the server's address. It begins with the `name` in [wrangler.jsonc](wrangler.jsonc):

   ```sh
   npx wrangler deploy
   ```

2. At Bitbucket, open the workspace's settings, then **OAuth clients** and **Create OAuth client**. Choose **Authorization code** and leave **Client credentials** off. The callback URL is `https://<address>/bitbucket/back`. Under **Scopes**, tick **Account: Read**, **Repositories: Write** and **Pull requests: Write**. The app is gone when its workspace is, and in 2026 Bitbucket deleted free workspaces that were empty or that nobody had used for six months. So take one that is in use.
3. At Slack, [create an app](https://api.slack.com/apps?new_app=1) from the manifest below. Then activate its public distribution under **Manage Distribution**, or only your own workspace can use it.
4. At Cloudflare, open the Worker's **Settings**, then **Variables and Secrets**, and add these four with the type **Secret**: `BITBUCKET_ID`, `BITBUCKET_SECRET`, `SLACK_ID` and `SLACK_SECRET`. Until both of a service are there, the server says it can't connect that one yet.
5. Connect Bitbucket twice with the same account. It has to ask you both times. If it ever doesn't, a page on your computer could get your access without you noticing, and this server has to ask you itself first.
6. Put the address into `SERVER` in [secret_app.rs](../src/integrations/secret_app.rs).

Every release keeps the address it came with, so the server has to stay online there for as long as people use that release. Cloudflare calls its free `workers.dev` addresses fit for small projects. If Tollgate gets a domain of its own one day, later releases can use that one, while the server goes on answering at the old address too.

The manifest of the Slack app:

```json
{
  "display_information": { "name": "Tollgate" },
  "features": { "bot_user": { "display_name": "Tollgate" } },
  "oauth_config": {
    "scopes": { "bot": ["incoming-webhook"] },
    "redirect_urls": ["https://<address>/slack/back"]
  }
}
```

Protect the Cloudflare account with a second step at sign-in, and don't switch the server's logs on: they would hold the codes people come back with. If a secret leaks, make a new one at Bitbucket or Slack and enter it here. Whoever is connecting at that moment starts again.

`npm test` in the folder above runs the tests in [worker.test.js](worker.test.js).
