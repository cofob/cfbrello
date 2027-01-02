# Self-host cfbrello

Run the Linux binary as a single systemd service. Put nginx with HTTPS in front of it. Keep the existing public URL when moving from Cloudflare.

## Settings

| Environment variable | Value |
| --- | --- |
| `CFBRELLO_PUBLIC_URL` | Public HTTPS origin, required on Linux. Set it on the Worker too so scheduled jobs have the right origin. |
| `CFBRELLO_LISTEN` | Listen address and port. Default `127.0.0.1:8080`. Use a private interface if nginx is on another host. |
| `CFBRELLO_DATA_DIR` | Directory with `cfbrello.db` and, with file storage, `blobs/`. Default `data`. |
| `CFBRELLO_MAX_UPLOAD_MB` | Upload limit. Default 100 on Linux and 95 on the Worker. Set the nginx limit at least as high. |
| `READ_ONLY` | Set to `1` to freeze writes and background jobs. HTTP and MCP writes return 503 with `Retry-After`. The Linux process needs an existing database at the current migration. |
| `CFBRELLO_OIDC_ISSUER`, `CFBRELLO_OIDC_CLIENT_ID`, `CFBRELLO_OWNER_SUB` | Keep the current issuer, client ID and owner subject. |
| `CFBRELLO_OIDC_CLIENT_SECRET` or `CFBRELLO_OIDC_CLIENT_SECRET_FILE` | OIDC client secret. |
| `CFBRELLO_GOOGLE_CLIENT_ID`, `CFBRELLO_GOOGLE_CLIENT_SECRET` or `CFBRELLO_GOOGLE_CLIENT_SECRET_FILE` | Existing Google OAuth client for Calendar and Tasks. Set both the ID and the secret to enable it. |
| `CFBRELLO_FCM_APP_FILE`, `CFBRELLO_FCM_SERVICE_ACCOUNT_FILE` | Firebase app configuration and service account JSON files. Use the same Firebase project to keep existing Android registrations. On the Worker the JSON values are in `CFBRELLO_FCM_APP` and `CFBRELLO_FCM_SERVICE_ACCOUNT`. |
| `CFBRELLO_MAIL_FROM`, `CFBRELLO_SMTP_URL`, `CFBRELLO_SMTP_USER` | SMTP sender, server and optional username. Linux uses SMTP in place of Cloudflare Email Service. |
| `CFBRELLO_SMTP_PASSWORD` or `CFBRELLO_SMTP_PASSWORD_FILE` | SMTP password if required by the server. |
| `CFBRELLO_S3_BUCKET`, `CFBRELLO_S3_ENDPOINT`, `CFBRELLO_S3_REGION` | Bucket, S3 endpoint and signing region. Default region `us-east-1`. Custom endpoints use path-style requests. Omit the bucket to use the file system. |
| `CFBRELLO_S3_ACCESS_KEY_ID`, `CFBRELLO_S3_SECRET_ACCESS_KEY` or `CFBRELLO_S3_SECRET_ACCESS_KEY_FILE` | S3 credentials with list, read, write and delete access to the bucket. |
| `RUST_LOG` | Server log filter. Default `info`. |

Keep secrets in a restricted environment file or use the `_FILE` settings with systemd credentials. Run under its own user and give that user ownership of the data directory. Back up the database using SQLite's backup API or with the server stopped. Back up the object storage too.

```ini
[Unit]
After=network-online.target
Wants=network-online.target

[Service]
User=cfbrello
StateDirectory=cfbrello
Environment=CFBRELLO_DATA_DIR=/var/lib/cfbrello
EnvironmentFile=/etc/cfbrello.env
ExecStart=/usr/local/bin/cfbrello
Restart=on-failure

[Install]
WantedBy=multi-user.target
```

Proxy to the listen address over HTTP and preserve the public Host. Turn off proxy buffering for server-sent events and allow long reads on `/api/events` and `/mcp`. The configured public origin controls links, cookies and origin checks. The application does not use a forwarded client IP header. `GET /healthz` checks that the process is serving requests. SIGTERM closes live streams and lets current requests and jobs finish.

The Linux process archives cards, sorts by date, sends reminders and mail, and deletes expired rows and unused files once per minute. Google sync and Firebase wakeups run in their own loops when configured. SQLite serializes batches on one connection. Live streams wake on local changes. OIDC metadata and client documents use a short-lived in-memory cache in place of KV.

## Cutover

1. Prepare the service, proxy, SMTP and blob storage, with the service stopped. Use a dedicated S3 bucket or an empty `blobs/` directory. Configure the `r2` and `s3` remotes in rclone with path-style addressing for the S3 endpoint. Make an initial copy while the Worker is still running.

   ```sh
   rclone copy r2:SOURCE_BUCKET s3:DESTINATION_BUCKET
   # For local file storage, use the data directory instead.
   rclone copy r2:SOURCE_BUCKET /var/lib/cfbrello/blobs
   ```

2. Set `READ_ONLY=1` on the Worker. Check a read, a rejected write, and that further cron invocations skip their work. Let in-flight requests and jobs from the previous version finish before taking the final export. Keep the Worker frozen throughout the move.
3. Export D1 with all schema and data. Run Wrangler from the `cloudflare/` directory of the Worker checkout. Use the SQLite CLI compatibility mode because card search uses FTS5. Treat the export as a secret. The official full dump uses `unistr()` and stores the virtual table definition in `sqlite_schema`. The binary bundles SQLite 3.55.0.

   ```sh
   npx wrangler d1 export DB --remote --compatibility sqlite3_cli_only --output dump.sql
   ```

4. Import as the service user into an existing data directory. A SQLite export file works as the first argument too. The importer sets the native migration version using the ordered names in `d1_migrations`, compares table counts against the export snapshot and verifies integrity and foreign keys before creating the destination. Use a fresh path for each attempt.

   ```sh
   cfbrello import-d1 dump.sql /var/lib/cfbrello/cfbrello.db
   ```

5. Copy changed and new blobs. If deletions also need to be mirrored, review a dry run of `rclone sync r2:SOURCE_BUCKET s3:DESTINATION_BUCKET --dry-run` before using sync on the dedicated destination. Keep the original keys.
6. With the service stopped and the same storage settings loaded, run `cfbrello check-blobs --data-dir /var/lib/cfbrello`. It checks attachment and background image keys and sizes. The database has no content hashes. Objects queued for deletion count as extra if still present. Review and remove unreferenced objects from the destination before passing the check. For a database at the current migration, start the Linux process with `READ_ONLY=1` and verify health, a signed-in read, search and an attachment against the new ingress. If the export is older, apply the newer migrations on an isolated copy first.
7. Switch the existing hostname's DNS or origin routing to nginx with its HTTPS certificate. Keep the Worker frozen and clear `READ_ONLY` on Linux. Check a write, live updates and configured integrations. cfbrello polls Google and has no inbound webhooks to move. Update any external checks or scripts that targeted a Worker hostname.

## Identity and external settings

- Keycloak handles passkeys. Keep its hostname, realm and WebAuthn relying party settings. cfbrello stores user subjects and the OIDC login flow in the database. Keep the issuer, client, client secret and `<public URL>/auth/callback` redirect URI.
- Existing browser cookies are host-bound. Session hashes, OAuth clients, grants, access and refresh token hashes, expiry times and MCP read positions are in the database. No Worker-specific signing key is needed. Keep the same HTTPS origin and `/mcp` resource URL, and don't change the browser cookie host.
- Keep the Google OAuth client and its `<public URL>/auth/google/callback` redirect URI. Refresh tokens, event/task mappings and sync state are in the database. Firebase settings come from the same project and installations are in the database.
- Review SMTP sender authorization and mail DNS records if moving from Cloudflare Email Service. Add the above service secrets to the host's secret store. CI needs no new secrets for either build. If CI deploys the Worker, keep the freeze variable in that deployment until rollback is no longer needed.

## Rollback

Before enabling writes on Linux, route the hostname back to the Worker, stop the Linux process, and clear the Worker freeze. After enabling writes on Linux, freeze Linux first and keep both copies. New writes and blob changes must be reconciled or restored into D1 and R2 before making the Worker writable again. Simply switching back at this point would lose those changes. Keep D1, R2 and the final export until the migration is accepted.
