# syntax=docker/dockerfile:1

# Build the static bundle with the pinned Node major version used in CI.
FROM node:24-bookworm-slim AS build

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
FROM nginx:alpine

ENV API_UPSTREAM=http://api:8080

COPY --from=build /app/dist /usr/share/nginx/html
COPY nginx.conf.template /etc/nginx/nginx.conf.template
COPY docker-entrypoint.sh /usr/local/bin/docker-entrypoint.sh

RUN chmod +x /usr/local/bin/docker-entrypoint.sh

EXPOSE 80

ENTRYPOINT ["/usr/local/bin/docker-entrypoint.sh"]
CMD ["nginx", "-g", "daemon off;"]
