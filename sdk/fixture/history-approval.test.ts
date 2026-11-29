import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { crc32 } from "node:zlib";
import { captureApprovedHistory, encodeHistoryApproval, MAX_HISTORY_APPROVAL_BYTES,
    type HistoryApprovalPin, type HistoryReviewerGrant } from "./history-approval.ts";

const { publicKey, privateKey } = generateKeyPairSync("ed25519");
const grant: HistoryReviewerGrant = { world: "local-world", reviewer: "local-reviewer",
    role: "offline-spatial-history-reviewer", publicKey };
function pin(bytes: Uint8Array, revision = 1): HistoryApprovalPin {
    return { world: grant.world, revision, sha256: createHash("sha256").update(bytes).digest("hex") };
}
function signature(p: HistoryApprovalPin, reviewer = grant.reviewer): Buffer {
    return sign(null, encodeHistoryApproval(p, reviewer), privateKey);
}
// Deliberately opaque fixture for signature-only tests; not a replay-verified FLH.
function envelope(size = 16): Buffer {
    const bytes = Buffer.alloc(size);
    bytes.write("FLHIS001"); bytes.writeUInt32LE(1, 8);
    return bytes;
}

test("history approval canonical statement and exact independent byte capture", () => {
    const source = envelope(), expected = pin(source), sig = signature(expected);
    assert.equal(encodeHistoryApproval(expected, grant.reviewer).toString(),
        `FLARE-OFFLINE-SPATIAL-HISTORY-APPROVAL/1\nlocal-world\nlocal-reviewer\n1\n${expected.sha256}\n`);
    const captured = captureApprovedHistory(source, sig, expected, grant);
    assert.deepEqual(captured, source);
    source[15] = 5;
    assert.equal(captured[15], 0);
    assert.throws(() => captureApprovedHistory(source, sig, expected, grant), /digest/);
    const alternative = pin(source);
    // Even a legitimately signed alternative cannot replace the independently pinned head.
    assert.throws(() => captureApprovedHistory(source, signature(alternative), expected, grant), /signature/);
});

test("scope, reviewer, revision, key type and signature must all match independent configuration", () => {
    const bytes = envelope(), expected = pin(bytes), sig = signature(expected);
    assert.throws(() => captureApprovedHistory(bytes, sig, expected, { ...grant, world: "other" }), /scope/);
    assert.throws(() => captureApprovedHistory(bytes, sig, expected,
        { ...grant, role: "viewer" } as unknown as HistoryReviewerGrant), /scope/);
    assert.throws(() => captureApprovedHistory(bytes, sig, expected, { ...grant, reviewer: "other" }), /signature/);
    assert.throws(() => captureApprovedHistory(bytes, sig, { ...expected, revision: 2 }, grant), /signature/);
    assert.throws(() => captureApprovedHistory(bytes, sig, expected,
        { ...grant, publicKey: generateKeyPairSync("ed25519").publicKey }), /signature/);
    for (const key of [privateKey, generateKeyPairSync("x25519").publicKey]) {
        assert.throws(() => captureApprovedHistory(bytes, sig, expected, { ...grant, publicKey: key }), /public key/);
    }
    const changed = Buffer.from(sig); changed[0] ^= 1;
    assert.throws(() => captureApprovedHistory(bytes, changed, expected, grant), /signature/);
    assert.throws(() => captureApprovedHistory(bytes, sig.subarray(1), expected, grant), /bounds/);
});

test("noncanonical pin, header/count and byte-limit guards fail closed", () => {
    const bytes = envelope(), expected = pin(bytes);
    for (const revision of [0, 17, 1.5, NaN]) assert.throws(() => encodeHistoryApproval({ ...expected, revision }, grant.reviewer), /pin/);
    for (const sha256 of ["A".repeat(64), "a".repeat(63), "a".repeat(63) + "\n"]) {
        assert.throws(() => encodeHistoryApproval({ ...expected, sha256 }, grant.reviewer), /pin/);
    }
    assert.throws(() => encodeHistoryApproval({ ...expected, world: "local\nworld" }, grant.reviewer), /id/);
    assert.throws(() => encodeHistoryApproval(expected, "reviewer\n"), /id/);
    for (const bad of [Buffer.alloc(12), bytes.subarray(0, 11), Buffer.alloc(MAX_HISTORY_APPROVAL_BYTES + 1)]) {
        const p = pin(bad);
        assert.throws(() => captureApprovedHistory(bad, signature(p), p, grant), /header|bounds/);
    }
    const wrongCount = pin(bytes, 2);
    assert.throws(() => captureApprovedHistory(bytes, signature(wrongCount), wrongCount, grant), /header/);
    const capped = envelope(MAX_HISTORY_APPROVAL_BYTES), p = pin(capped);
    assert.deepEqual(captureApprovedHistory(capped, signature(p), p, grant), capped);
});

// Canonical original one-object checkpoint, constructed independently of the native encoder.
function checkpoint(tick: bigint, x: number): Buffer {
    const b = Buffer.alloc(65);
    b.write("FLWCP001"); b.writeBigUInt64LE(tick, 8); b.writeBigUInt64LE(1n, 16);
    b.writeUInt32LE(1, 24); b.writeBigUInt64LE(1n, 28); b[36] = 4;
    b.writeFloatLE(x, 41); b.writeUInt32LE(crc32(b.subarray(0, 61)), 61);
    return b;
}

test("native replay on the exact captured approved bytes remains a separate required gate", t => {
    const fallback = resolve("target", "release", process.platform === "win32" ? "flare-server.exe" : "flare-server");
    const binary = process.env.FLARE_SERVER_FIXTURE_BIN ?? fallback;
    if (!existsSync(binary) && process.env.FLARE_REQUIRE_NATIVE !== "1") { t.skip("native fixture unavailable"); return; }
    const root = mkdtempSync(join(tmpdir(), "flare-history-review-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const old = join(root, "old.flw"), current = join(root, "current.flw"), bundle = join(root, "change.flc");
    const history = join(root, "history.flh"), reviewed = join(root, "reviewed.flh"), invalid = join(root, "invalid.flh");
    const run = (...args: string[]) => spawnSync(resolve(binary), args, { encoding: "utf8", timeout: 10_000 });
    const success = (...args: string[]) => { const r = run(...args); assert.equal(r.status, 0, r.stderr || String(r.error)); return r.stdout; };
    writeFileSync(old, checkpoint(1n, 0)); writeFileSync(current, checkpoint(2n, 1));
    success("--correct-checkpoint", current, "--from", old, "--entity", "1", "--bundle", bundle);
    success("--start-history", bundle, "--output", history);
    const bytes = readFileSync(history), expected = pin(bytes);
    writeFileSync(reviewed, captureApprovedHistory(bytes, signature(expected), expected, grant), { flag: "wx" });
    assert.match(success("--inspect-history", reviewed), /root_revision=0 latest_revision=1/);
    const corrupt = Buffer.from(bytes); corrupt[corrupt.length - 1] ^= 1;
    // An approval of corrupt bytes is not a successful replay, even with a matching pin/key.
    const badPin = pin(corrupt);
    writeFileSync(invalid, captureApprovedHistory(corrupt, signature(badPin), badPin, grant), { flag: "wx" });
    const rejected = run("--inspect-history", invalid);
    assert.ifError(rejected.error);
    assert.equal(rejected.status, 1);
});
