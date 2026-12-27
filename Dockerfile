# syntax=docker/dockerfile:1

FROM node:26-trixie-slim AS builder

WORKDIR /build

RUN npm install -g --no-audit --no-fund pnpm@11

COPY package.json pnpm-workspace.yaml pnpm-lock.yaml tsconfig.json vite.config.ts ./
COPY packages/audience/package.json packages/audience/
COPY packages/contract/package.json packages/contract/
COPY packages/engine/package.json packages/engine/
COPY packages/ui/package.json packages/ui/
COPY apps/playtest/package.json apps/playtest/
COPY apps/lllab/package.json apps/lllab/

RUN pnpm install --frozen-lockfile --ignore-scripts

COPY data/ data/
COPY packages/contract/ packages/contract/
COPY packages/engine/ packages/engine/
COPY packages/ui/ packages/ui/
COPY apps/playtest/ apps/playtest/

RUN pnpm --filter @lablife/playtest build \
 && pnpm_config_node_linker=hoisted pnpm --filter @lablife/playtest deploy --prod --legacy --ignore-scripts /deploy \
 && rm -rf /deploy/node_modules/@lablife /build/packages/contract/node_modules /build/packages/engine/node_modules \
 && mkdir -p /deploy/node_modules/@lablife \
 && ln -s ../../packages/contract /deploy/node_modules/@lablife/contract \
 && ln -s ../../packages/engine /deploy/node_modules/@lablife/engine


FROM node:26-trixie-slim AS runtime

ENV NODE_ENV=production \
    TZ=America/Chicago \
    HOME=/tmp \
    TMPDIR=/tmp \
    PLAYTEST_HOST=0.0.0.0 \
    PLAYTEST_API_PORT=4175 \
    PLAYTEST_STATIC_DIR=/app/apps/playtest/dist \
    DB_URL=file:/data/decks.db

# Match Cosmo's butler service account (UID/GID 2000:2000, D42) with /tmp home for read_only + tmpfs
RUN groupadd -g 2000 butler \
 && useradd -u 2000 -g 2000 -M -d /tmp -s /usr/sbin/nologin butler \
 && mkdir -p /data \
 && chown 2000:2000 /data

WORKDIR /app

COPY --from=builder /deploy/node_modules ./node_modules
COPY --from=builder /build/data ./data
COPY --from=builder /build/packages/contract ./packages/contract
COPY --from=builder /build/packages/engine ./packages/engine
COPY --from=builder /build/apps/playtest/package.json ./apps/playtest/package.json
COPY --from=builder /build/apps/playtest/dist ./apps/playtest/dist
COPY --from=builder /build/apps/playtest/src/server ./apps/playtest/src/server

ARG LABLIFE_VERSION=0.1.0
ARG LABLIFE_COMMIT=unknown
ENV LABLIFE_VERSION=${LABLIFE_VERSION} \
    LABLIFE_COMMIT=${LABLIFE_COMMIT}

USER 2000:2000

EXPOSE 4175

HEALTHCHECK --interval=30s --timeout=5s --retries=3 --start-period=15s \
  CMD node -e "fetch('http://127.0.0.1:4175/api/health').then((r)=>process.exit(r.ok?0:1)).catch(()=>process.exit(1))"

CMD ["/app/node_modules/.bin/tsx", "/app/apps/playtest/src/server/index.ts"]
