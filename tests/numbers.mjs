import assert from "node:assert/strict";
import { scaled, plain } from "../src/api.ts";

assert.equal(
  scaled("12.3 ", 2),
  1230,
  "pasted trailing whitespace cannot shift paise",
);
assert.equal(scaled(" 12.30 ", 2), 1230);
assert.equal(scaled(" -0.25 ", 4), -2500);
assert.equal(scaled("0.0001", 4), 1);
assert.equal(plain(10000, 4), "1");
assert.throws(() => scaled("12.345", 2));
assert.throws(() => scaled("1e3", 2));
assert.throws(() => scaled("9,999", 2));
console.log("PASS: 8 financial input/format checks");
