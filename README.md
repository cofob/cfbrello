# cfbrello

A kanban board for one person, with an MCP server for your agents. It is one static binary, or a Cloudflare Worker.

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/board-dark.webp">
  <img src="docs/board.webp" alt="A board with three lists, and the Inbox next to it">
</picture>

Boards, an Inbox, a planner, checklists, attachments, search, automations, an archive, and live updates. The web app can be installed on phones, and there is a [native app for Android](#android).

![An open card next to the board](docs/card.webp)

![A board, a card, and the planner on a phone](docs/phone.webp)

## Run

In Keycloak, create the client `cfbrello`: client authentication on, standard flow, PKCE `S256`, and the redirect URI `https://<host>/auth/callback`.

### Binary

Put it behind an HTTPS proxy that keeps the `Host` header.

```sh
export CFBRELLO_PUBLIC_URL=https://board.example.com
export CFBRELLO_OIDC_CLIENT_SECRET=…
export CFBRELLO_OWNER_SUB=…   # the sign-in page shows your ID
./cfbrello                    # --help shows all options, also for S3
```

Or as a container, with the same variables and the data in `/data`:

```sh
docker run -p 127.0.0.1:8080:8080 -v cfbrello:/data -e CFBRELLO_PUBLIC_URL -e CFBRELLO_OIDC_CLIENT_SECRET \
  -e CFBRELLO_OWNER_SUB ghcr.io/cofob/cfbrello
```

### NixOS

```nix
{
  inputs.cfbrello.url = "github:cofob/cfbrello";
  # In the modules of the machine:
  imports = [ inputs.cfbrello.nixosModules.default ];
  services.cfbrello = {
    enable = true;
    domain = "board.example.com";
    ownerSub = "…";
    clientSecretFile = config.age.secrets.cfbrello.path;
    nginx = true;   # with a certificate from ACME
  };
}
```

### Cloudflare Workers

It uses D1, R2, and KV. The first deployment creates them.

```sh
cd cloudflare && npm ci
echo 'CFBRELLO_OIDC_CLIENT_SECRET=…' > .env
npx wrangler deploy --secrets-file .env --domain board.example.com
npm run migrate               # for an update, run this before the deployment
```

Sign in to see your ID, add it to `.env` as `CFBRELLO_OWNER_SUB`, and deploy again. Files can have up to 95 MB, and large ones need the Paid plan.

## Android

Install `cfbrello-X.Y.Z.apk` from the [releases](https://github.com/cofob/cfbrello/releases) on Android 11 or newer. Enter the address of your server, which needs version 0.3.0 or newer and HTTPS, and approve the app in the browser.

The app also works without a connection: it keeps a copy of your boards, and sends your changes later. On a foldable phone, it shows the board and a card next to each other. You can end its access in Settings → Connections.

## Archive

In the automations of a list, set after how many days its cards go to the archive. The time starts when a card comes into the list. The archive has a search and filters, and you can restore or delete things there.

## Google Calendar and Google Tasks

Cards with a time are events in the calendar `cfbrello`, and cards with only a date are tasks. Changes go in both directions, new tasks come into the Inbox, and the planner shows your other calendars. A card can have a start, and then its event has this period. Without a start, the event has 30 minutes and ends when the card is due.

Events of your other calendars can be cards: choose a board and a label for a calendar in Settings → Connections. Cards show the events of the next 30 days, and only Google changes their titles and dates. A series has one card with its next event. When this event is over or the card is done, the card gets the dates of the one after it. A card of an event that does not repeat is done when the event is over.

A list can take cards by their date: for today, for this week, or for later. Open cards with a date move between these lists of a board. The days follow the time zone of your Google Calendar, or UTC without a connection.

In Google Cloud, enable the Calendar API and the Tasks API, and create an OAuth client for a web application with the redirect URI `https://<host>/auth/google/callback`. Publish the app: in the status "Testing", the access ends after 7 days. Then set `CFBRELLO_GOOGLE_CLIENT_ID` and `CFBRELLO_GOOGLE_CLIENT_SECRET`, and connect in Settings → Connections.

## MCP

Add `https://<host>/mcp` to your client and approve it in the browser. Agents can archive boards, lists, and cards, but they cannot delete them.

`read_updates` returns what others changed since the last call, or since a given time. Each connection has its own position, so chats that use the same connection share it.

## Develop

```sh
nix develop
(cd web && npm ci && npm run build)
cargo run --example mock_oidc &   # signs in everybody as "owner"
cargo run -- --public-url http://localhost:8080 --oidc-issuer http://127.0.0.1:9000 --owner-sub owner
```

`cargo test` runs the tests. With `CFBRELLO_TEST_WORKER=1`, they use the Worker from `cloudflare/build.sh`. `scripts/build.sh` makes the static binaries.

The app is in `android/` and uses the Android kit of [cofob/design-system](https://github.com/cofob/design-system):

```sh
nix develop .#android   # or JDK 21 and the Android SDK
android/scripts/design-system.sh
cd android && ./gradlew installDebug
```

`android/scripts/test-server.sh ./gradlew testDebugUnitTest` runs its tests with a server from `cargo build`.

For a release, set the version in `Cargo.toml` and push the tag `vX.Y.Z` or `vX.Y.Z-rc.N`. The secrets `ANDROID_KEYSTORE` (in Base64) and `ANDROID_KEYSTORE_PASSWORD` have the key for the app.
