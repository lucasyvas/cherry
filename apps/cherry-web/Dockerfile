# SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
# SPDX-License-Identifier: AGPL-3.0-or-later

# Build context: .build/release/cherry-web

FROM gcr.io/distroless/nodejs26-debian13:nonroot

WORKDIR /app

ENV HOST=0.0.0.0 \
    PORT=10000 \
    NODE_ENV=production

COPY package.json ./
COPY node_modules ./node_modules
COPY dist ./dist

EXPOSE 10000
CMD ["dist/server/entry.mjs"]
