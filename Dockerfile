# Minimal container image for Rook 1.0.0 stdio MCP server and headless CLI.
# Downloads the SHA-256 verified Linux x86_64 release pair (rook + rook-worker)
# which dynamically links only libc.so.6 and libm.so.6.
FROM debian:bookworm-slim

LABEL org.opencontainers.image.source="https://github.com/liongpu/rook" \
      org.opencontainers.image.description="OS-sandboxed Rust headless browser for AI agents with V8 and 32 native MCP tools" \
      org.opencontainers.image.licenses="MIT OR Apache-2.0" \
      io.modelcontextprotocol.server.name="io.github.liongpu/rook"

ARG ROOK_VERSION=1.0.0

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --create-home --shell /usr/sbin/nologin rook

WORKDIR /opt/rook

RUN curl -fsSL "https://github.com/liongpu/rook/releases/download/v${ROOK_VERSION}/rook-${ROOK_VERSION}-linux-x86_64.tar.gz" -o /tmp/rook.tar.gz \
    && curl -fsSL "https://github.com/liongpu/rook/releases/download/v${ROOK_VERSION}/SHA256SUMS.txt" -o /tmp/SHA256SUMS.txt \
    && expected="$(grep "rook-${ROOK_VERSION}-linux-x86_64.tar.gz" /tmp/SHA256SUMS.txt | awk '{print $1}')" \
    && actual="$(sha256sum /tmp/rook.tar.gz | awk '{print $1}')" \
    && [ "$expected" = "$actual" ] \
    && tar -xzf /tmp/rook.tar.gz --strip-components=1 -C /opt/rook \
    && chmod 0755 /opt/rook/rook /opt/rook/rook-worker \
    && ln -s /opt/rook/rook /usr/local/bin/rook \
    && rm -f /tmp/rook.tar.gz /tmp/SHA256SUMS.txt

USER rook
ENV HOME=/home/rook

ENTRYPOINT ["/opt/rook/rook"]
CMD ["mcp", "--compat-profile", "standard"]
