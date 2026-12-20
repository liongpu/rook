# IntersectionObserver for headless pages

The observer uses the current Rust layout scene and scroll offsets. It handles
the viewport and element roots, rectangular ancestor clipping, edge contact,
threshold crossings, rootMargin and scrollMargin. Margin percentages use the
original width of the corresponding rectangle. Each observer keeps target
registration order, and delivery uses the document's monotonic clock.
[Intersection Observer processing model](https://www.w3.org/TR/intersection-observer/#processing-model).

Observe, unobserve, disconnect and takeRecords use native registrations and a
private callback map. A changed document revision or scroll position schedules a
headless update. The worker computes entries, then delivers them in a later
event-loop step. Layout and projections use the existing caches and budgets.
The worker sleeps while an observer has an unchanged view and an empty queue.
If the layout engine reports unsupported CSS, observer geometry pauses for the
current view. The document records a warning and its DOM and script tasks
continue. A later layout change can resume observer notifications.

Each document has room for 256 observer handles, 128 simultaneous targets across
those observers, 32 thresholds per observer and 4096 entries over its lifetime.
Sampling and ancestor traversal have separate work budgets, and each delivery
runs under the existing V8 deadline. A fresh realm starts with fresh observer
state.

The owned HTTP fixture exercises a padded scroll container and the root
viewport. It measures fully clipped content, an edge contact with zero area,
partial and full visibility, and an exit. It also checks margin expansion and
ensures the image body transfers only after viewport intersection. Rook's AI
client scrolls using its current refs, waits for the image and clicks the
enabled control. Native tests exercise invalid options, takeRecords during
delivery and recovery after exhausting registrations.

The shared workflow uses a bottom margin of 384px. A separate probe uses a
bottom margin of 30% on a 1280×720 viewport. Rook expands the root to 1104px
high, as specified. The tested Chrome and Firefox builds expand it to 936px
high. The reference report retains the percentage result for each engine.
[Root intersection rectangle](https://www.w3.org/TR/intersection-observer/#root-intersection-rectangle).

The current scope is the main document and its supported rectangular layout
and scroll geometry. Cross-frame observations, transformed or complex clips,
visibility tracking, configurable delays and the public entry constructor
remain open.
