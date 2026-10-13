# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later

FROM debian:trixie-slim

ARG USER_UID=1001
ARG USER_GID=1001
ARG DEBIAN_FRONTEND=noninteractive
ARG POSTGRES_VERSION=18

# Base toolchain plus the Postgres client, which mise cannot provide. The Docker CLI and
# compose come from the docker-outside-of-docker feature, which also wires the host
# socket to the non-root user below.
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

# Non-root user whose uid matches GitHub-hosted runners (so CI-build files stay
# host-readable) with passwordless sudo, so the docker-outside-of-docker entrypoint and
# lifecycle commands never prompt. Docker Desktop reports the bind-mounted workspace as
# root-owned, so git needs it declared safe for this user.
RUN groupadd --gid "$USER_GID" dev \
  && useradd --uid "$USER_UID" --gid "$USER_GID" -m -s /bin/bash dev \
  && echo "dev ALL=(ALL) NOPASSWD:ALL" > /etc/sudoers.d/dev \
  && chmod 0440 /etc/sudoers.d/dev \
  && mkdir -p /cherry && chown dev:dev /cherry \
  && git config --system --add safe.directory /cherry

ENV HOME=/home/dev
ENV PATH=/home/dev/.local/bin:$PATH

# Keep dev as the image's final USER: that makes it the container's default user, so
# neither the dev container nor CI needs to set containerUser/remoteUser or a --user.
USER dev

# mise owns the toolchain (Rust, Node, pnpm, moon, nextest, wasm-pack, cargo-llvm-cov,
# lefthook, addlicense, the devcontainer CLI). Install it into the image so tests and the
# dev container start with it: `tools:install`/`tools:update` own the toolchain, and app
# dependencies (`deps:*`) are installed separately. `mise.lock` pins the resolved versions
# (both linux arches), so `--locked` is reproducible and any tool bump invalidates the
# image. `mise trust` records the config path, which the runtime bind mount reproduces.
RUN curl -fsSL https://mise.run | sh

WORKDIR /cherry

COPY --chmod=0644 .mise.toml mise.lock /cherry/

RUN mise trust && mise install --locked && mise exec -- rustup component add llvm-tools-preview
