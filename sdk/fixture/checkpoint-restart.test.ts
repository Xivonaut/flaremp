import assert from "node:assert/strict";
import { test } from "node:test";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { runCheckpointRestartFixture } from "./checkpoint-restart.ts";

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
