import assert from "node:assert/strict";
import { test } from "node:test";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { runCheckpointRestartFixture, runPopulationRestartFixture } from "./checkpoint-restart.ts";

const binary = process.env.FLARE_CHECKPOINT_RESTART_BIN;
if (process.env.FLARE_REQUIRE_CHECKPOINT_RESTART === "1" && !binary) throw new Error("native restart fixture required");
const skip = !binary;

test("owned server hard stop restores latest published world and fences old leases", { skip }, async () => {
    for (const count of [2, 100, 9999]) {
        const report = await runCheckpointRestartFixture(binary!, count);
        assert.equal(report.entities, count);
        assert.equal(report.checkpointBytes, 32 + 33 * count);
        assert.equal(report.forcedStops, 1);
        assert.equal(report.lostTicks, 2);
        assert.equal(report.recoveredTick, 5);
        assert.match(report.checkpointSha256, /^[a-f0-9]{64}$/);
    }
});

test("restart supervisor rejects invalid sizes and missing owned native executable", { skip }, async () => {
    for (const count of [0, 1, 10000, 2.5]) await assert.rejects(runCheckpointRestartFixture(binary!, count), /invalid restart/);
    await assert.rejects(runCheckpointRestartFixture(binary! + ".missing-fixture-binary", 2), /owned restart/);
});

test("fresh native recovery fails closed on corrupt newest publication and never replaces output", { skip }, () => {
    const root = mkdtempSync(join(tmpdir(), "flare-checkpoint-restart-test-"));
    const checkpoint = join(root, "tick-00000000000000000004.flw");
    const corrupt = join(root, "tick-00000000000000000007.flw");
    const restored = join(root, "recovered.flw");
    const invoke = (mode: string) => spawnSync(resolve(binary!), [mode, root, "2"], {
        input: "", shell: false, timeout: 5000, killSignal: "SIGKILL", maxBuffer: 2048, encoding: "utf8",
    });
    try {
        const prepared = invoke("prepare");
        assert.equal(prepared.error, undefined);
        assert.notEqual(prepared.status, 0); // opening the barrier with EOF is never graceful success
        assert.match(prepared.stdout, /^restart_ready /);
        const before = readFileSync(checkpoint);
        writeFileSync(corrupt, "original corrupt newer checkpoint fixture", { flag: "wx" });
        const refused = invoke("restore");
        assert.equal(refused.error, undefined);
        assert.notEqual(refused.status, 0);
        assert.match(refused.stderr, /latest rejected/);
        assert.equal(existsSync(restored), false);
        rmSync(corrupt);
        const accepted = invoke("restore");
        assert.equal(accepted.error, undefined);
        assert.equal(accepted.status, 0);
        const first = readFileSync(restored);
        const repeated = invoke("restore");
        assert.notEqual(repeated.status, 0);
        assert.match(repeated.stderr, /recovery publication/);
        assert.deepEqual(readFileSync(restored), first);
        assert.deepEqual(readFileSync(checkpoint), before);
    } finally {
        // The test owns this new, unique temporary directory.
        rmSync(root, { recursive: true });
    }
});

test("combined owned-server hard stop recovers active, suspended and offline characters with fresh sessions", { skip }, async () => {
    for (const count of [1, 3, 128]) {
        const report = await runPopulationRestartFixture(binary!, count);
        assert.equal(report.players, count);
        assert.equal(report.entities, 9872 + count);
        assert.equal(report.checkpointBytes, 325836 + 32 * count);
        assert.equal(report.active, Math.floor((count + 2) / 3));
        assert.equal(report.suspended, Math.floor((count + 1) / 3));
        assert.equal(report.offline, Math.floor(count / 3));
        assert.equal(report.fullViews, count);
        assert.equal(report.appliedInputs, count);
        assert.equal(report.forcedStops, 1);
        assert.equal(report.publishedTick, 4);
        assert.equal(report.lostTicks, 2);
        assert.equal(report.recoveredTick, 6);
        assert.match(report.checkpointSha256, /^[a-f0-9]{64}$/);
    }
});

test("population restart supervisor rejects out-of-range counts and unavailable owned binary", { skip }, async () => {
    for (const count of [0, 129, 1.5, Infinity]) await assert.rejects(runPopulationRestartFixture(binary!, count), /invalid restart/);
    await assert.rejects(runPopulationRestartFixture(binary! + ".missing-fixture-binary", 1), /owned restart/);
});

test("population restart never falls back from corrupt latest or replaces a recovered revision", { skip }, () => {
    const root = mkdtempSync(join(tmpdir(), "flare-population-restart-test-"));
    const checkpoint = join(root, "tick-00000000000000000004.flwc");
    const pending = join(root, "tick-00000000000000000006.flwc.pending");
    const corrupt = join(root, "tick-00000000000000000007.flwc");
    const restored = join(root, "recovered.flwc");
    const invoke = (mode: string, count = "3") => spawnSync(resolve(binary!), [mode, root, count], {
        input: "", shell: false, timeout: 5000, killSignal: "SIGKILL", maxBuffer: 2048, encoding: "utf8",
    });
    try {
        const prepared = invoke("prepare-population");
        assert.equal(prepared.error, undefined);
        assert.notEqual(prepared.status, 0);
        assert.match(prepared.stdout, /^population_ready /);
        const before = readFileSync(checkpoint), staged = readFileSync(pending);
        writeFileSync(corrupt, "original corrupt newer population checkpoint fixture", { flag: "wx" });
        const refused = invoke("restore-population");
        assert.equal(refused.error, undefined);
        assert.notEqual(refused.status, 0);
        assert.match(refused.stderr, /population latest rejected/);
        assert.equal(existsSync(restored), false);
        rmSync(corrupt);
        const wrongCount = invoke("restore-population", "4");
        assert.notEqual(wrongCount.status, 0);
        assert.equal(existsSync(restored), false);
        const accepted = invoke("restore-population");
        assert.equal(accepted.error, undefined);
        assert.equal(accepted.status, 0);
        const first = readFileSync(restored);
        const repeated = invoke("restore-population");
        assert.notEqual(repeated.status, 0);
        assert.match(repeated.stderr, /population recovery publication/);
        assert.deepEqual(readFileSync(restored), first);
        assert.deepEqual(readFileSync(checkpoint), before);
        assert.deepEqual(readFileSync(pending), staged);
    } finally {
        rmSync(root, { recursive: true }); // only this test-owned private directory
    }
});
