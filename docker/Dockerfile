# syntax=docker/dockerfile:1
#
# Pun's container images, built from a release's attested Linux binaries (see .github/workflows/publish-docker.yml,
# which puts them in bin/<arch>/pun after checking their checksums and attestations). Nothing is compiled here.
#
#   pun:<version>             --target pun: Pun alone, for format, lint, analyse and check
#   pun:<version>-php<x.y>    --target php: Pun on the official PHP CLI image, for install, update and scripts

ARG PHP_VERSION=8.4

FROM debian:bookworm-slim AS pun
ARG TARGETARCH
# git for `pun check --staged` and dirty-file runs, the CA bundle for downloads.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git \
    && rm -rf /var/lib/apt/lists/*
COPY --chmod=755 bin/${TARGETARCH}/pun /usr/local/bin/pun
RUN ln -s pun /usr/local/bin/punx && pun --version
WORKDIR /app
CMD ["pun"]

FROM php:${PHP_VERSION}-cli-bookworm AS php
ARG TARGETARCH
# The extensions Laravel projects most often require, beyond the ones the official image already has. The -dev
# packages only build them; the runtime libraries stay.
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates git unzip \
        libicu72 libzip4 libpq5 libicu-dev libzip-dev libpq-dev \
    && docker-php-ext-install -j"$(nproc)" bcmath intl pcntl pdo_mysql pdo_pgsql zip \
    && apt-get purge -y libicu-dev libzip-dev libpq-dev \
    && apt-get autoremove -y \
    && rm -rf /var/lib/apt/lists/*
COPY --chmod=755 bin/${TARGETARCH}/pun /usr/local/bin/pun
RUN ln -s pun /usr/local/bin/punx && pun --version && php -m >/dev/null
WORKDIR /app
CMD ["pun"]
