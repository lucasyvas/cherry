# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later

# Build context: .build/release/cherry-server

FROM gcr.io/distroless/cc-debian13:nonroot

ENV CHERRY_HOST=0.0.0.0 \
    CHERRY_PORT=10000

COPY cherry-server /usr/local/bin/cherry-server

EXPOSE 10000
ENTRYPOINT ["/usr/local/bin/cherry-server"]
