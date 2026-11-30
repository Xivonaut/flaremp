/** Finite test-only supervisor for two explicitly selected, owned fixture binaries.
 * No shell, listener, public transport, credentials, peer-selected executable or game integration.
 */
import { spawn, type ChildProcessWithoutNullStreams } from "node:child_process";
import { resolve } from "node:path";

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
};

function parseReport(role: "server" | "client", chunks: Buffer[]): Counters {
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

export async function runPipeFixture(serverPath: string, clientPath: string, ticks: number, timeoutMs = TIMEOUT_MS) {
    if (!Number.isSafeInteger(ticks) || ticks < 1 || ticks > MAX_TICKS || !serverPath || !clientPath
        || !Number.isSafeInteger(timeoutMs) || timeoutMs < 1 || timeoutMs > TIMEOUT_MS) {
        throw new Error("invalid finite local fixture configuration");
    }
    const full = 1 + Math.floor(ticks / 17);
    const delta = ticks - full;
    // Includes the existing four-byte record prefixes. One static remote object,
    // one moving own record, exact periodic resync and otherwise previous ACK.
    const serverBytes = 20 + full * 91 + delta * 66;
    const clientBytes = 24 + ticks * 28 + delta * 20 + (full - 1) * 12;
    const owned: OwnedChild[] = [];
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
    const start = (path: string, byteLimit: number): OwnedChild => {
        const process = spawn(resolve(path), ["--pipe-fixture", String(ticks)], {
            shell: false, windowsHide: true, stdio: "pipe",
        });
        const child: OwnedChild = {
            process, closed: false, bytes: 0, diagnosticBytes: 0, diagnostics: [],
            completion: new Promise<void>(completion => process.once("close", (code, signal) => {
                child.closed = true;
                if (code !== 0 || signal !== null) fail("local fixture child exited unsuccessfully");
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
            }
        });
        return child;
    };
    const timer = setTimeout(() => fail("local fixture deadline exceeded"), timeoutMs);
    const startTime = performance.now();
    try {
        const server = start(serverPath, serverBytes);
        const client = start(clientPath, clientBytes);
        // Node's streams propagate backpressure; no record transcript is retained.
        server.process.stdout.pipe(client.process.stdin);
        client.process.stdout.pipe(server.process.stdin);
        await Promise.race([Promise.all(owned.map(c => c.completion)), failed]);
        if (failure) throw failure;
        const serverReport = parseReport("server", server.diagnostics);
        const clientReport = parseReport("client", client.diagnostics);
        for (const report of [serverReport, clientReport]) {
            if (report.ticks !== ticks || report.full !== full || report.delta !== delta
                || report.inputs !== ticks || report.controls !== ticks - 1) {
                throw new Error("local fixture tick or frame accounting mismatch");
            }
        }
        if (server.bytes !== serverBytes || client.bytes !== clientBytes
            || serverReport.bytesIn !== clientBytes || serverReport.bytesOut !== serverBytes
            || clientReport.bytesIn !== serverBytes || clientReport.bytesOut !== clientBytes) {
            throw new Error("local fixture byte accounting mismatch");
        }
        return { ticks, full, delta, clientBytes, serverBytes, elapsedMs: performance.now() - startTime };
    } finally {
        clearTimeout(timer);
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
