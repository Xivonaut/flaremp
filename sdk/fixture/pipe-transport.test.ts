import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { test } from "node:test";
import { runPipeFixture, runPipeReconnectFixture, runPipeCrashFixture, runPipeInputCutFixture } from "./pipe-transport.ts";

const server = process.env.FLARE_SERVER_FIXTURE_BIN;
const client = process.env.FLARE_CLIENT_FIXTURE_BIN;
const strict = process.env.FLARE_REQUIRE_NATIVE === "1" || process.env.FLARE_REQUIRE_NATIVE_CLIENT === "1";
if (strict && (!server || !client)) throw new Error("native pipe fixtures required");
const skip = !server || !client;

test("independent owned native processes exchange exact bounded records and resync", { skip }, async () => {
    for (const ticks of [1, 17, 35, 120]) {
        const report = await runPipeFixture(server!, client!, ticks);
        assert.equal(report.ticks, ticks);
        assert.equal(report.full, 1 + Math.floor(ticks / 17));
        assert.equal(report.full + report.delta, ticks);
        assert.ok(report.clientBytes > 0 && report.serverBytes > 0);
    }
});

test("invalid limit and failed owned child start close the local fixture", { skip }, async () => {
    await assert.rejects(runPipeFixture(server!, client!, 0), /invalid finite/);
    await assert.rejects(runPipeFixture(server!, client!, 3601), /invalid finite/);
    await assert.rejects(runPipeFixture(server!, client! + ".missing-fixture-binary", 1), /local fixture/);
});

test("native server rejects premature EOF without sending a snapshot", { skip }, () => {
    const result = spawnSync(resolve(server!), ["--pipe-fixture", "1"], {
        input: Buffer.alloc(0), timeout: 3_000, maxBuffer: 2_048, shell: false,
    });
    assert.equal(result.error, undefined);
    assert.notEqual(result.status, 0);
    assert.equal(result.stdout.length, 0);
    assert.ok(result.stderr.toString("utf8").includes("fixture offer record"));
});

test("supervisor terminates both owned children stalled before negotiation", { skip }, async () => {
    await assert.rejects(runPipeFixture(server!, server!, 1, 100), /deadline exceeded/);
});

test("one owned server retains world across sequential independent client processes", { skip }, async () => {
    for (const [first, second] of [[1, 1], [16, 17], [31, 35], [1799, 1801]]) {
        const report = await runPipeReconnectFixture(server!, client!, first, second);
        assert.equal(report.clientProcesses, 2);
        assert.equal(report.forcedStops, 0);
        assert.equal(report.full, 2 + Math.floor(first / 17) + Math.floor(second / 17));
        assert.equal(report.full + report.delta, first + second);
    }
    await assert.rejects(runPipeReconnectFixture(server!, client!, 3600, 1), /invalid finite/);
    await assert.rejects(runPipeReconnectFixture(server!, client!, 1, 0), /invalid finite/);
    await assert.rejects(runPipeReconnectFixture(server!, server!, 1, 1, 100), /local fixture/);
});

test("one supervised hard stop at the checked barrier replaces the native client", { skip }, async () => {
    for (const [first, second] of [[1, 1], [16, 17], [31, 35], [1799, 1801]]) {
        const stopped = await runPipeCrashFixture(server!, client!, first, second);
        const graceful = await runPipeReconnectFixture(server!, client!, first, second);
        assert.equal(stopped.forcedStops, 1);
        assert.equal(stopped.clientProcesses, 2);
        for (const key of ["ticks", "full", "delta", "clientBytes", "serverBytes"] as const) {
            assert.equal(stopped[key], graceful[key]);
        }
    }
});

test("crash injection requires the exact owned child barrier and bounded limits", { skip }, async () => {
    await assert.rejects(runPipeCrashFixture(server!, client!, 0, 1), /invalid finite/);
    await assert.rejects(runPipeCrashFixture(server!, client!, 1, 3600), /invalid finite/);
    await assert.rejects(runPipeCrashFixture(server!, client! + ".missing-fixture-binary", 1, 1), /local fixture/);
    await assert.rejects(runPipeCrashFixture(server!, server!, 1, 1, 100), /local fixture/);
});

test("hard stop withholds the final full or delta view after its input was sent", { skip }, async () => {
    for (const [first, second] of [[1, 1], [16, 17], [17, 16], [31, 35], [1799, 1801]]) {
        const cut = await runPipeInputCutFixture(server!, client!, first, second);
        const normal = await runPipeReconnectFixture(server!, client!, first, second);
        assert.equal(cut.forcedStops, 1);
        assert.equal(cut.clientViewsApplied, first + second - 1);
        assert.equal(cut.withheldSnapshotBytes, first === 1 || first % 17 === 0 ? 91 : 66);
        assert.equal(normal.withheldSnapshotBytes, 0);
        assert.equal(normal.clientViewsApplied, first + second);
        for (const key of ["ticks", "full", "delta", "clientBytes", "serverBytes"] as const) {
            assert.equal(cut[key], normal[key]);
        }
    }
    await assert.rejects(runPipeInputCutFixture(server!, client!, 1, 3600), /invalid finite/);
    await assert.rejects(runPipeInputCutFixture(server!, server!, 1, 1, 100), /local fixture/);
});
