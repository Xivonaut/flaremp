import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { encodeFixtureProgram, type FixtureProgram, type Operation } from "./index.ts";
import { demo, programText } from "../../examples/sdk-fixture/author.ts";

test("SDK creates canonical LF fixture consumed by Rust", () => {
    assert.equal(programText, readFileSync(new URL("../../examples/sdk-fixture/programs/sdk-demo.flp", import.meta.url), "utf8").replaceAll("\r\n", "\n"));
    assert.equal(encodeFixtureProgram(demo), programText);
});

test("signed 64-bit bounds and exact version components are preserved", () => {
    const output = encodeFixtureProgram({ ...demo, version: "4294967295.0.0", tick: [
        { op: "set", slot: 15, value: -(1n << 63n) }, { op: "add", slot: 0, value: (1n << 63n) - 1n },
    ] });
    assert.match(output, /tick=set:15:-9223372036854775808,add:0:9223372036854775807/);
});

test("reject ambiguous ids, versions and fuel", () => {
    for (const id of ["../outside", "a/b", "con", "com0", "Abc", "valid\n", "x".repeat(49)]) {
        assert.throws(() => encodeFixtureProgram({ ...demo, id }), RangeError);
    }
    for (const version of ["^0.1.0", "0.01.0", "0.1.0\n", "0.1.4294967296", "0.1.0+build"]) {
        assert.throws(() => encodeFixtureProgram({ ...demo, version }), RangeError);
    }
    for (const fuel of [0, 65, 1.5, NaN]) assert.throws(() => encodeFixtureProgram({ ...demo, fuel }), RangeError);
});

test("reject invalid dynamic input even if types are bypassed", () => {
    for (const operation of [
        { op: "set", slot: 16, value: 0n }, { op: "set", slot: 0, value: 1 },
        { op: "add", slot: 0, value: 1n << 63n }, { op: "unknown", slot: 0 }, null,
    ]) {
        assert.throws(() => encodeFixtureProgram({ ...demo, tick: [operation as Operation] }), RangeError);
    }
    assert.throws(() => encodeFixtureProgram({ ...demo, tick: Array(65).fill({ op: "emit", slot: 0 }) }), RangeError);
    assert.throws(() => encodeFixtureProgram({ ...demo, tick: Array(2) }), RangeError);
    assert.throws(() => encodeFixtureProgram({ ...demo, tick: null } as unknown as FixtureProgram), RangeError);
});
