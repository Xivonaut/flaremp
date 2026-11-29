/** Original offline history evidence, with independent cryptographic and native replay gates. */
import { spawnSync } from "node:child_process";
import { closeSync, fstatSync, linkSync, lstatSync, mkdtempSync, openSync, readSync, rmSync, writeFileSync } from "node:fs";
import { dirname, extname, join, resolve } from "node:path";
import { captureApprovedHistory, encodeHistoryApproval, MAX_HISTORY_APPROVAL_BYTES,
    type HistoryApprovalPin, type HistoryReviewerGrant } from "./history-approval.ts";

const MAGIC = Buffer.from("FLHAP001", "ascii");
const HEADER_BYTES = 16;
const MAX_STATEMENT_BYTES = 256;
const SIGNATURE_BYTES = 64;
export const MAX_HISTORY_REVIEW_BYTES = HEADER_BYTES + MAX_STATEMENT_BYTES + SIGNATURE_BYTES + MAX_HISTORY_APPROVAL_BYTES;

/** Canonical FLHA envelope; encoding confirms the signature and pin, not semantic replay. */
export function encodeHistoryReview(history: Uint8Array, signature: Uint8Array,
    expected: HistoryApprovalPin, grant: HistoryReviewerGrant): Buffer {
    if (!(signature instanceof Uint8Array) || signature.byteLength !== SIGNATURE_BYTES) throw new Error("history review signature length rejected");
    const capturedSignature = Buffer.from(signature);
    const captured = captureApprovedHistory(history, capturedSignature, expected, grant);
    const statement = encodeHistoryApproval(expected, grant.reviewer);
    if (statement.length > MAX_STATEMENT_BYTES) throw new Error("history review statement bound rejected");
    const header = Buffer.alloc(HEADER_BYTES);
    MAGIC.copy(header);
    header.writeUInt32LE(statement.length, 8);
    header.writeUInt32LE(captured.length, 12);
    return Buffer.concat([header, statement, capturedSignature, captured]);
}

/** Capture the entire bounded envelope before reading its fields. Embedded metadata is not a trust anchor. */
export function captureHistoryReview(record: Uint8Array, expected: HistoryApprovalPin, grant: HistoryReviewerGrant): Buffer {
    if (!(record instanceof Uint8Array) || record.byteLength < HEADER_BYTES || record.byteLength > MAX_HISTORY_REVIEW_BYTES) {
        throw new Error("history review byte bound rejected");
    }
    const captured = Buffer.from(record);
    if (captured.length < HEADER_BYTES || !captured.subarray(0, 8).equals(MAGIC)) throw new Error("history review version rejected");
    const statementLength = captured.readUInt32LE(8), historyLength = captured.readUInt32LE(12);
    const sigOffset = HEADER_BYTES + statementLength, historyOffset = sigOffset + SIGNATURE_BYTES;
    if (statementLength < 1 || statementLength > MAX_STATEMENT_BYTES || historyLength < 12
        || historyLength > MAX_HISTORY_APPROVAL_BYTES || captured.length !== historyOffset + historyLength) {
        throw new Error("history review length rejected");
    }
    if (!captured.subarray(HEADER_BYTES, sigOffset).equals(encodeHistoryApproval(expected, grant.reviewer))) {
        throw new Error("history review statement does not match independent pin");
    }
    return captureApprovedHistory(captured.subarray(historyOffset), captured.subarray(sigOffset, historyOffset), expected, grant);
}

/** Operator-selected regular files only; parents must remain trusted, without concurrent writers. */
export function readReviewInput(path: string, limit: number): Buffer {
    if (!Number.isSafeInteger(limit) || limit < 1 || limit > MAX_HISTORY_REVIEW_BYTES) throw new Error("review read limit rejected");
    if (!lstatSync(path).isFile()) throw new Error("expected regular nonsymlink review input");
    const fd = openSync(path, "r");
    try {
        const stat = fstatSync(fd);
        if (!stat.isFile() || stat.size > limit) throw new Error("review input type or byte limit rejected");
        const bytes = Buffer.alloc(limit + 1);
        let offset = 0;
        while (offset < bytes.length) {
            const count = readSync(fd, bytes, offset, bytes.length - offset, null);
            if (count === 0) break;
            offset += count;
        }
        if (offset > limit) throw new Error("review input byte limit exceeded");
        return Buffer.from(bytes.subarray(0, offset));
    } finally { closeSync(fd); }
}

function privateStage<T>(parent: string, operation: (stage: string) => T): T {
    if (!lstatSync(parent).isDirectory()) throw new Error("expected trusted nonsymlink review directory");
    const stage = mkdtempSync(join(parent, "flare-history-review-"));
    try { return operation(stage); } finally { rmSync(stage, { recursive: true, force: true }); }
}

function nativeReplay(stage: string, history: Buffer, expected: HistoryApprovalPin, server: string): void {
    // Executable is a separately chosen trusted local build, never obtained from the record.
    const path = join(stage, "history.flh");
    writeFileSync(path, history, { flag: "wx", mode: 0o600 });
    const result = spawnSync(resolve(server), ["--inspect-history", resolve(path)], {
        encoding: "utf8", timeout: 10_000, maxBuffer: 16_384, shell: false,
        windowsHide: true, stdio: ["ignore", "pipe", "pipe"],
    });
    const header = `correction_history mode=verified root_revision=0 latest_revision=${expected.revision} corrections=${expected.revision} `;
    if (result.error || result.status !== 0 || result.stderr !== "" || !result.stdout.startsWith(header)) {
        throw new Error("native history replay rejected");
    }
}

export interface HistoryReviewSummary {
    readonly world: string;
    readonly reviewer: string;
    readonly revision: number;
    readonly sha256: string;
    readonly historyBytes: number;
    readonly recordBytes: number;
}
function summary(expected: HistoryApprovalPin, grant: HistoryReviewerGrant, history: Buffer, recordBytes: number): HistoryReviewSummary {
    return Object.freeze({ world: expected.world, revision: expected.revision, sha256: expected.sha256,
        reviewer: grant.reviewer, historyBytes: history.length, recordBytes });
}

/** Verify one explicitly selected record. Only temporary private staging, no world restoration or extraction. */
export function verifyHistoryReviewFile(path: string, expected: HistoryApprovalPin, grant: HistoryReviewerGrant,
    server: string): HistoryReviewSummary {
    if (extname(path) !== ".flha") throw new Error("expected .flha review filename");
    const bytes = readReviewInput(path, MAX_HISTORY_REVIEW_BYTES);
    const history = captureHistoryReview(bytes, expected, grant);
    return privateStage(dirname(path), stage => {
        nativeReplay(stage, history, expected, server);
        return summary(expected, grant, history, bytes.length);
    });
}

/** Publish one new complete signed evidence file, only after both checks succeed. Never overwrite. */
export function publishHistoryReviewFile(path: string, history: Uint8Array, signature: Uint8Array,
    expected: HistoryApprovalPin, grant: HistoryReviewerGrant, server: string): HistoryReviewSummary {
    if (extname(path) !== ".flha") throw new Error("expected .flha review filename");
    const record = encodeHistoryReview(history, signature, expected, grant);
    const captured = captureHistoryReview(record, expected, grant);
    return privateStage(dirname(path), stage => {
        nativeReplay(stage, captured, expected, server);
        const staged = join(stage, "record.flha");
        writeFileSync(staged, record, { flag: "wx", mode: 0o600, flush: true });
        linkSync(staged, path); // no replacement; same-filesystem exclusive publication
        return summary(expected, grant, captured, record.length);
    });
}
