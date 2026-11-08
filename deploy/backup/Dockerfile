# Backup sidecar for PostGIS and SeaweedFS.
#
# The pinned postgres:18.6 base supplies pg_dump, pg_restore, and psql at the
# same major version as the production server. awscli is installed from Debian
# trixie at an exact package version; python3 is required by lib-db.sh to parse
# connection URLs without putting passwords in argv.
FROM postgres:18.6@sha256:edb0c08dc33befd0262ab3b5cf1c4f3f8cfd8b09e88c05b45adee29d6761ddb6

RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        awscli=2.23.6-1 \
        ca-certificates \
        curl \
        python3 \
    && rm -rf /var/lib/apt/lists/*

COPY backup-postgis.sh restore-postgis.sh backup-seaweedfs.sh /usr/local/bin/
COPY lib-db.sh /usr/local/lib/rf/lib-db.sh

RUN chmod 0755 \
        /usr/local/bin/backup-postgis.sh \
        /usr/local/bin/restore-postgis.sh \
        /usr/local/bin/backup-seaweedfs.sh \
    && chmod 0644 /usr/local/lib/rf/lib-db.sh \
    && mkdir -p /var/backups/rf \
    && chown postgres:postgres /var/backups/rf

ENV TMPDIR=/tmp
USER postgres

ENTRYPOINT ["/usr/local/bin/backup-postgis.sh"]
