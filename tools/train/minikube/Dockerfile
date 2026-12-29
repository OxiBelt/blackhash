# Build with the repository root as the context:
# docker build -f tools/train/minikube/Dockerfile -t blackhash-replay:local .
ARG RUST_IMAGE=docker.io/library/rust:1.101.0-slim-trixie@sha256:dd77d35fe86fff5409f650e7af7a216f5d9aa7b13ce1f28d2c964335b6aacb4c
ARG RUNTIME_IMAGE=docker.io/library/debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979

FROM ${RUST_IMAGE} AS build
ENV CARGO_TERM_COLOR=never RUSTUP_AUTO_INSTALL=0
WORKDIR /src
COPY . .
RUN RUSTUP_TOOLCHAIN=1.101.0 cargo fetch --locked
ENV CARGO_NET_OFFLINE=true
RUN --network=none RUSTUP_TOOLCHAIN=1.101.0 cargo build --release --locked \
    --features train,evasion --example train --example replay_mine \
    --example robustness_probe --example fingerprint_corpus --example model_info \
    && mkdir -p /out/bin \
    && cp target/release/examples/train target/release/examples/replay_mine \
          target/release/examples/robustness_probe \
          target/release/examples/fingerprint_corpus \
          target/release/examples/model_info /out/bin/

FROM ${RUNTIME_IMAGE}
RUN apt-get update \
    && apt-get install -y --no-install-recommends python3 git \
    && rm -rf /var/lib/apt/lists/* \
    && mkdir -p /opt/repo
COPY --from=build /out/bin/ /usr/local/bin/
COPY . /opt/repo/
RUN chown -R 65532:65532 /opt/repo
ENV PYTHONPATH=/opt/repo/tools/train:/opt/repo/tools/robustness PYTHONDONTWRITEBYTECODE=1
USER 65532:65532
WORKDIR /opt/repo
ENTRYPOINT ["python3", "-B", "/opt/repo/tools/train/replay.py"]
