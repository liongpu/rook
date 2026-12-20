# Rook

**An experimental headless browser engine for AI agents, built in Rust and powered by V8.**

Rook gives automation clients structured page snapshots and references they can use to act on a page. Its macOS worker runs separately from the HTTP(S) broker. A local MCP server exposes browser controls and can ask the user to take over a step such as account sign-in.

## What you can do

| Feature | How it works |
| --- | --- |
| Read and act on pages | Open a page, inspect a semantic snapshot, click or fill by reference, wait for a condition, and extract text through MCP. |
| Run page JavaScript | Execute classic scripts and ES modules, including top-level await, in a separate V8 worker. |
| Separate agent sessions | Document state and page references belong to their session. HTTP(S) requests go through the broker's origin and resource policies. |
| Bring the user into a flow | Stream an MCP input request to the client while a tool call is waiting. Contact details can be filled after approval. For credentials and OAuth, an approved handoff opens the system browser. |
| Verify a connection | The Entra example verifies callback completion and delegated Graph access. The agent receives progress and connection status. |

Rook is in development. The supported build and OS sandbox target is **Apple Silicon macOS**. HTML, CSS, DOM and Web API coverage is partial. Production signing, notarization and independent security review are release gates. See [architecture](docs/ARCHITECTURE.vi.md), [resource limits](docs/PROCESS-RESOURCES.md), and [macOS distribution](docs/PREVIEW-UPDATES.md).

## Build from source

You need an Apple Silicon Mac with Xcode Command Line Tools, Rust/Cargo 1.99 or newer, Python 3, and curl. The build script validates the pinned V8 archive before linking it.

~~~sh
git clone https://github.com/liongpu/rook.git
cd rook
sh scripts/build.sh
./target/release/rook open https://example.com/ --json
./target/release/rook sandbox-check
~~~

Keep `rook` and `rook-worker` together and use `rook` as the entry point. Use `sh scripts/build.sh --heap-sandbox` for the strict V8 heap-sandbox build. See the [capabilities and bounds](docs/PROCESS-RESOURCES.md) of each layer.

## Connect an MCP client

Configure the absolute path to the broker for your local MCP client.

~~~json
{
  "mcpServers": {
    "rook": {
      "command": "/absolute/path/to/rook/target/release/rook",
      "args": ["mcp"]
    }
  }
}
~~~

A client can create a session, navigate, read a new snapshot and then act on a current reference. The [MCP guide](docs/MCP.md) documents those calls, streamed input and the optional desktop OAuth example.

## Tests and benchmarks

Rook's test suite covers module loading, reference-based interaction, native worker policy and public document reading. Benchmark comparisons use fixture and output checks. Cold startup and warm sessions are measured separately, and latency comparisons use workloads where the participating engines return the expected output. See the [validation snapshot](docs/PUBLIC-VALIDATION.md) and [contribution guide](CONTRIBUTING.md).

## License

Apache-2.0 covers Rook-authored code. Vendored code, data and assets retain their respective licenses. See [LICENSE](LICENSE) and [third-party notices](THIRD_PARTY_NOTICES.md).
