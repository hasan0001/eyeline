// The script of the owner's window, run without a browser: a page that remembers its texts, and an engine that
// answers as each test says. Run it with `node --test web/control.test.js`.
"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const SCRIPT = /<script[^>]*>([^]*)<\/script>/.exec(fs.readFileSync(path.join(__dirname, "control.html"), "utf8"))[1];
const STATE = { status: "live", input: "agent", viewers: [], needs_permission: false, bar: true, system: "macos" };

function open() {
  const elements = {};
  const element = () => ({
    textContent: "", hidden: false, dataset: {}, on: {}, getContext: () => ({}), append() {}, replaceChildren() {},
    addEventListener(what, then) { this.on[what] = then; },
  });
  const page = { now: 0, answer: () => [200, STATE] };
  const document = {
    ...element(), body: element(), visibilityState: "visible",
    getElementById: (id) => (elements[id] ??= element()), createElement: element,
  };
  const window = { addEventListener() {} };
  const settle = () => new Promise((done) => setImmediate(done));
  vm.runInNewContext(SCRIPT, {
    document, window, location: { hash: "#key", pathname: "/" }, history: { replaceState() {} },
    sessionStorage: { getItem: () => "key", setItem() {} }, performance: { now: () => page.now },
    setInterval: (tick) => (page.tick = tick),
    fetch: async (url, { body }) => {
      const [status, data] = page.answer(url, body && JSON.parse(body).do);
      return { status, ok: status === 200, json: async () => data };
    },
  });
  page.text = (id) => elements[id].textContent;
  page.press = (id) => (elements[id].on.click(), settle());
  page.after = (ms) => ((page.now += ms), page.tick(), settle());
  return settle().then(() => page);
}

test("why an order failed can be read for ten seconds, or until an order succeeds", async () => {
  const page = await open();
  page.answer = (url, order) => (order ? [500, { error: "could not save this" }] : [200, STATE]);
  await page.press("pause");
  for (let waited = 0; waited < 9000; waited += 1500) {
    assert.equal(page.text("trouble"), "could not save this", `after ${waited} ms`);
    await page.after(1500);
  }
  await page.after(1500);
  assert.equal(page.text("trouble"), "");

  await page.press("pause");
  assert.equal(page.text("trouble"), "could not save this");
  page.answer = () => [200, STATE];
  await page.press("pause");
  assert.equal(page.text("trouble"), "");
});
