/** Local operator-only integrity tooling. No downloads or executable package loader. */
import { createHash, KeyObject, verify } from "node:crypto";
import { closeSync, fstatSync, lstatSync, mkdirSync, mkdtempSync, openSync, readSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { validateResourceId } from "./index.ts";

const MAX_CONFIG_BYTES = 24576;
const MAX_DATA_BYTES = 8192;
const MAX_RESOURCES = 64;
const MAX_LOCK_BYTES = 24576;

interface CapturedFile {
    readonly path: string;
    readonly label: string;
    readonly bytes: Buffer;
}
interface Capture {
    readonly files: readonly CapturedFile[];
    readonly lock: string;
}
export interface VerificationSummary {
    readonly files: number;
    readonly bytes: number;
}
export interface FixtureBundlePin {
    readonly id: string;
    readonly revision: number;
}

function directory(path: string): void {
    if (!lstatSync(path).isDirectory()) throw new Error("expected trusted nonsymlink directory");
}

// Read at most limit+1 bytes from one handle; do not allocate from an on-disk length.
// The root and its parent components must remain operator-controlled.
function readBounded(path: string, limit: number): Buffer {
    if (!lstatSync(path).isFile()) throw new Error("expected regular nonsymlink file");
    const fd = openSync(path, "r");
    try {
        const info = fstatSync(fd);
        if (!info.isFile() || info.size > limit) throw new Error("file type or byte limit rejected");
        const buffer = Buffer.alloc(limit + 1);
        let offset = 0;
        while (offset < buffer.length) {
            const n = readSync(fd, buffer, offset, buffer.length - offset, null);
            if (n === 0) break;
            offset += n;
        }
        if (offset > limit) throw new Error("file byte limit exceeded");
        return Buffer.from(buffer.subarray(0, offset));
    } finally {
        closeSync(fd);
    }
}

// Only the selection is inspected here; Rust still validates every manifest,
// configuration field, dependency, grant, version and program before admission.
function selected(config: Buffer): string[] {
    const source = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true }).decode(config);
    const fields = new Map<string, string>();
    for (const raw of source.split("\n")) {
        const line = raw.trim();
        if (line === "" || line.startsWith("#")) continue;
        const separator = line.indexOf("=");
        if (separator < 1) throw new Error("invalid config line");
        const key = line.slice(0, separator).trim();
        const value = line.slice(separator + 1).trim();
        if (!/^[a-z0-9_.-]+$/u.test(key) || /[^a-z0-9_.-]/u.test(key) || /[\x00-\x1f\x7f-\x9f]/u.test(value) || fields.has(key)) {
            throw new Error("invalid or duplicate config field");
        }
        fields.set(key, value);
    }
    if (fields.get("format") !== "2") throw new Error("fixture metadata format 2 required");
    const mode = fields.get("gamemode");
    const resources = fields.get("resources");
    if (mode === undefined || resources === undefined) throw new Error("missing resource selection");
    const ids = [mode, ...(resources === "" ? [] : resources.split(",").map((item) => item.trim()))];
    if (ids.length > MAX_RESOURCES || new Set(ids).size !== ids.length) throw new Error("duplicate or excessive selection");
    ids.forEach(validateResourceId);
    return ids.sort();
}

function capture(root: string): Capture {
    directory(root);
    directory(join(root, "resources"));
    directory(join(root, "programs"));
    const config = readBounded(join(root, "server.flare"), MAX_CONFIG_BYTES);
    const files: CapturedFile[] = [{ path: "server.flare", label: "config", bytes: config }];
    for (const id of selected(config)) {
        for (const [folder, extension, prefix] of [["resources", ".flare", "resource"], ["programs", ".flp", "program"]]) {
            const path = `${folder}/${id}${extension}`;
            files.push({ path, label: `${prefix}.${id}`, bytes: readBounded(join(root, path), MAX_DATA_BYTES) });
        }
    }
    const lock = ["format=1", "algorithm=sha256", ...files.map((file) => `${file.label}=${createHash("sha256").update(file.bytes).digest("hex")}`), ""].join("\n");
    if (Buffer.byteLength(lock) > MAX_LOCK_BYTES) throw new Error("lock exceeds byte limit");
    return { files, lock };
}

/** Generate reviewable pins from a trusted local source. Never auto-trust or update a lock. */
export function createFixtureLock(root: string): string {
    return capture(root).lock;
}

function captureMatching(root: string, expected: Uint8Array): Capture {
    const captured = capture(root);
    // Exact canonical lock equality rejects missing, duplicate, extra or reordered
    // entries, malformed digests and any changed input bytes. No paths from the lock.
    if (!Buffer.from(captured.lock, "ascii").equals(expected)) throw new Error("fixture SHA-256 lock mismatch");
    return captured;
}

function verifiedCapture(root: string, lockPath: string): Capture {
    return captureMatching(root,readBounded(lockPath,MAX_LOCK_BYTES));
}

/** Exact detached-signature payload, separate domain from asset catalogs and other formats. */
export function encodeSignedFixtureLock(pin: FixtureBundlePin, lock: Uint8Array): Buffer {
    validateResourceId(pin.id);
    if (!Number.isSafeInteger(pin.revision) || pin.revision < 1 || pin.revision > 0xffff_ffff) throw new Error("fixture bundle revision rejected");
    if (!(lock instanceof Uint8Array) || lock.byteLength < 1 || lock.byteLength > MAX_LOCK_BYTES) throw new Error("fixture lock byte limit rejected");
    return Buffer.concat([Buffer.from(`FLARE-FIXTURE-LOCK/1\n${pin.id}\n${pin.revision}\n`,"ascii"),Buffer.from(lock)]);
}

function signedCapture(root: string, lockPath: string, signature: Uint8Array, trustedKey: KeyObject, pin: FixtureBundlePin): Capture {
    if (!(trustedKey instanceof KeyObject) || trustedKey.type !== "public" || trustedKey.asymmetricKeyType !== "ed25519") {
        throw new Error("expected trusted Ed25519 public key");
    }
    if (!(signature instanceof Uint8Array) || signature.byteLength !== 64) throw new Error("fixture signature bounds rejected");
    const expected = readBounded(lockPath,MAX_LOCK_BYTES);
    if (!verify(null,encodeSignedFixtureLock(pin,expected),trustedKey,Buffer.from(signature))) throw new Error("fixture signature rejected");
    // Use the same captured lock bytes, not another read after verification.
    return captureMatching(root,expected);
}

function summarize(capture: Capture): VerificationSummary {
    return {files:capture.files.length,bytes:capture.files.reduce((sum,file)=>sum+file.bytes.length,0)};
}

export function verifyFixture(root: string, lockPath: string): VerificationSummary {
    return summarize(verifiedCapture(root,lockPath));
}

/** Optional local signature gate: expected exact identity/revision and public key are operator-provided. */
export function verifySignedFixture(root: string, lockPath: string, signature: Uint8Array, trustedKey: KeyObject, pin: FixtureBundlePin): VerificationSummary {
    return summarize(signedCapture(root,lockPath,signature,trustedKey,pin));
}

/** Copy exactly the verified in-memory bytes, never reopen the input files after checking. */
export function stageVerifiedFixture(root: string, lockPath: string, destinationParent: string): string {
    directory(destinationParent);
    return stageCapture(verifiedCapture(root,lockPath),destinationParent);
}

/** Stage only after the detached signature and captured exact-byte lock both match. */
export function stageSignedFixture(root: string, lockPath: string, destinationParent: string,
    signature: Uint8Array, trustedKey: KeyObject, pin: FixtureBundlePin): string {
    directory(destinationParent);
    return stageCapture(signedCapture(root,lockPath,signature,trustedKey,pin),destinationParent);
}

function stageCapture({files,lock}: Capture,destinationParent: string): string {
    const destination = mkdtempSync(join(destinationParent, "flare-verified-"));
    try {
        mkdirSync(join(destination, "resources"), { mode: 0o700 });
        mkdirSync(join(destination, "programs"), { mode: 0o700 });
        for (const file of files) writeFileSync(join(destination, file.path), file.bytes, { flag: "wx", mode: 0o600 });
        writeFileSync(join(destination, "fixture.fll"), lock, { flag: "wx", mode: 0o600 });
        return destination;
    } catch (error) {
        // Only remove our newly-created staging directory, never the source or parent.
        rmSync(destination, { recursive: true, force: true });
        throw error;
    }
}
