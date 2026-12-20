# Animation frames and the page clock

Rook exposes Window requestAnimationFrame and cancelAnimationFrame. Rust
schedules a headless frame about 16.7 ms after the first pending request and
wakes the existing worker event loop. Callbacks in one batch receive the same
timestamp and run in registration order. A callback or its microtasks can
cancel a later callback in that batch. Requests made during delivery run at
a later frame opportunity. [HTML animation frame callbacks](https://html.spec.whatwg.org/multipage/imagebitmap-and-animations.html#animation-frames).

The page exposes performance.now(), performance.timeOrigin and
performance.toJSON(). Frame timestamps and performance.now() use the same
native monotonic clock, rounded down to whole milliseconds. Rook sets the
origin when it creates the page realm. Navigation Timing, named marks and
measures, document.timeline, display synchronization and worker animation
frames remain open. [High Resolution Time](https://www.w3.org/TR/hr-time-3/#the-performance-interface).

The document's timers and frames share a cap of 128 pending callbacks and
a lifetime allowance of 4096 callback executions. Each document can issue
4096 animation frame handles. Execution runs under the existing V8 deadline
and worker resource budgets. Reloading a document creates a new scheduler
and clock. An AI client can wait for a DOM selector updated by a callback,
take the fresh element ref, and click or extract the resulting content.

The owned HTTP fixture checks batch order, microtask checkpoints, cancellation
before and during dispatch, shared time, callback exceptions and a button
whose click updates the DOM at the next frame. The integration checker runs
the fixture through Rook, Chrome and Firefox, then tests Rook's idle delivery,
callback retention, queue cap and recovery. Obscura 0.2.9 reaches the same
final text in this fixture, with a different microtask order and a different
result for cancelAnimationFrame() without an argument.
