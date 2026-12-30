// Runs narrow.js against a stand-in page: no TikTok access needed.
import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import vm from "node:vm";

const source = readFileSync(new URL("../src-tauri/src/narrow.js", import.meta.url), "utf8");

function load(hostname, width) {
  const listeners = {};
  const timers = [];
  const page = { observing: false };
  const body = {};
  const column = {
    isConnected: true,
    parentElement: body,
    style: {
      display: "",
      setProperty: (_, value) => (column.style.display = value),
      removeProperty: () => (column.style.display = ""),
    },
    getBoundingClientRect: () => ({ left: 0, width: 80, height: 700 }),
  };
  const context = vm.createContext({
    location: { hostname },
    innerWidth: width,
    innerHeight: 800,
    document: { body, documentElement: {}, elementFromPoint: () => column },
    addEventListener: (name, fn) => (listeners[name] = fn),
    setTimeout: (fn) => timers.push(fn),
    clearTimeout: () => timers.splice(0),
    MutationObserver: class {
      observe = () => (page.observing = true);
      disconnect = () => (page.observing = false);
    },
  });
  vm.runInContext(source, context);
  const flush = () => timers.splice(0).forEach((fn) => fn());
  return { context, listeners, column, page, flush };
}

test("hides the column when narrow and restores it when wide", () => {
  const { context, listeners, column, page, flush } = load("www.tiktok.com", 490);
  listeners.DOMContentLoaded();
  flush();
  assert.equal(column.style.display, "none");
  assert.equal(page.observing, true);

  context.innerWidth = 1280;
  listeners.resize();
  assert.equal(column.style.display, "");
  assert.equal(page.observing, false);
});

test("does not watch a wide page", () => {
  const { listeners, column, page, flush } = load("www.tiktok.com", 1280);
  listeners.DOMContentLoaded();
  flush();
  assert.equal(column.style.display, "");
  assert.equal(page.observing, false);
});

test("does nothing outside tiktok.com", () => {
  for (const host of ["accounts.google.com", "eviltiktok.com", "127.0.0.1"]) {
    assert.deepEqual(load(host, 400).listeners, {}, host);
  }
});
