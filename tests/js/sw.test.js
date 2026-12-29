// Runs the real sw.js against a small stand-in for the browser, because service workers can't be
// tested in every browser. What matters is what the phone gets when the Mac can't be reached.
import { done, equal, test } from "./assert.js";

const SITE = "https://mac-viewer.example.ts.net";
const listeners = {};
const copies = new Map();
const stores = new Set(["page"]); // The first version's copy, which may hold such an address.
const asked = [];
let mac; // Answers a path with {status, body}, or throws when it can't be reached.
let now = 0;

const key = request => (request.url ?? request).replace(SITE, "");
const reply = ({ status, body }) => ({
  status,
  ok: status < 400,
  body,
  json: async () => body,
  clone: () => reply({ status, body }),
});
const cache = {
  addAll: async files => {
    for (const file of files) copies.set(file.startsWith("/") ? file : `/${file}`, reply(mac(file)));
  },
  match: async request => copies.get(key(request)),
  put: async (request, response) => void copies.set(key(request), response),
};
Object.assign(globalThis, {
  self: {
    addEventListener: (type, run) => (listeners[type] = run),
    skipWaiting() {},
    clients: { claim() {} },
  },
  location: { origin: SITE },
  caches: {
    open: async name => {
      stores.add(name);
      return cache;
    },
    keys: async () => [...stores],
    delete: async name => stores.delete(name),
  },
  fetch: async request => {
    asked.push(key(request));
    return reply(mac(key(request)));
  },
  AbortSignal: { timeout() {} },
  URL: class {
    constructor(url) {
      [, this.origin, this.pathname, this.search] = url.match(/^(https:\/\/[^/]+)([^?]*)(.*)$/);
    }
  },
});
Date.now = () => now;
await import("../../web/sw.js");

/** What the page receives, or "browser" when the request is left to the browser. */
async function load(path, method = "GET") {
  let answer = "browser";
  listeners.fetch({
    request: { url: path.startsWith("https:") ? path : SITE + path, method },
    respondWith: promise => (answer = promise),
  });
  return (await answer).body ?? answer;
}

const works = version => path =>
  path === "files.json"
    ? { status: 200, body: ["index.html", "app.js", "alive.txt"] }
    : { status: 200, body: `${path} ${version}` };
const unreachable = () => {
  throw new Error("no connection");
};

mac = works("v1");
let installed;
listeners.install({ waitUntil: promise => (installed = promise) });
await installed;
const kept = [...copies.keys()];
listeners.activate({ waitUntil: promise => (installed = promise) });
await installed;
const storesLeft = [...stores];

mac = works("v2");
const online = await load("/app.js");

mac = unreachable;
const offline = [await load("/"), await load("/app.js")];
const triedWhileOffline = asked.length;
await load("/app.js");
const triedAgainAtOnce = asked.length - triedWhileOffline;

mac = works("v3");
now += 11000;
const backOnline = await load("/app.js");

mac = () => ({ status: 502, body: "Tailscale's own error page" });
const helperStopped = await load("/");

const untouched = [
  await load("/alive.txt"),
  await load("/app.js", "POST"),
  await load("https://example.com/app.js"),
  await load("/?username=me&password=made-up"),
];

test("keeps every file except the one that checks for the Mac", () => {
  equal(kept, ["/", "/index.html", "/app.js"]);
});
test("the Mac's version comes first", () => equal(online, "/app.js v2"));
test("without a connection, the phone's copy opens", () => equal(offline, ["/ v1", "/app.js v2"]));
test("after one failure it doesn't wait again for every file", () => equal(triedAgainAtOnce, 0));
test("it goes back to the Mac afterwards", () => equal(backOnline, "/app.js v3"));
test("the copy also opens when only the helper has stopped", () => equal(helperStopped, "/ v1"));
test("it leaves other requests alone", () => {
  equal(untouched, ["browser", "browser", "browser", "browser"]);
});
test("copies from earlier versions are removed", () => equal(storesLeft, ["page-2"]));

done();
