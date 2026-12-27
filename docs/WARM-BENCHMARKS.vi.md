# Warm MCP: Rook 0.61.0 và Obscura v0.2.9

Two independent invocations with identical frozen inputs/pairs, MCP stdio2024-11-05. Each engine/profile/run:30 timing+CPU,5 separate memory,5 serial batches x10. Fresh servers and documents/workflows; one excluded warmup. No pooled p95 or trial selection. Serial throughput is not concurrency/LLM cost.

16 profiles, 5440 measured workflows. Correct: {"rook": 2720, "obscura": 1020}. Shared profiles: form-timer, fetch-fragment, link-navigation, keyboard-timer, native-form-post, module-graph-live-bindings.

Actual HTTP captures retain module/mapped JSON-SRI/stylesheet/image resource graphs. Unsupported or incorrect outputs disable all comparative metrics. Native AI fill/click precedes extraction; empty-box geometry avoids font confounders.

| Profile | Đúng R/O both runs | Gates |
| --- | --- | --- |
| form-timer | 170/170 / 170/170 | all4, both runs |
| fetch-fragment | 170/170 / 170/170 | all4, both runs |
| link-navigation | 170/170 / 170/170 | all4, both runs |
| keyboard-timer | 170/170 / 170/170 | all4, both runs |
| selection-typing | 170/170 / 0/170 | Không so cả4 metrics |
| native-form-post | 170/170 / 170/170 | all4, both runs |
| fetch-post-preflight | 170/170 / 0/170 | Không so cả4 metrics |
| module-graph-live-bindings | 170/170 / 170/170 | all4, both runs |
| import-map-json-sri | 170/170 / 0/170 | Không so cả4 metrics |
| css-cascade-inline | 170/170 / 0/170 | Không so cả4 metrics |
| external-css-import | 170/170 / 0/170 | Không so cả4 metrics |
| font-shorthand-cascade | 170/170 / 0/170 | Không so cả4 metrics |
| normal-flow-geometry | 170/170 / 0/170 | Không so cả4 metrics |
| atomic-inline-geometry | 170/170 / 0/170 | Không so cả4 metrics |
| flex-geometry | 170/170 / 0/170 | Không so cả4 metrics |
| native-raster-decode | 170/170 / 0/170 | Không so cả4 metrics |

Run 1:

| Shared profile | p50 R/O ms | p95 R/O ms | CPU R/O ms | RSS R/O MiB | Serial workflows/s R/O |
| --- | --- | --- | --- | --- | --- |
| form-timer | 31.92 / 38.56 | 33.28 / 40.51 | 5.99 / 9.97 | 24.27 / 24.59 | 30.91 / 26.23 |
| fetch-fragment | 45.84 / 49.82 | 49.57 / 52.85 | 7.49 / 11.01 | 24.88 / 26.30 | 21.89 / 20.79 |
| link-navigation | 4.02 / 7.20 | 5.68 / 9.18 | 3.42 / 6.71 | 23.36 / 24.11 | 281.62 / 143.66 |
| keyboard-timer | 32.30 / 37.61 | 33.41 / 39.31 | 6.41 / 9.35 | 24.56 / 24.52 | 30.13 / 26.14 |
| native-form-post | 5.35 / 9.44 | 6.49 / 10.11 | 4.48 / 8.58 | 24.33 / 25.02 | 244.58 / 127.28 |
| module-graph-live-bindings | 4.96 / 6.52 | 5.69 / 7.46 | 3.92 / 5.26 | 24.19 / 25.42 | 213.67 / 153.40 |

Run 2:

| Shared profile | p50 R/O ms | p95 R/O ms | CPU R/O ms | RSS R/O MiB | Serial workflows/s R/O |
| --- | --- | --- | --- | --- | --- |
| form-timer | 32.10 / 38.63 | 33.09 / 39.78 | 5.98 / 9.86 | 23.83 / 24.75 | 30.75 / 26.12 |
| fetch-fragment | 46.85 / 49.57 | 49.95 / 52.86 | 7.57 / 10.76 | 24.42 / 25.12 | 21.57 / 21.17 |
| link-navigation | 4.82 / 8.69 | 7.17 / 10.61 | 4.05 / 7.89 | 23.52 / 24.56 | 276.91 / 139.02 |
| keyboard-timer | 32.75 / 38.42 | 34.56 / 40.05 | 6.74 / 9.87 | 24.31 / 24.48 | 31.17 / 26.49 |
| native-form-post | 4.98 / 9.00 | 6.00 / 10.34 | 4.16 / 8.18 | 23.69 / 24.98 | 233.27 / 118.32 |
| module-graph-live-bindings | 4.32 / 5.73 | 4.94 / 6.19 | 3.42 / 4.63 | 23.69 / 24.36 | 229.72 / 162.31 |

Lower Rook p50/p95 and higher throughput in both runs: form-timer, fetch-fragment, link-navigation, keyboard-timer, native-form-post, module-graph-live-bindings. This is not an overall browser/RAM win.

RSS is sampled full tree, not exact peak/PSS; CPU and memory coverage gates are separate. Ref/selector/focus/RPC and architecture differences remain in raw metadata. Samples, HTTP graphs and clean exits: warm-browser-benchmark.json. Functional/Chrome reference-difference cases never qualify as performance wins. Full goal remains active.

## Chi phí snapshot trên MCP của Rook

`rook_navigate` và `rook_evaluate` hỗ trợ `capture_snapshot: false` cho các
tác vụ chỉ cần kết quả. Hai lượt A/B dùng cùng cặp executable V8 heap sandbox,
giữ đầu ra, viewport và tài nguyên HTTP theo từng bài. Mỗi lượt có 1.020 lần
chạy đúng trên sáu bài, cộng các lần làm nóng. Thứ tự hai chế độ đảo qua mỗi
lượt thử. Kích thước phản hồi giảm 32% đến 73% trên cả sáu bài ở cả hai lượt.
Độ trễ p50 giảm ở hai trên sáu bài trong cả hai lượt. Mức thay đổi p95, CPU,
RAM lấy mẫu và thông lượng phụ thuộc bài và tải nền của máy.

Trên trang MDN Intersection Observer API qua HTTPS, hai chế độ trả cùng tiêu
đề và heading. Gói phản hồi `rook_evaluate` giảm từ 115.551 xuống 893 byte.
AI có thể gọi `rook_snapshot` sau đó để lấy refs mới. Các refs và cursor cũ
hết hạn sau mỗi thao tác, kể cả khi bỏ snapshot.

```sh
target/benchmark-env/bin/python scripts/benchmark_snapshot_optout.py \
  --rook target/release/rook --output target/snapshot-optout.json
```
