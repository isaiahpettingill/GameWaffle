# Host a GameWaffle relay

The relay hosts the game list, OAuth sign-in and multiplayer input history. Each GameWaffle Player runs the cartridge locally. A game starts when its host joins and supports up to four accounts, including the host. Guests can join a running game and catch up to the host.

## Set up the server

Install the repository's Node.js dependencies with `npm ci`. Create a configuration file outside the checkout and keep it readable only by the service account. Use the providers you want to offer.

```json
{
  "publicUrl": "https://waffle.example.org",
  "bind": "127.0.0.1",
  "port": 8787,
  "oauth": {
    "discord": { "clientId": "YOUR_CLIENT_ID", "clientSecret": "YOUR_CLIENT_SECRET" },
    "github": { "clientId": "YOUR_CLIENT_ID", "clientSecret": "YOUR_CLIENT_SECRET" },
    "google": { "clientId": "YOUR_CLIENT_ID", "clientSecret": "YOUR_CLIENT_SECRET" }
  },
  "allow": ["discord:123456789", "github:23456789"],
  "deny": ["google:345678901234567890"]
}
```

Register the callback URLs for the providers you enable. Substitute the public HTTPS origin in your configuration.

| Provider | Callback path | Registration |
| --- | --- | --- |
| Discord | `/auth/discord/callback` | [Discord OAuth2](https://docs.discord.com/developers/topics/oauth2) |
| GitHub | `/auth/github/callback` | [GitHub OAuth app authorization](https://docs.github.com/en/apps/oauth-apps/building-oauth-apps/authorizing-oauth-apps) |
| Google | `/auth/google/callback` | [Google OpenID Connect](https://developers.google.com/identity/openid-connect/openid-connect) |

For Google, create a Web application OAuth client. Players see their provider and account ID after signing in, including when the relay denies access. Use those IDs for `allow` and `deny` entries. If you omit `allow`, any account from an enabled provider can sign in unless it appears in `deny`. An empty `allow` list denies all accounts. `deny` takes precedence. Restart the relay after editing its configuration.

```sh
npm run relay -- /path/to/relay.json
```

Point the public HTTPS origin at the relay through a TLS reverse proxy. Forward all paths to the configured bind address and port. Preserve `Content-Length` for cartridge uploads and allow request bodies up to 256 MiB. The relay also accepts loopback HTTP for development.

The defaults are 16 active games, 512 MiB total cartridge storage and a three-hour play limit per game. Set `maxGames`, `maxStoredMiB` and `sessionMinutes` to adjust them. The relay keeps sessions and shared cartridges in memory. A server restart ends running games and requires players to sign in again. When the host leaves, the game closes for everyone.

## Host or join a game

1. On desktop, open GameWaffle Player and press **F7**. For hosting or joining with a local file, choose a cartridge in the lobby or open one before pressing **F7**. You can also launch the desktop player with `--online [file.waffle]`.
2. On Android, select **Online play** in the game library menu. To host or join with a local file, use **Online play with cartridge…** or long-press a game in your library.
3. Select **Add server** and enter its HTTPS address. Open the sign-in page, choose a provider and paste the one-time code back into the app.
4. Select **Host** to start your cartridge or select an existing game to join. Use **Refresh** to see recently started games.

Shareable cartridges download automatically when a guest joins without a matching copy. In Studio, turn off **Let players download this cartridge when they join** under **Game → Online play** and export a new cartridge to make it private. Players need the exact same file for a private game. A fresh export may have a different hash, so distribute the original file separately. Private cartridges stay on the host and guests' devices. The relay checks a room-specific digest to confirm that the guest has the same file.
