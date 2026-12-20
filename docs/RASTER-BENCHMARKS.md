# Native PNG, scroll and vector workflow cost: Rook 0.61.0

Rook-only CPU paint -> PNG -> session-bound reads -> bounded client validation -> exact golden digest. Glyph/photo/scroll/SVG profiles reuse one scene,30 timing/CPU,5 separate memory and5 serial batches x10 after excluded setup/warmup. No equivalent configured Obscura render output exists; no cross-engine rendering win. Wall includes IPC/base64/PNG/hash; tree CPU/RSS covers broker and worker. Host not isolated.

| Profile | Correct | p50 / p95 ms | Tree CPU ms | Sampled tree RSS MiB | Serial captures/s | RPCs | Response bytes |
| --- | --- | --- | --- | --- | --- | --- | --- |
| native-glyphs-RGBA-flex | 85/85 | 7.16 / 7.48 | 4.66 | 30.61 | 142.79 | 5.0 | 150911.0 |
| native-photo-large-PNG | 85/85 | 16.53 / 18.99 | 8.75 | 29.66 | 63.08 | 34.0 | 1430271.0 |
| native-scroll-clip-point | 85/85 | 2.12 / 2.29 | 1.49 | 29.66 | 484.17 | 4.0 | 34601.0 |
| native-SVG-paths-use-group | 85/85 | 2.28 / 2.47 | 1.81 | 27.06 | 451.19 | 2.0 | 31939.0 |

Each profile requires30 CPU and5 memory coverage trials. Sampled RSS is not exact peak/PSS. Original HTTP requests, output/pins/wire/clean exits: raster-benchmark.json. Feature changes are not isolated by these profiles. Full site fidelity/platform/security remain open.
