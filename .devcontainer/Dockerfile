# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later

FROM debian:trixie-slim

ARG DEBIAN_FRONTEND=noninteractive
ARG POSTGRES_VERSION=18

# Base toolchain plus the Postgres client, which mise cannot provide.
RUN apt-get update && apt-get install -y --no-install-recommends \
  build-essential \
  ca-certificates \
  curl \
  git \
  gnupg \
  jq \
  libssl-dev \
  locales \
  pkg-config \
  sudo \
  && rm -rf /var/lib/apt/lists/*

RUN echo "en_US.UTF-8 UTF-8" > /etc/locale.gen && locale-gen

ENV LANG=en_US.UTF-8
ENV LC_ALL=en_US.UTF-8

# Postgres client from PGDG, pinned to a major version mise cannot install.
RUN install -d /usr/share/postgresql-common/pgdg && \
  curl -fsSL https://www.postgresql.org/media/keys/ACCC4CF8.asc \
    -o /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc && \
  . /etc/os-release && \
  echo "deb [signed-by=/usr/share/postgresql-common/pgdg/apt.postgresql.org.asc] https://apt.postgresql.org/pub/repos/apt ${VERSION_CODENAME}-pgdg main" \
    > /etc/apt/sources.list.d/pgdg.list && \
  apt-get update && apt-get install -y --no-install-recommends \
    postgresql-client-${POSTGRES_VERSION} \
  && rm -rf /var/lib/apt/lists/*

# Docker CLI + compose plugin: drives the host daemon through the mounted socket,
# so compose tasks run the same inside the container and on the host.
RUN install -m 0755 -d /etc/apt/keyrings && \
  curl -fsSL https://download.docker.com/linux/debian/gpg \
    -o /etc/apt/keyrings/docker.asc && \
  chmod a+r /etc/apt/keyrings/docker.asc && \
  . /etc/os-release && \
  echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/docker.asc] https://download.docker.com/linux/debian ${VERSION_CODENAME} stable" \
    > /etc/apt/sources.list.d/docker.list && \
  apt-get update && apt-get install -y --no-install-recommends \
    docker-ce-cli \
    docker-compose-plugin \
  && rm -rf /var/lib/apt/lists/*

# mise owns the toolchain (Rust, Node, pnpm, moon, nextest, wasm-pack, cargo-llvm-cov,
# lefthook, addlicense, the devcontainer CLI); postStartCommand runs `deps:install`, so
# tool/dependency changes reach existing containers.
RUN curl -fsSL https://mise.run | sh
ENV PATH=/root/.local/bin:$PATH

WORKDIR /cherry
