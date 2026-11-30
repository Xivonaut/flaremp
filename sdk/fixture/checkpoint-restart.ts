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

const POPULATION_NON_PLAYERS = 9872;
const POPULATION_WORLD_BYTES = 32 + 33 * POPULATION_NON_PLAYERS;
const POPULATION_CHARACTERS = 24 + POPULATION_WORLD_BYTES;
function checkPopulation(bytes: Buffer, players: number, tick: number, highWater: number, generation: number, moved: boolean) {
    if (bytes.subarray(0, 8).toString("ascii") !== "FLWPC001" || bytes.readBigUInt64LE(8) !== 42n
        || bytes.readUInt32LE(16) !== POPULATION_WORLD_BYTES || bytes.readUInt32LE(20) !== players
        || bytes.subarray(24, 32).toString("ascii") !== "FLWCP001" || bytes.readBigUInt64LE(32) !== BigInt(tick)
        || bytes.readBigUInt64LE(40) !== BigInt(highWater) || bytes.readUInt32LE(48) !== POPULATION_NON_PLAYERS
        || bytes.readBigUInt64LE(24 + 28 + 25) !== BigInt(generation)) {
        throw new Error("unexpected population checkpoint header or generation");
    }
    for (let id = 1; id <= players; id++) {
        const offset = POPULATION_CHARACTERS + (id - 1) * 32;
        let x = id;
        for (let step = 0; step < 4; step++) x = Math.fround(x + Math.fround(6 / 30));
        if (bytes.readBigUInt64LE(offset) !== BigInt(id) || bytes.readBigUInt64LE(offset + 8) !== BigInt(id)
            || bytes.readUInt32LE(offset + 16) !== id % 4 || bytes.readFloatLE(offset + 20) !== x
            || bytes.readFloatLE(offset + 24) !== (moved ? Math.fround(6 / 30) : 0) || bytes.readFloatLE(offset + 28) !== 0) {
            throw new Error("unexpected population character record");
        }
    }
}

async function runOwnedRestart(binary: string, count: number, population: boolean) {
    if (!binary || !Number.isSafeInteger(count) || count < (population ? 1 : 2) || count > (population ? 128 : 9999)) throw new Error("invalid restart fixture configuration");
    const exe = resolve(binary), bytes = population ? POPULATION_CHARACTERS + 32 * count + 4 : 32 + 33 * count;
    const published = population ? PUBLISHED + "c" : PUBLISHED;
    const pendingName = population ? PENDING.replace(".flw.", ".flwc.") : PENDING;
    const recoveredName = population ? RECOVERED + "c" : RECOVERED;
    const highWater = population ? POPULATION_NON_PLAYERS + 2 * count : count + 2;
    const active = Math.floor((count + 2) / 3), suspended = Math.floor((count + 1) / 3), offline = Math.floor(count / 3);
    const root = mkdtempSync(join(tmpdir(), "flare-checkpoint-restart-"));
    const start = performance.now();
    let child: ReturnType<typeof spawn> | undefined;
    let closed = false;
    let close: Promise<{code: number | null, signal: NodeJS.Signals | null}> | undefined;
    let timeout: ReturnType<typeof setTimeout> | undefined;
    let grace: ReturnType<typeof setTimeout> | undefined;
    try {
        const process = spawn(exe, [population ? "prepare-population" : "prepare", root, String(count)], { shell: false, windowsHide: true, stdio: "pipe" });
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
        const expected = population
            ? `population_ready published_tick=4 live_tick=6 players=${count} entities=${POPULATION_NON_PLAYERS + count} active=${active} suspended=${suspended} offline=${offline} bytes=${bytes} high_water=${highWater}`
            : `restart_ready published_tick=4 live_tick=6 entities=${count} bytes=${bytes} high_water=${highWater}`;
        if (closed || line.replace(/\r?\n$/, "") !== expected || diagnosticBytes !== 0) throw new Error("invalid restart barrier");
        const original = boundedRead(join(root, published), bytes);
        if (population) checkPopulation(original, count, 4, highWater, 2, false);
        else checkCheckpoint(original, 4, highWater, count, 2, 2);
        const pending = boundedRead(join(root, pendingName), PENDING_BYTES.length);
        if (!pending.equals(PENDING_BYTES) || readdirSync(root).sort().join("\n") !== [published, pendingName].sort().join("\n")) throw new Error("unexpected restart publication state");
        if (!process.kill("SIGKILL")) throw new Error("owned source stop failed");
        const stopped = await Promise.race([close, failure]);
        if (stopped.signal !== "SIGKILL" || stopped.code !== null || line.replace(/\r?\n$/, "") !== expected || diagnosticBytes !== 0) throw new Error("owned source stop not confirmed");
        clearTimeout(timeout);
        const restore = spawnSync(exe, [population ? "restore-population" : "restore", root, String(count)], { shell: false, windowsHide: true, timeout: TIMEOUT, killSignal: "SIGKILL", maxBuffer: LIMIT, encoding: "utf8" });
        const expectedRestored = population
            ? `population_restored restored_tick=4 recovered_tick=6 players=${count} entities=${POPULATION_NON_PLAYERS + count} bytes=${bytes} high_water=${highWater + 2 * count} full_views=${count} applied_inputs=${count} fresh_generation=3 pending=1`
            : `restart_restored restored_tick=4 recovered_tick=5 entities=${count} bytes=${bytes} high_water=${count + 4} fresh_generation=4 pending=1`;
        if (restore.error || restore.status !== 0 || restore.signal !== null || restore.stderr !== "" || restore.stdout.replace(/\r?\n$/, "") !== expectedRestored) throw new Error("owned restart restore failed");
        const recovered = boundedRead(join(root, recoveredName), bytes);
        if (population) {
            checkPopulation(recovered, count, 6, highWater + 2 * count, 3, true);
            // All non-player records except the fenced vehicle generation are unchanged.
            const entityStart = 24 + 28;
            if (!original.subarray(entityStart, entityStart + 25).equals(recovered.subarray(entityStart, entityStart + 25))
                || !original.subarray(entityStart + 33, POPULATION_CHARACTERS - 4).equals(recovered.subarray(entityStart + 33, POPULATION_CHARACTERS - 4))) {
                throw new Error("unexpected population recovery world changes");
            }
        } else {
            checkCheckpoint(recovered, 5, count + 4, count, 4, 3);
            // Every static object record and the NPC's saved entity fields must
            // remain byte-identical; only the freshly leased vehicle moves.
            if (!original.subarray(28 + 66, -4).equals(recovered.subarray(28 + 66, -4))
                || !original.subarray(28 + 33, 28 + 33 + 25).equals(recovered.subarray(28 + 33, 28 + 33 + 25))
                || !original.subarray(28, 28 + 13).equals(recovered.subarray(28, 28 + 13))
                || original.subarray(28 + 13, 28 + 25).equals(recovered.subarray(28 + 13, 28 + 25))) {
                throw new Error("unexpected local recovery record changes");
            }
        }
        if (!boundedRead(join(root, published), bytes).equals(original) || !boundedRead(join(root, pendingName), pending.length).equals(pending)
            || readdirSync(root).sort().join("\n") !== [published, pendingName, recoveredName].sort().join("\n")) throw new Error("restart modified source publication");
        return { entities: population ? POPULATION_NON_PLAYERS + count : count, checkpointBytes: bytes, publishedTick: 4, lostTicks: 2, recoveredTick: population ? 6 : 5, forcedStops: 1, checkpointSha256: createHash("sha256").update(original).digest("hex"), elapsedMs: performance.now() - start, ...(population ? { players: count, active, suspended, offline, fullViews: count, appliedInputs: count } : {}) };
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
        for (const name of [published, published + ".pending", pendingName, recoveredName, recoveredName + ".pending"]) {
            try { unlinkSync(join(root, name)); } catch (error) { if ((error as NodeJS.ErrnoException).code !== "ENOENT") throw error; }
        }
        rmdirSync(root);
    }
}

export function runCheckpointRestartFixture(binary: string, count: number) {
    return runOwnedRestart(binary, count, false);
}

export function runPopulationRestartFixture(binary: string, players: number) {
    return runOwnedRestart(binary, players, true);
}
