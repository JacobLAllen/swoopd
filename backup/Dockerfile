# Small one-shot helper for off-site backups. It runs as the same user id as
# the Swoopd container (10001) so files in the data volume keep the right owner.
FROM alpine:3.22

RUN apk add --no-cache ca-certificates restic sqlite \
    && addgroup -g 10001 swoopd \
    && adduser -u 10001 -D -H -G swoopd swoopd \
    && mkdir -p /data && chown 10001:10001 /data

COPY backup.sh /usr/local/bin/swoopd-backup
RUN chmod 755 /usr/local/bin/swoopd-backup

ENV HOME=/tmp \
    RESTIC_CACHE_DIR=/tmp/restic-cache

USER 10001:10001
ENTRYPOINT ["/usr/local/bin/swoopd-backup"]
