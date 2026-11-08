# syntax=docker/dockerfile:1

# Build the static bundle with the pinned Node major version used in CI. The
# digest pins the exact multi-arch index image; do not replace it with a
# floating tag.
FROM node:26-bookworm-slim@sha256:add5c17c14752c54d2f3d519ec46a3815684d41c33f198bcb09fb998f7dcbf68 AS build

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
FROM nginx:alpine@sha256:713fc2ebfd92e8217db451477182ee91944b123d2b1ee9fd5a8c6e91ca6c3a11

ENV API_UPSTREAM=http://api:8080

COPY --from=build /app/dist /usr/share/nginx/html
COPY nginx.conf.template /etc/nginx/nginx.conf.template
COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh

RUN chmod +x /usr/local/bin/docker-entrypoint.sh

EXPOSE 80

ENTRYPOINT ["/usr/local/bin/docker-entrypoint.sh"]
CMD ["nginx", "-g", "daemon off;"]
