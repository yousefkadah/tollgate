#!/usr/bin/env bash
# Brings the Compose file up with a server image, uses it as people would, makes a backup and
# puts it back into an empty one. Everything it makes is removed again.
#
#   deploy/try.sh <image> <version>
set -euo pipefail

image=$1 version=$2
here=$(cd "$(dirname "$0")" && pwd)
dir=$(mktemp -d)
domain=tollgate.localhost
port=${TRY_PORT:-18443}

compose() { (cd "$dir" && docker compose --project-name tollgate-try "$@"); }
clean() {
    status=$?
    if [ "$status" -ne 0 ]; then compose logs --tail 40 || true; fi
    compose down --volumes --timeout 5 >/dev/null 2>&1 || true
    rm -rf "$dir"
    exit "$status"
}
trap clean EXIT
say() { printf '\n== %s\n' "$1"; }
ask() { curl --silent --show-error --insecure --resolve "$domain:$port:127.0.0.1" "$@"; }

cp "$here/compose.yaml" "$dir/"
# Another port than 443, and none on this computer for the server itself.
cat > "$dir/compose.override.yaml" <<YAML
services:
    web: { ports: !override ['127.0.0.1:$port:443'] }
    server: { ports: !reset [] }
YAML

say 'Settings'
docker run --rm "$image:$version" tollgate:server-settings "$domain" > "$dir/.env"
{
    echo "TOLLGATE_IMAGE=$image"
    echo "TOLLGATE_VERSION=$version"
    echo "APP_URL=https://$domain:$port"
} >> "$dir/.env"

say 'Up'
compose up --detach --wait server queue web

say 'The first account'
link=$(compose run --rm --no-TTY server tollgate:setup | grep --only-matching "https://$domain:$port/[^ ]*" | tr -d '\r')
for _ in $(seq 30); do ask --output /dev/null "https://$domain:$port/up" && break || sleep 1; done
ask --fail --output /dev/null --cookie-jar "$dir/cookies" "$link"
password=$(head -c 18 /dev/urandom | base64 | tr -d '/+=')
token=$(awk '$6 == "XSRF-TOKEN" { print $7 }' "$dir/cookies" | python3 -c 'import sys, urllib.parse; print(urllib.parse.unquote(sys.stdin.read().strip()))')
landed=$(ask --location --cookie "$dir/cookies" --cookie-jar "$dir/cookies" --output "$dir/page" \
    --write-out '%{http_code} %{url_effective}' \
    --header "Origin: https://$domain:$port" --header "X-XSRF-TOKEN: $token" --header 'Accept: text/html' \
    --data-urlencode 'name=Ada' --data-urlencode 'email=ada@example.com' \
    --data-urlencode "password=$password" --data-urlencode "password_confirmation=$password" \
    --data-urlencode 'organization=Example' "$link")
echo "$landed"
case "$landed" in *"/login"* | *"$link"*) exit 1 ;; "200 "*) ;; *) exit 1 ;; esac

say 'A backup'
compose run --rm --no-TTY server tollgate:backup
compose cp server:/backups/. "$dir/backups"
backup=$(ls "$dir"/backups/tollgate-*.tar.gz)

say 'Put back into an empty one'
compose down --timeout 5
docker volume rm tollgate-try_database tollgate-try_storage
compose up --detach --wait database
compose run --rm --no-TTY server tollgate:restore - < "$backup" 2>&1 | tee "$dir/restored"
grep --quiet '1 person' "$dir/restored"
grep --quiet 'It waits now' "$dir/restored"
compose up --detach --wait server queue web
compose exec --no-TTY server ls /backups | grep --quiet "$(basename "$backup")"
echo 'It works.'
