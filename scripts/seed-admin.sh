#!/usr/bin/env bash
set -euo pipefail
umask 077

repo_root="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd)"
secrets_dir="$repo_root/.secrets"
username="${ADMIN_USERNAME:-admin}"
binary="${API_SERVER_BIN:-api-server}"

mkdir -p "$secrets_dir"

password="$(openssl rand -hex 24)"
printf '%s\n' "$password" | "$binary" admin create --username "$username" --password-stdin

output_file="$secrets_dir/admin-initial.txt"
printf 'ADMIN_USERNAME=%s\nADMIN_PASSWORD=%s\n' "$username" "$password" > "$output_file"
printf '%s\n' "$output_file"
