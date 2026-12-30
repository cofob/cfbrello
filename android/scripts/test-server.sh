#!/usr/bin/env bash
# Runs a server with empty data and signs in as the app. Then runs a command with the address and the token:
#   android/scripts/test-server.sh ./gradlew testDebugUnitTest
# Without a command, the server runs until Ctrl+C. The ports are 8080 and 9000, for `adb reverse`.
set -euo pipefail
cd "$(dirname "$0")/../.."
if command -v cargo > /dev/null; then cargo build --quiet --bin cfbrello --example mock_oidc; fi
bin=${CFBRELLO_BIN:-target/debug}
data=$(mktemp -d)
trap 'kill $(jobs -p) 2>/dev/null; rm -rf "$data"' EXIT
url=http://localhost:${PORT:-8080}
"$bin"/examples/mock_oidc > /dev/null &
"$bin"/cfbrello --public-url "$url" --listen "127.0.0.1:${PORT:-8080}" --data-dir "$data" \
  --oidc-issuer http://127.0.0.1:9000 --owner-sub owner > "$data/log" 2>&1 &
curl -fsS --retry 40 --retry-delay 0 --retry-all-errors --retry-max-time 20 -o /dev/null "$url/healthz" 2> /dev/null

jar=$data/cookies
# The sign-in ends at the web page, which is not there if nobody built it.
curl -sSL -c "$jar" -b "$jar" -o /dev/null "$url/auth/login"
field() { sed -E "s/.*\"$1\":\"([^\"]*)\".*/\1/"; }
redirect=dev.cofob.cfbrello:/oauth
verifier=$(head -c 48 /dev/urandom | base64 -w0 | tr '+/' '-_')
challenge=$(printf %s "$verifier" | openssl dgst -sha256 -binary | base64 -w0 | tr '+/' '-_' | tr -d =)
client=$(curl -fsS "$url/oauth/register" --json "{\"client_name\":\"Tests\",\"redirect_uris\":[\"$redirect\"]}" | field client_id)
page=$(curl -fsS -b "$jar" -o /dev/null -w '%{redirect_url}' -G "$url/oauth/authorize" -d response_type=code -d scope=app \
  -d "client_id=$client" -d "redirect_uri=$redirect" -d "code_challenge=$challenge" -d code_challenge_method=S256)
code=$(curl -fsS -b "$jar" -H "Origin: $url" --json '{"allow":true,"write":true}' "$url/api/consent/${page##*/}" | sed -E 's/.*code=([^&"]*).*/\1/')
CFBRELLO_TEST_TOKEN=$(curl -fsS "$url/oauth/token" -d grant_type=authorization_code -d "client_id=$client" -d "code=$code" \
  -d "redirect_uri=$redirect" -d "code_verifier=$verifier" | field access_token)
export CFBRELLO_TEST_TOKEN CFBRELLO_TEST_URL=$url
if [ $# = 0 ]; then
  echo "$url"
  wait
else
  cd android
  "$@"
fi
