import test from "node:test";
import assert from "node:assert/strict";
import {
  formatClipTimeDisplay,
  parseClipTimeInput,
  validateClipRange
} from "../../src/features/download/components/clipTimeHelpers.js";

test("parseClipTimeInput parses seconds, MM:SS, HH:MM:SS and decimals", () => {
  assert.equal(parseClipTimeInput("0"), 0);
  assert.equal(parseClipTimeInput("45.5"), 45.5);
  assert.equal(parseClipTimeInput("01:30"), 90);
  assert.equal(parseClipTimeInput("01:30.25"), 90.25);
  assert.equal(parseClipTimeInput("01:02:03.500"), 3723.5);
  assert.equal(parseClipTimeInput("01：20"), 80);
  assert.equal(parseClipTimeInput(""), null);
  assert.equal(parseClipTimeInput("01:65"), null);
  assert.equal(parseClipTimeInput("abc"), null);
});

test("formatClipTimeDisplay formats MM:SS, HH:MM:SS and trims trailing decimal zeros", () => {
  assert.equal(formatClipTimeDisplay(0), "00:00");
  assert.equal(formatClipTimeDisplay(90), "01:30");
  assert.equal(formatClipTimeDisplay(90.5), "01:30.5");
  assert.equal(formatClipTimeDisplay(3723), "01:02:03");
  assert.equal(formatClipTimeDisplay(90, true), "00:01:30");
  assert.equal(formatClipTimeDisplay(null), "");
});

test("validateClipRange checks bounds and total duration", () => {
  assert.equal(validateClipRange(10, 30, 120), null);
  assert.ok(validateClipRange(null, 30, 120));
  assert.ok(validateClipRange(30, 30, 120));
  assert.ok(validateClipRange(40, 20, 120));
  assert.ok(validateClipRange(10, 130, 120));
  assert.equal(validateClipRange(10, 120, 120), null);
});
