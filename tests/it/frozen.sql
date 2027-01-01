INSERT INTO session (hash, user_id, expires_at) VALUES ('d6440983c454c2e5999fdb66bbe9cf5f89a8f5847d6c9578ef14afd26eee122c', 1, unixepoch() + 3600);
INSERT INTO oauth_client (id, name, redirect_uris) VALUES ('fixture-client', 'Fixture', '[]');
INSERT INTO oauth_grant (id, client_id, user_id, scope) VALUES (1, 'fixture-client', 1, 'read write');
INSERT INTO oauth_token (hash, grant_id, refresh, expires_at) VALUES ('82c8b9ca4cc2ef497e7076a6baada3488c560393538ff37d0133c58b89a16ad3', 1, 0, unixepoch() + 3600);
UPDATE list SET archive_after_days = 1 WHERE id = 1;
INSERT INTO card (id, list_id, title, position) VALUES (42, 1, 'Keep this card', 0);
UPDATE card SET listed_at = '2020-01-01T00:00:00Z' WHERE id = 42;
INSERT INTO google_user (user_id, refresh_token, origin, calendar_id, time_zone, calendars) VALUES (1, 'fixture-refresh', 'https://board.example.com', 'calendar', 'UTC', '[]');
