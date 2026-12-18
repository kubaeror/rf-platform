# Backup sidecar for PostGIS and SeaweedFS.
#
# The pinned postgres:18.7 base supplies pg_dump, pg_restore, and psql at the
# same major version as the production server (psql is used by lib-status.sh to
# append backup_runs rows). awscli is installed from Debian trixie at an exact
# package version; python3 is required by lib-db.sh/lib-status.sh to parse
# connection URLs without putting passwords in argv.
FROM postgres:18.7@sha256:64c8b0d31e4ab6ea665e8426ea406a94bf52de3c05b3a4a8bf713704eefa9328

# The postgres base image ships gosu (a Go binary) only for its own
# docker-entrypoint.sh. This image uses the backup script as its entrypoint and
# runs as postgres, so remove gosu: leaving it in the final image would add
# unfixed Go stdlib CVEs to the Trivy gate without any runtime benefit.
RUN apt-get update \
    && apt-get upgrade -y \
    && apt-get install -y --no-install-recommends \
        awscli=2.23.6-1 \
        ca-certificates \
        curl \
        python3 \
        libssl3t64 \
        openssl \
        openssl-provider-legacy \
    && apt-get install -y --only-upgrade libc6 libc-bin login.defs passwd \
    && rm -rf /var/lib/apt/lists/* \
    && rm -f /usr/local/bin/gosu

COPY backup-postgis.sh restore-postgis.sh backup-seaweedfs.sh /usr/local/bin/
COPY lib-db.sh lib-status.sh /usr/local/lib/rf/

RUN chmod 0755 \
        /usr/local/bin/backup-postgis.sh \
        /usr/local/bin/restore-postgis.sh \
        /usr/local/bin/backup-seaweedfs.sh \
    && chmod 0644 /usr/local/lib/rf/lib-db.sh /usr/local/lib/rf/lib-status.sh \
    && mkdir -p /var/backups/rf \
    && chown postgres:postgres /var/backups/rf

ENV TMPDIR=/tmp
USER postgres

ENTRYPOINT ["/usr/local/bin/backup-postgis.sh"]
