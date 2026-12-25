# A small Linux with a screen that nobody sees, and Eyeline's engine on it: an AI gets a computer of its own to look at and use.
# Made by .github/workflows/package.yml. By hand, from the folder of the repository:
#   docker build -f packaging/container/Dockerfile -t eyeline .
FROM --platform=$BUILDPLATFORM rust:1.94-slim-bookworm AS build
ARG TARGETARCH
WORKDIR /eyeline
RUN apt-get update && apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu gcc-x86-64-linux-gnu \
      libc6-dev-arm64-cross libc6-dev-amd64-cross
COPY Cargo.toml Cargo.lock ./
COPY src src
COPY web web
COPY tests tests
RUN case "$TARGETARCH" in amd64) A=x86_64 ;; arm64) A=aarch64 ;; *) echo "not for $TARGETARCH" >&2; exit 1 ;; esac \
  && T=$A-unknown-linux-gnu && rustup target add $T \
  && export CARGO_TARGET_X86_64_UNKNOWN_LINUX_GNU_LINKER=x86_64-linux-gnu-gcc \
            CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
  && cargo build --release --locked --target $T --bin eyeline && cp target/$T/release/eyeline /eyeline/eyeline

FROM debian:bookworm-slim
LABEL org.opencontainers.image.source="https://github.com/hasan0001/eyeline" \
      org.opencontainers.image.description="A screen of its own for an AI: Eyeline's engine on a small Linux desktop, over MCP" \
      org.opencontainers.image.licenses="MIT"
RUN apt-get update && apt-get install -y --no-install-recommends \
      xvfb x11-utils openbox dbus-x11 at-spi2-core fonts-dejavu-core fonts-noto-core fonts-wqy-zenhei \
      fonts-noto-color-emoji ca-certificates tini \
      firefox-esr mousepad pcmanfm xterm \
  && rm -rf /var/lib/apt/lists/* && useradd --create-home --shell /bin/bash ai
COPY --from=build /eyeline/eyeline /usr/local/bin/eyeline
COPY packaging/container/start.sh /usr/local/bin/start
COPY LICENSE /usr/share/doc/eyeline/LICENSE
# Firefox opens what it is asked for, and no page about itself.
COPY packaging/container/firefox.json /etc/firefox/policies/policies.json
USER ai
WORKDIR /home/ai
ENV DISPLAY=:0 SIZE=1280x800 GTK_MODULES=gail:atk-bridge GNOME_ACCESSIBILITY=1
ENTRYPOINT ["tini", "--", "start"]
CMD ["eyeline", "mcp"]
