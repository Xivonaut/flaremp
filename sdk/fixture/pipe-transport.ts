/** Finite test-only supervisor for two explicitly selected, owned fixture binaries.
 * No shell, listener, public transport, credentials, peer-selected executable or game integration.
 */
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { resolve } from "node:path";
import { Transform } from "node:stream";

const MAX_TICKS = 3_600;
const MAX_DIAGNOSTIC_BYTES = 1_024;
const TIMEOUT_MS = 15_000;
const SHUTDOWN_GRACE_MS = 1_000;

type Counters = {
    ticks: number; full: number; delta: number; inputs: number; controls: number;
    bytesIn: number; bytesOut: number;
};

type OwnedChild = {
    process: ChildProcessWithoutNullStreams;
    completion: Promise<void>;
    closed: boolean;
    bytes: number;
    diagnosticBytes: number;
    diagnostics: Buffer[];
    diagnosticReady: Promise<void>;
    terminationRequested: boolean;
    terminated: boolean;
};

function parseReport(role: "server" | "client" | "crash_ready" | "input_cut_ready", chunks: Buffer[]): Counters {
    const text = Buffer.concat(chunks).toString("utf8");
    const match = new RegExp(
        `^pipe_fixture_${role} ticks=(\\d+) full=(\\d+) delta=(\\d+) inputs=(\\d+) controls=(\\d+) bytes_in=(\\d+) bytes_out=(\\d+)\\r?\\n$`,
    ).exec(text);
    if (!match) throw new Error("invalid local fixture report");
    const [ticks, full, delta, inputs, controls, bytesIn, bytesOut] = match.slice(1).map(Number);
    if (![ticks, full, delta, inputs, controls, bytesIn, bytesOut].every(Number.isSafeInteger)) {
        throw new Error("invalid local fixture counters");
    }
    return { ticks, full, delta, inputs, controls, bytesIn, bytesOut };
}

function segmentCounters(ticks: number): Counters {
    const full = ticks === 0 ? 0 : 1 + Math.floor(ticks / 17);
    const delta = ticks - full;
    // Includes the existing four-byte record prefixes. One static remote object,
    // one moving own record, exact periodic resync and otherwise previous ACK.
    return { ticks, full, delta, inputs: ticks, controls: Math.max(0, ticks - 1),
        bytesIn: 20 + full * 91 + delta * 66,
        bytesOut: 24 + ticks * 28 + delta * 20 + Math.max(0, full - 1) * 12 };
}

function assertCounters(actual: Counters, expected: Counters) {
    for (const key of Object.keys(expected) as (keyof Counters)[]) {
        if (actual[key] !== expected[key]) throw new Error("local fixture accounting mismatch");
    }
}

export function runPipeFixture(serverPath: string, clientPath: string, ticks: number, timeoutMs = TIMEOUT_MS) {
    return runSegments(serverPath, clientPath, [ticks], timeoutMs);
}

export function runPipeReconnectFixture(serverPath: string, clientPath: string, first: number, second: number, timeoutMs = TIMEOUT_MS) {
    return runSegments(serverPath, clientPath, [first, second], timeoutMs);
}

/** Inject one controlled hard stop of the first owned client at its checked barrier. */
export function runPipeCrashFixture(serverPath: string, clientPath: string, first: number, second: number, timeoutMs = TIMEOUT_MS) {
    return runSegments(serverPath, clientPath, [first, second], timeoutMs, "after-view");
}

/** Stop after sending the last input, with its resulting view withheld. */
export function runPipeInputCutFixture(serverPath: string, clientPath: string, first: number, second: number, timeoutMs = TIMEOUT_MS) {
    return runSegments(serverPath, clientPath, [first, second], timeoutMs, "before-view");
}

function waitForBytes(child: OwnedChild, target: number): Promise<void> {
    if (child.bytes >= target) return Promise.resolve();
    return new Promise<void>(ready => {
        const check = () => {
            if (child.bytes >= target) {
                child.process.stdout.off("data", check);
                ready();
            }
        };
        child.process.stdout.on("data", check);
    });
}

async function runSegments(serverPath: string, clientPath: string, segments: number[], timeoutMs: number, cut: "none" | "after-view" | "before-view" = "none") {
    const ticks = segments.reduce((a, b) => a + b, 0);
    if (!segments.every(n => Number.isSafeInteger(n) && n >= 1 && n <= MAX_TICKS)
        || ticks > MAX_TICKS || !serverPath || !clientPath
        || !Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > TIMEOUT_MS) {
        throw new Error("invalid finite local fixture configuration");
    }
    const expected = segments.map(segmentCounters);
    const sum = (key: keyof Counters) => expected.reduce((n, item) => n + item[key], 0);
    const full = sum("full"), delta = sum("delta");
    const serverBytes = sum("bytesIn"), clientBytes = sum("bytesOut");
    const owned: OwnedChild[] = [];
    const gates: Transform[] = [];
    let rejectFailure!: (reason: Error) => void;
    let failure: Error | undefined;
    const failed = new Promise<never>((_, reject) => { rejectFailure = reject; });
    // A failing spawn may happen during setup before the race is installed.
    void failed.catch(() => {});
    const fail = (message: string) => {
        if (!failure) {
            failure = new Error(message);
            rejectFailure(failure);
        }
    };
    const start = (path: string, args: string[], byteLimit: number): OwnedChild => {
        const process = spawn(resolve(path), args, {
            shell: false, windowsHide: true, stdio: "pipe",
        });
        let diagnosticReady!: () => void;
        const child: OwnedChild = {
            process, closed: false, bytes: 0, diagnosticBytes: 0, diagnostics: [],
            diagnosticReady: new Promise<void>(ready => { diagnosticReady = ready; }),
            terminationRequested: false, terminated: false,
            completion: new Promise<void>(completion => process.once("close", (code, signal) => {
                child.closed = true;
                if (child.terminationRequested) {
                    child.terminated = signal === "SIGKILL";
                    if (!child.terminated) fail("owned crash fixture did not terminate by requested signal");
                } else if (code !== 0 || signal !== null) fail("local fixture child exited unsuccessfully");
                completion();
            })),
        };
        owned.push(child);
        process.on("error", () => fail("local fixture child could not start or stop"));
        for (const stream of [process.stdin, process.stdout, process.stderr]) {
            stream.on("error", () => fail("local fixture pipe error"));
        }
        process.stdout.on("data", (chunk: Buffer) => {
            child.bytes += chunk.length;
            if (child.bytes > byteLimit) fail("local fixture record byte budget exceeded");
        });
        process.stderr.on("data", (chunk: Buffer) => {
            child.diagnosticBytes += chunk.length;
            if (child.diagnosticBytes > MAX_DIAGNOSTIC_BYTES) {
                fail("local fixture diagnostic byte budget exceeded");
            } else {
                child.diagnostics.push(chunk);
                if (chunk.includes(10)) diagnosticReady();
            }
        });
        return child;
    };
    const timer = setTimeout(() => fail("local fixture deadline exceeded"), timeoutMs);
    const startTime = performance.now();
    try {
        const reconnect = segments.length === 2;
        const server = start(serverPath, reconnect
            ? ["--pipe-reconnect-fixture", ...segments.map(String)]
            : ["--pipe-fixture", String(ticks)], serverBytes);
        let received = 0;
        let forcedStops = 0;
        let withheldSnapshotBytes = 0;
        for (let index = 0; index < segments.length; index++) {
            const last = index === segments.length - 1;
            const inject = cut !== "none" && index === 0;
            const withhold = cut === "before-view" && index === 0;
            const args = !reconnect ? ["--pipe-fixture", String(ticks)] : index === 0
                ? [withhold ? "--pipe-reconnect-input-cut" : inject ? "--pipe-reconnect-crash" : "--pipe-reconnect-first", String(segments[0])]
                : ["--pipe-reconnect-second", ...segments.map(String)];
            const count = expected[index];
            const prefix = segmentCounters(count.ticks - 1);
            const clientCount = withhold ? { ...prefix, inputs: count.inputs, controls: count.controls, bytesOut: count.bytesOut } : count;
            const client = start(clientPath, args, count.bytesOut);
            // No transcript or rewiring before the prior owned process closes.
            let forwarded = 0;
            let discarded = 0;
            let gate: Transform | undefined;
            if (withhold) {
                // This fixed synthetic phase has an independently known exact
                // prefix length. Drop only the final complete snapshot span.
                gate = new Transform({ transform(chunk: Buffer, _encoding, callback) {
                    const keep = chunk.subarray(0, Math.max(0, prefix.bytesIn - forwarded));
                    forwarded += keep.length;
                    discarded += chunk.length - keep.length;
                    if (discarded > count.bytesIn - prefix.bytesIn) fail("input-cut byte budget exceeded");
                    callback(null, keep);
                } });
                gate.on("error", () => fail("input-cut relay error"));
                gates.push(gate);
                server.process.stdout.pipe(gate).pipe(client.process.stdin);
            } else {
                server.process.stdout.pipe(client.process.stdin);
            }
            client.process.stdout.pipe(server.process.stdin, { end: last });
            if (inject) {
                await Promise.race([Promise.all([client.diagnosticReady, waitForBytes(server, received + count.bytesIn)]), client.completion.then(() => {
                    if (!client.terminationRequested) fail("crash fixture closed before requested stop");
                }), server.completion.then(() => {
                    if (!client.terminated) fail("server closed before requested client stop");
                }), failed]);
                if (failure) throw failure;
                assertCounters(parseReport(withhold ? "input_cut_ready" : "crash_ready", client.diagnostics), clientCount);
                if (client.closed || client.bytes !== count.bytesOut || server.bytes !== received + count.bytesIn) {
                    throw new Error("crash fixture barrier byte or process mismatch");
                }
                if (withhold && (forwarded !== prefix.bytesIn || discarded !== count.bytesIn - prefix.bytesIn)) {
                    throw new Error("input-cut relay accounting mismatch");
                }
                // Only the locally spawned, checked child can be stopped.
                client.terminationRequested = true;
                if (!client.process.kill("SIGKILL")) throw new Error("owned crash fixture stop failed");
            }
            await Promise.race([last ? Promise.all([client.completion, server.completion]) : Promise.race([
                client.completion, server.completion.then(() => { if (!client.closed) fail("server closed before replacement"); }),
            ]), failed]);
            if (failure) throw failure;
            if (gate) {
                server.process.stdout.unpipe(gate);
                gate.unpipe(client.process.stdin);
                gate.destroy();
                withheldSnapshotBytes += discarded;
            } else {
                server.process.stdout.unpipe(client.process.stdin);
            }
            client.process.stdout.unpipe(server.process.stdin);
            assertCounters(parseReport(withhold ? "input_cut_ready" : inject ? "crash_ready" : "client", client.diagnostics), clientCount);
            if (inject) {
                if (!client.terminated) throw new Error("owned crash fixture termination not confirmed");
                forcedStops++;
            }
            received += count.bytesIn;
            if (client.bytes !== count.bytesOut || server.bytes !== received) {
                throw new Error("local fixture phase byte accounting mismatch");
            }
        }
        const serverReport = parseReport("server", server.diagnostics);
        assertCounters(serverReport, { ticks, full, delta, inputs: ticks, controls: sum("controls"), bytesIn: clientBytes, bytesOut: serverBytes });
        return { ticks, full, delta, clientBytes, serverBytes, elapsedMs: performance.now() - startTime, clientProcesses: segments.length, forcedStops, withheldSnapshotBytes, clientViewsApplied: ticks - Number(withheldSnapshotBytes !== 0) };
    } finally {
        clearTimeout(timer);
        for (const gate of gates) gate.destroy();
        for (const child of owned) {
            if (!child.closed) {
                child.process.kill("SIGKILL");
                child.process.stdin.destroy();
                child.process.stdout.destroy();
                child.process.stderr.destroy();
            }
        }
        let grace: ReturnType<typeof setTimeout> | undefined;
        try {
            await Promise.race([
                Promise.all(owned.map(c => c.completion)),
                new Promise<void>(done => { grace = setTimeout(done, SHUTDOWN_GRACE_MS); }),
            ]);
        } finally {
            clearTimeout(grace);
        }
        for (const child of owned) {
            if (!child.closed) {
                child.process.unref();
                throw new Error("owned fixture child did not close after termination");
            }
        }
    }
}
