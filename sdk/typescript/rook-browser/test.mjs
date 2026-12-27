import assert from "node:assert/strict";
import { RookBrowser } from "./index.mjs";

const binary = process.argv[2];
const origin = process.argv[3];
assert.ok(binary && origin, "usage: node test.mjs <rook-binary> <origin>");

const browser = new RookBrowser({ binary, allowLoopbackOrigins: [origin] });
await browser.start();
try {
  assert.equal(browser.tools.size, 32);
  const page = await browser.newPage(`${origin}/main`);
  const diag = await page.diagnose();
  assert.equal(diag.diagnostic.status_class, "ok");
  assert.equal(diag.transport.compat_profile, "default");
  const meta = await page.metadata();
  assert.equal(meta.title, "Rook Next Level");
  const a11y = await page.a11y({ visibleOnly: true });
  assert.equal(a11y.title, "Rook Next Level");
  assert.ok(a11y.hidden_text_count >= 4);
  const md = await page.markdown();
  assert.ok(md.markdown.includes("# Rook Next Level"));
  assert.ok(!md.markdown.includes("leak secrets"));
  const sum = await page.evaluate("Promise.resolve(20 + 22)", { awaitPromise: true });
  assert.equal(sum, "42");
  const pdf = await page.pdf();
  assert.ok(pdf.subarray(0, 8).toString("ascii") === "%PDF-1.4");
  const net = await page.networkLog();
  assert.ok(net.some((e) => e.resource_type === "document" && e.status === 200));
  await page.close();
  console.log("TypeScript/ESM SDK checks passed!");
} finally {
  await browser.close();
}
