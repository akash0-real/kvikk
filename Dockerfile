# Stage 1: Build embedded React PWA
FROM node:22-alpine AS web
WORKDIR /app/web
COPY web/package.json web/package-lock.json ./
RUN npm ci
COPY web/ ./
RUN npm run build

# Stage 2: Build single Rust binary with embedded web/dist
FROM rust:1-alpine AS builder
RUN apk add --no-cache musl-dev
WORKDIR /app
COPY Cargo.toml Cargo.lock ./
COPY crates/ ./crates/
COPY --from=web /app/web/dist ./web/dist
RUN cargo build --release --bin kvikk

# Stage 3: Minimal non-root runtime
FROM gcr.io/distroless/static-debian12:nonroot
COPY --from=builder /app/target/release/kvikk /kvikk
ENV KVIKK_DB=/data/kvikk.db
EXPOSE 8080
ENTRYPOINT ["/kvikk", "serve", "--host", "0.0.0.0", "--port", "8080"]
