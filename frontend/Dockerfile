# syntax=docker/dockerfile:1

# Build the static bundle with the pinned Node major version used in CI. The
# digest pins the exact multi-arch index image; do not replace it with a
# floating tag.
FROM node:24-bookworm-slim@sha256:873f586f3794f52281bd039bf02c048a0be08fde619338f9941bad1eb6b34530 AS build

WORKDIR /app

# Install dependencies from the lockfile first so source edits reuse the layer.
COPY package.json package-lock.json ./
RUN npm ci

COPY . .

# Vite bakes VITE_* values into the bundle at build time. The default matches
# src/features/map/mapConfig.ts; override with --build-arg when needed.
ARG VITE_MAP_STYLE_URL=https://tiles.openfreemap.org/styles/dark
ENV VITE_MAP_STYLE_URL=$VITE_MAP_STYLE_URL

RUN npm run build

# Runtime: static files behind Nginx, with the API paths proxied to one origin.
# Digest-pinned for the same reason as the build stage (Nginx 1.31.8 on Alpine).
FROM nginx:alpine@sha256:7fc0fb4af7bf006aeb31aea88069976060f8f0a0a86b667126742cc17f4e31ae

RUN apk upgrade --no-cache

ENV API_UPSTREAM=http://api:8080

COPY --from=build /app/dist /usr/share/nginx/html
COPY nginx.conf.template /etc/nginx/nginx.conf.template
COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh

RUN chmod +x /usr/local/bin/docker-entrypoint.sh

EXPOSE 80

ENTRYPOINT ["/usr/local/bin/docker-entrypoint.sh"]
CMD ["nginx", "-g", "daemon off;"]
