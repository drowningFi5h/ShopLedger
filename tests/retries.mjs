import assert from "node:assert/strict";
import { mutate, setToken } from "../src/api.ts";

const cache = new Map();
globalThis.localStorage = {
  getItem: (k) => cache.get(k) ?? null,
  setItem: (k, v) => cache.set(k, v),
  removeItem: (k) => cache.delete(k),
};
const keys = [];
globalThis.fetch = async (_url, options) => {
  const body = JSON.parse(options.body);
  keys.push(body.payload.key);
  if (keys.length === 1) throw new Error("Lost response after commit");
  return {
    ok: true,
    json: async () => ({ ok: true, data: { id: "saved-record" } }),
  };
};
setToken("session-a", "actor-a");
await assert.rejects(
  mutate("record_payment", { amount_paise: 100, mode: "CASH" }),
);
assert.equal(cache.size, 1);
setToken("session-b", "actor-a");
await mutate("record_payment", { mode: "CASH", amount_paise: 100 });
assert.equal(
  keys[0],
  keys[1],
  "same logical payment retains its key after reauthentication",
);
assert.equal(cache.size, 0, "confirmation removes the pending key");
await mutate("record_payment", { amount_paise: 100, mode: "CASH" });
assert.notEqual(
  keys[1],
  keys[2],
  "a confirmed, subsequent payment gets a new key",
);
console.log("PASS: persisted request retry and new-operation checks");
