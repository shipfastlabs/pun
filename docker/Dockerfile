# syntax=docker/dockerfile:1
#
# Pun's container images, built from a release's attested Linux binaries (see .github/workflows/publish-docker.yml,
# which puts them in bin/<arch>/pun after checking their checksums and attestations). Nothing is compiled here.
#
#   pun:<version>             --target pun: Pun alone, for format, lint, analyse and check
#   pun:<version>-php<x.y>    --target php, PHP_VERSION=<x.y>: Pun on the official PHP CLI image, for install, update and scripts
#
# Each base is pinned by digest; Dependabot moves the digests, and a weekly rebuild picks up their security fixes.

ARG PHP_VERSION=8.4

# Pun is a static musl binary, so Alpine only adds git and the CA bundle.
FROM alpine:3.25@sha256:69447917796609cfd4bc55d0e4989e311549510ca3c5ee4eb768e25dce5f78bc AS pun
ARG TARGETARCH
# git for `pun check --staged` and dirty-file runs, the CA bundle for downloads. A mounted or checked-out project is
# usually owned by another user than the container's, which git otherwise refuses as a dubious ownership.
RUN apk add --no-cache ca-certificates git \
    && git config --system --add safe.directory '*'
COPY --chmod=755 bin/${TARGETARCH}/pun /usr/local/bin/pun
RUN ln -s pun /usr/local/bin/punx && pun --version
WORKDIR /app
CMD ["pun"]

FROM php:8.6-cli-trixie@sha256:9bc69093cdff73d2dcf12bc34f4c308b8496a27dc3e6a4d0c332877289c6bf13 AS php8.3-base
FROM php:8.6-cli-trixie@sha256:9bc69093cdff73d2dcf12bc34f4c308b8496a27dc3e6a4d0c332877289c6bf13 AS php8.4-base
FROM php:8.6-cli-trixie@sha256:9bc69093cdff73d2dcf12bc34f4c308b8496a27dc3e6a4d0c332877289c6bf13 AS php8.5-base

FROM php${PHP_VERSION}-base AS php
ARG TARGETARCH
# The extensions Laravel projects most often require, beyond the ones the official image already has. The -dev
# packages only build them; the runtime libraries stay.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git unzip \
        libicu76 libzip5 libpq5 libicu-dev libzip-dev libpq-dev \
    && docker-php-ext-install -j"$(nproc)" bcmath intl pcntl pdo_mysql pdo_pgsql zip \
    && apt-get purge -y libicu-dev libzip-dev libpq-dev \
    && apt-get autoremove -y \
    && rm -rf /var/lib/apt/lists/* \
    && git config --system --add safe.directory '*'
COPY --chmod=755 bin/${TARGETARCH}/pun /usr/local/bin/pun
RUN ln -s pun /usr/local/bin/punx && pun --version && php -m >/dev/null
WORKDIR /app
CMD ["pun"]
