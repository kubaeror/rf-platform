#!/bin/sh
set -eu

# Render the Nginx site config at container start. Only API_UPSTREAM is
# substituted; every other $name in the template is an Nginx variable.
: "${API_UPSTREAM:=http://api:8080}"

envsubst '${API_UPSTREAM}' \
  < /etc/nginx/nginx.conf.template \
  > /etc/nginx/conf.d/default.conf

exec "$@"
