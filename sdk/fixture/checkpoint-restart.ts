/** Finite original owned-process restart supervisor. No external service. */
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { lstatSync, mkdtempSync, readFileSync, rmdirSync, unlinkSync, readdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const PUBLISHED = "tick-00000000000000000004.flw";
const PENDING = "tick-00000000000000000006.flw.pending";
const RECOVERED = "recovered.flw";
const PENDING_BYTES = Buffer.from("original incomplete next revision\n");
const LIMIT = 1024;
const TIMEOUT = 15_000;

function boundedRead(path: string, size: number) {
    const stat = lstatSync(path);
    if (!stat.isFile() || stat.size !== size) throw new Error("unexpected local restart file size/type");
    const bytes = readFileSync(path);
    if (bytes.length !== size) throw new Error("local restart file changed during capture");
    return bytes;
}

function checkCheckpoint(bytes: Buffer, tick: number, highWater: number, count: number, vehicle: number, npc: number) {
    if (bytes.subarray(0, 8).toString("ascii") !== "FLWCP001" || bytes.readBigUInt64LE(8) !== BigInt(tick)
        || bytes.readBigUInt64LE(16) !== BigInt(highWater) || bytes.readUInt32LE(24) !== count
        || bytes.readBigUInt64LE(28 + 25) !== BigInt(vehicle) || bytes.readBigUInt64LE(28 + 33 + 25) !== BigInt(npc)) {
        throw new Error("unexpected local checkpoint header or generation");
    }
}

export async function runCheckpointRestartFixture(binary: string, count: number) {
    if (!binary || !Number.isSafeInteger(count) || count < 2 || count > 9999) throw new Error("invalid restart fixture configuration");
    const exe = resolve(binary), bytes = 32 + 33 * count;
    const root = mkdtempSync(join(tmpdir(), "flare-checkpoint-restart-"));
    const start = performance.now();
    let child: ReturnType<typeof spawn> | undefined;
    let closed = false;
    let close: Promise<{code: number | null, signal: NodeJS.Signals | null}> | undefined;
    let timeout: ReturnType<typeof setTimeout> | undefined;
    let grace: ReturnType<typeof setTimeout> | undefined;
    try {
        const process = spawn(exe, ["prepare", root, String(count)], { shell: false, windowsHide: true, stdio: "pipe" });
        child = process;
        let rejectFailure!: (reason: Error) => void;
        const failure = new Promise<never>((_, reject) => { rejectFailure = reject; });
        void failure.catch(() => {});
        const fail = (message: string) => rejectFailure(new Error(message));
        close = new Promise(ready => process.once("close", (code, signal) => { closed = true; ready({code, signal}); }));
        let line = "", diagnosticBytes = 0;
        const barrier = new Promise<void>(ready => {
            process.stdout.on("data", (chunk: Buffer) => {
                if (Buffer.byteLength(line) + chunk.length > LIMIT) { fail("restart report limit exceeded"); return; }
                line += chunk.toString("utf8");
                if (line.includes("\n")) ready();
            });
        });
        process.stderr.on("data", (chunk: Buffer) => { diagnosticBytes += chunk.length; if (diagnosticBytes > LIMIT) fail("restart diagnostic limit exceeded"); });
        process.on("error", () => fail("owned restart fixture start failed"));
        for (const stream of [process.stdin, process.stdout, process.stderr]) stream.on("error", () => fail("owned restart fixture pipe failed"));
        timeout = setTimeout(() => fail("owned restart fixture deadline exceeded"), TIMEOUT);
        await Promise.race([barrier, close.then(() => { throw new Error("source closed before restart barrier"); }), failure]);
        const expected = `restart_ready published_tick=4 live_tick=6 entities=${count} bytes=${bytes} high_water=${count + 2}`;
        if (closed || line.replace(/\r?\n$/, "") !== expected || diagnosticBytes !== 0) throw new Error("invalid restart barrier");
        const original = boundedRead(join(root, PUBLISHED), bytes);
        checkCheckpoint(original, 4, count + 2, count, 2, 2);
        const pending = boundedRead(join(root, PENDING), PENDING_BYTES.length);
        if (!pending.equals(PENDING_BYTES) || readdirSync(root).sort().join("\n") !== [PUBLISHED, PENDING].sort().join("\n")) throw new Error("unexpected restart publication state");
        if (!process.kill("SIGKILL")) throw new Error("owned source stop failed");
        const stopped = await Promise.race([close, failure]);
        if (stopped.signal !== "SIGKILL" || stopped.code !== null || line.replace(/\r?\n$/, "") !== expected || diagnosticBytes !== 0) throw new Error("owned source stop not confirmed");
        clearTimeout(timeout);
        const restore = spawnSync(exe, ["restore", root, String(count)], { shell: false, windowsHide: true, timeout: TIMEOUT, killSignal: "SIGKILL", maxBuffer: LIMIT, encoding: "utf8" });
        const expectedRestored = `restart_restored restored_tick=4 recovered_tick=5 entities=${count} bytes=${bytes} high_water=${count + 4} fresh_generation=4 pending=1`;
        if (restore.error || restore.status !== 0 || restore.signal !== null || restore.stderr !== "" || restore.stdout.replace(/\r?\n$/, "") !== expectedRestored) throw new Error("owned restart restore failed");
        const recovered = boundedRead(join(root, RECOVERED), bytes);
        checkCheckpoint(recovered, 5, count + 4, count, 4, 3);
        // Every static object record and the NPC's saved entity fields must
        // remain byte-identical; only the freshly leased vehicle moves.
        if (!original.subarray(28 + 66, -4).equals(recovered.subarray(28 + 66, -4))
            || !original.subarray(28 + 33, 28 + 33 + 25).equals(recovered.subarray(28 + 33, 28 + 33 + 25))
            || !original.subarray(28, 28 + 13).equals(recovered.subarray(28, 28 + 13))
            || original.subarray(28 + 13, 28 + 25).equals(recovered.subarray(28 + 13, 28 + 25))) {
            throw new Error("unexpected local recovery record changes");
        }
        if (!boundedRead(join(root, PUBLISHED), bytes).equals(original) || !boundedRead(join(root, PENDING), pending.length).equals(pending)) throw new Error("restart modified source publication");
        return { entities: count, checkpointBytes: bytes, publishedTick: 4, lostTicks: 2, recoveredTick: 5, forcedStops: 1, checkpointSha256: createHash("sha256").update(original).digest("hex"), elapsedMs: performance.now() - start };
    } finally {
        clearTimeout(timeout);
        if (child && !closed) {
            child.kill("SIGKILL");
            child.stdin?.destroy(); child.stdout?.destroy(); child.stderr?.destroy();
            await Promise.race([close, new Promise<void>(ready => { grace = setTimeout(ready, 1000); })]);
            clearTimeout(grace);
            if (!closed) { child.unref(); throw new Error("owned restart child did not close; retained private fixture directory"); }
        }
        // Only remove known publications under our exclusively created directory.
        for (const name of [PUBLISHED, PUBLISHED + ".pending", PENDING, RECOVERED, RECOVERED + ".pending"]) {
            try { unlinkSync(join(root, name)); } catch (error) { if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error; }
        }
        rmdirSync(root);
    }
}
