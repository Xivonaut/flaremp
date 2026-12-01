/** Local operator-only integrity tooling. No downloads or executable package loader. */
import { createHash, KeyObject, verify } from "node:crypto";
import { closeSync, fstatSync, lstatSync, mkdirSync, mkdtempSync, openSync, readSync, rmSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { validateResourceId,type FixtureProgram } from "./index.ts";
import type { FixtureConfig,FixtureManifest } from "./metadata.ts";
import { planFixturePrograms } from "./program-plan.ts";
import { captureFixtureChangeReview,type FixtureReviewInput } from "./program-review.ts";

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

function makeCapture(files:readonly CapturedFile[]):Capture {
    const lock = ["format=1", "algorithm=sha256", ...files.map((file) => `${file.label}=${createHash("sha256").update(file.bytes).digest("hex")}`), ""].join("\n");
    if (Buffer.byteLength(lock) > MAX_LOCK_BYTES) throw new Error("lock exceeds byte limit");
    return {files,lock};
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
    return makeCapture(files);
}

/** Generate fresh bounded bytes from typed original inputs, never accept a caller-authored raw plan/path. */
function captureAuthoredPlan(plan:ReturnType<typeof planFixturePrograms>):Capture {
    const files:CapturedFile[]=[{path:"server.flare",label:"config",bytes:Buffer.from(plan.configText,"utf8")}];
    // Load order and lock order have different purposes. The existing lock format sorts by portable ID.
    const ordered=[...plan.ordered].sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0);
    for(const entry of ordered) {
        files.push({path:`resources/${entry.id}.flare`,label:`resource.${entry.id}`,bytes:Buffer.from(entry.manifestText,"utf8")},
            {path:`programs/${entry.id}.flp`,label:`program.${entry.id}`,bytes:Buffer.from(entry.programText,"ascii")});
    }
    return makeCapture(files);
}

function captureAuthored(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[]):Capture {
    return captureAuthoredPlan(planFixturePrograms(config,manifests,programs));
}

/** Generate reviewable pins from a trusted local source. Never auto-trust or update a lock. */
export function createFixtureLock(root: string): string {
    return capture(root).lock;
}

/** Candidate from exact canonical authored bytes; no files written or approval implied. */
export function createAuthoredFixtureLock(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[]):string {
    return captureAuthored(config,manifests,programs).lock;
}

function matchCapture(captured:Capture,expected:Uint8Array):Capture {
    // Exact canonical lock equality rejects missing, duplicate, extra or reordered
    // entries, malformed digests and any changed input bytes. No paths from the lock.
    if (!Buffer.from(captured.lock, "ascii").equals(expected)) throw new Error("fixture SHA-256 lock mismatch");
    return captured;
}

function verifiedCapture(root: string, lockPath: string): Capture {
    const expected=readBounded(lockPath,MAX_LOCK_BYTES);
    return matchCapture(capture(root),expected);
}

/** Exact detached-signature payload, separate domain from asset catalogs and other formats. */
export function encodeSignedFixtureLock(pin: FixtureBundlePin, lock: Uint8Array): Buffer {
    validateResourceId(pin.id);
    if (!Number.isSafeInteger(pin.revision) || pin.revision < 1 || pin.revision > 0xffff_ffff) throw new Error("fixture bundle revision rejected");
    if (!(lock instanceof Uint8Array) || lock.byteLength < 1 || lock.byteLength > MAX_LOCK_BYTES) throw new Error("fixture lock byte limit rejected");
    return Buffer.concat([Buffer.from(`FLARE-FIXTURE-LOCK/1\n${pin.id}\n${pin.revision}\n`,"ascii"),Buffer.from(lock)]);
}

function signedExpected(lockPath:string,signature:Uint8Array,trustedKey:KeyObject,pin:FixtureBundlePin):Buffer {
    if (!(trustedKey instanceof KeyObject) || trustedKey.type !== "public" || trustedKey.asymmetricKeyType !== "ed25519") {
        throw new Error("expected trusted Ed25519 public key");
    }
    if (!(signature instanceof Uint8Array) || signature.byteLength !== 64) throw new Error("fixture signature bounds rejected");
    const expected = readBounded(lockPath,MAX_LOCK_BYTES);
    if (!verify(null,encodeSignedFixtureLock(pin,expected),trustedKey,Buffer.from(signature))) throw new Error("fixture signature rejected");
    return expected;
}

function signedCapture(root: string, lockPath: string, signature: Uint8Array, trustedKey: KeyObject, pin: FixtureBundlePin): Capture {
    const expected=signedExpected(lockPath,signature,trustedKey,pin);
    // Use the same captured lock bytes, not another read after verification.
    return matchCapture(capture(root),expected);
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

/** Dry-run the complete typed inputs against a separately reviewed exact lock. */
export function verifyAuthoredFixture(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[],lockPath:string):VerificationSummary {
    const expected=readBounded(lockPath,MAX_LOCK_BYTES);
    return summarize(matchCapture(captureAuthored(config,manifests,programs),expected));
}

function captureReviewEvidence(before:FixtureReviewInput,after:FixtureReviewInput,pin:FixtureBundlePin) {
    const target=Object.freeze({id:pin.id,revision:pin.revision});
    const {report,beforePlan,afterPlan}=captureFixtureChangeReview(before,after);
    const old=captureAuthoredPlan(beforePlan),candidate=captureAuthoredPlan(afterPlan);
    // Validate the same identity/revision bounds as the existing signature gate.
    encodeSignedFixtureLock(target,Buffer.from(candidate.lock,"ascii"));
    const body=Object.freeze({format:1 as const,target,beforeLock:old.lock,afterLock:candidate.lock,report});
    const digest=createHash("sha256").update("FLARE-FIXTURE-REVIEW/1\n","ascii").update(JSON.stringify(body),"utf8").digest("hex");
    return {evidence:Object.freeze({...body,digest}),candidate};
}

/** Review candidate only: retain the digest independently after review, not as publisher proof. */
export function createAuthoredFixtureReviewEvidence(before:FixtureReviewInput,after:FixtureReviewInput,pin:FixtureBundlePin) {
    return captureReviewEvidence(before,after,pin).evidence;
}

function verifiedReviewCapture(before:FixtureReviewInput,after:FixtureReviewInput,pin:FixtureBundlePin,
    expectedReviewDigest:string,lockPath:string,signature:Uint8Array,trustedKey:KeyObject) {
    if(typeof expectedReviewDigest!=="string"||expectedReviewDigest.length!==64||!/^[0-9a-f]{64}$/u.test(expectedReviewDigest)) throw new Error("fixture review digest rejected");
    const target=Object.freeze({id:pin.id,revision:pin.revision});
    const expected=signedExpected(lockPath,signature,trustedKey,target);
    const {evidence,candidate}=captureReviewEvidence(before,after,target);
    if(evidence.digest!==expectedReviewDigest) throw new Error("fixture review digest mismatch");
    return {evidence,candidate:matchCapture(candidate,expected)};
}

/** Read-only handoff: recompute the reviewed pair and still require independent signed exact lock bytes. */
export function verifySignedAuthoredFixtureReview(before:FixtureReviewInput,after:FixtureReviewInput,pin:FixtureBundlePin,
    expectedReviewDigest:string,lockPath:string,signature:Uint8Array,trustedKey:KeyObject) {
    const {evidence,candidate}=verifiedReviewCapture(before,after,pin,expectedReviewDigest,lockPath,signature,trustedKey);
    return Object.freeze({evidence,verification:Object.freeze(summarize(candidate))});
}

/** Local reviewed data staging against independently verified baseline bytes; no selection or activation. */
export function stageReviewedAuthoredFixture(before:FixtureReviewInput,after:FixtureReviewInput,pin:FixtureBundlePin,
    expectedReviewDigest:string,lockPath:string,signature:Uint8Array,trustedKey:KeyObject,destinationParent:string,
    baselineRoot:string,baselineSignature:Uint8Array,baselinePin:FixtureBundlePin):string {
    directory(destinationParent);
    if(baselinePin.id!==pin.id||baselinePin.revision>=pin.revision) throw new Error("fixture review baseline pin rejected");
    const baseline=signedCapture(baselineRoot,join(baselineRoot,"fixture.fll"),baselineSignature,trustedKey,baselinePin);
    const {evidence,candidate}=verifiedReviewCapture(before,after,pin,expectedReviewDigest,lockPath,signature,trustedKey);
    if(baseline.lock!==evidence.beforeLock) throw new Error("fixture review baseline lock mismatch");
    return stageCapture(candidate,destinationParent);
}

/** Only stage the exact captured authored bytes after an independently reviewed lock equals them. */
export function stageVerifiedAuthoredFixture(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[],
    lockPath:string,destinationParent:string):string {
    directory(destinationParent);
    const expected=readBounded(lockPath,MAX_LOCK_BYTES);
    return stageCapture(matchCapture(captureAuthored(config,manifests,programs),expected),destinationParent);
}

/** Optional authored staging with the existing separately trusted detached signature and exact pin. */
export function stageSignedAuthoredFixture(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[],
    lockPath:string,destinationParent:string,signature:Uint8Array,trustedKey:KeyObject,pin:FixtureBundlePin):string {
    directory(destinationParent);
    const expected=signedExpected(lockPath,signature,trustedKey,pin);
    return stageCapture(matchCapture(captureAuthored(config,manifests,programs),expected),destinationParent);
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
