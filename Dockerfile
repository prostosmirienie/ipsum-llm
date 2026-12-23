FROM rust:1.97-alpine AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY crates crates
RUN cargo build --release --locked --bin ipsum-llm

FROM scratch
COPY --from=build /src/target/release/ipsum-llm /ipsum-llm
COPY LICENSE NOTICE /
USER 65532:65532
ENV IPSUM_HOST=0.0.0.0
EXPOSE 8080
HEALTHCHECK --interval=10s --timeout=3s CMD ["/ipsum-llm", "healthcheck"]
ENTRYPOINT ["/ipsum-llm"]
