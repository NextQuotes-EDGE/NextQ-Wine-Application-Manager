FROM docker.io/library/debian:trixie-slim@sha256:110eb7328fd5fe79e6ffe98b9049db1d444f645f6978f5b3575aefdf998d4dea

ARG WINE_UID=1000
ARG WINE_GID=1000
ARG WINE_VERSION=10.0~repack-6
ARG PROJECT_VERSION=1.1.0

ENV DEBIAN_FRONTEND=noninteractive

RUN set -eux; \
    dpkg --add-architecture i386; \
    printf '%s\n' \
        'Types: deb' \
        'URIs: http://snapshot.debian.org/archive/debian/20261218T000000Z/' \
        'Suites: trixie trixie-updates' \
        'Components: main' \
        'Architectures: amd64 i386' \
        'Signed-By: /usr/share/keyrings/debian-archive-keyring.pgp' \
        'Check-Valid-Until: no' \
        > /etc/apt/sources.list.d/debian.sources; \
    printf '%s\n' \
        'Types: deb' \
        'URIs: http://snapshot.debian.org/archive/debian-security/20261218T000000Z/' \
        'Suites: trixie-security' \
        'Components: main' \
        'Architectures: amd64 i386' \
        'Signed-By: /usr/share/keyrings/debian-archive-keyring.pgp' \
        'Check-Valid-Until: no' \
        > /etc/apt/sources.list.d/debian-security.sources; \
    apt-get -o Acquire::Check-Valid-Until=false update; \
    apt-get install -y --no-install-recommends ca-certificates; \
    sed -i 's|^URIs: http://|URIs: https://|' \
        /etc/apt/sources.list.d/debian.sources \
        /etc/apt/sources.list.d/debian-security.sources; \
    apt-get -o Acquire::Check-Valid-Until=false update; \
    apt-get install -y --no-install-recommends \
        "wine=${WINE_VERSION}" \
        "wine64:amd64=${WINE_VERSION}" \
        "wine32:i386=${WINE_VERSION}" \
        "libwine:amd64=${WINE_VERSION}" \
        "libwine:i386=${WINE_VERSION}"; \
    apt-get check; \
    dpkg --audit; \
    rm -rf /var/lib/apt/lists/*; \
    groupadd --gid "${WINE_GID}" wineuser; \
    useradd --uid "${WINE_UID}" --gid "${WINE_GID}" \
        --home-dir /home/wineuser --create-home --shell /usr/sbin/nologin wineuser; \
    install -d -o "${WINE_UID}" -g "${WINE_GID}" \
        /home/wineuser/.runtime /wine/apps /wine/prefix

LABEL org.opencontainers.image.title="parrot-wine32" \
      org.opencontainers.image.description="Rootless Debian Trixie Wine 32-bit and 64-bit runtime" \
      org.opencontainers.image.version="${PROJECT_VERSION}" \
      io.parrot-wine32.managed="true" \
      io.parrot-wine32.version="${PROJECT_VERSION}" \
      io.parrot-wine32.wine-version="${WINE_VERSION}" \
      io.parrot-wine32.arch="amd64" \
      io.parrot-wine32.uid="${WINE_UID}" \
      io.parrot-wine32.gid="${WINE_GID}"

ENV HOME=/home/wineuser \
    XDG_RUNTIME_DIR=/home/wineuser/.runtime \
    WINEDEBUG=-all

USER ${WINE_UID}:${WINE_GID}
WORKDIR /wine/apps
CMD ["sleep", "infinity"]
