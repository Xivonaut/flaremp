import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { crc32 } from "node:zlib";
import { captureApprovedHistory, encodeHistoryApproval, MAX_HISTORY_APPROVAL_BYTES,
    type HistoryApprovalPin, type HistoryReviewerGrant } from "./history-approval.ts";
import { captureHistoryReview, encodeHistoryReview, MAX_HISTORY_REVIEW_BYTES,
    publishHistoryReviewFile, readReviewInput, verifyHistoryReviewFile } from "./history-review.ts";
import { encodeOfflineTransferPermit, previewOfflineTransfer, stageOfflineTransfer, verifyOfflineTransferPermit,
    type OfflineTransferGrant, type OfflineTransferPin } from "./world-transfer.ts";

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

test("FLHA evidence is canonical and recaptures only matching independent approval", () => {
    const history = envelope(), expected = pin(history), sig = signature(expected);
    const record = encodeHistoryReview(history, sig, expected, grant);
    const statement = encodeHistoryApproval(expected, grant.reviewer);
    assert.equal(record.subarray(0, 8).toString(), "FLHAP001");
    assert.equal(record.readUInt32LE(8), statement.length);
    assert.equal(record.readUInt32LE(12), history.length);
    assert.deepEqual(record.subarray(16, 16 + statement.length), statement);
    assert.deepEqual(record.subarray(16 + statement.length, 80 + statement.length), sig);
    const captured = captureHistoryReview(record, expected, grant);
    assert.deepEqual(captured, history);
    assert.deepEqual(encodeHistoryReview(captured, sig, expected, grant), record);
    assert.throws(() => captureHistoryReview(record, { ...expected, revision: 2 }, grant), /statement/);
    assert.throws(() => captureHistoryReview(record, expected, { ...grant, reviewer: "other" }), /statement/);
    assert.throws(() => captureHistoryReview(record, expected, { ...grant, publicKey: generateKeyPairSync("ed25519").publicKey }), /signature/);
    record[record.length - 1] ^= 1;
    assert.deepEqual(captured, history);
    assert.throws(() => captureHistoryReview(record, expected, grant), /digest/);
});

test("FLHA rejects noncanonical lengths, truncation, trailing data and changed signed fields", () => {
    const history = envelope(), expected = pin(history), sig = signature(expected);
    const record = encodeHistoryReview(history, sig, expected, grant);
    for (let i = 0; i < record.length; i++) {
        assert.throws(() => captureHistoryReview(record.subarray(0, i), expected, grant), /review/);
    }
    assert.throws(() => captureHistoryReview(Buffer.concat([record, Buffer.alloc(1)]), expected, grant), /length/);
    for (const offset of [8, 12]) for (const length of [0, 0xffff_ffff]) {
        const bad = Buffer.from(record); bad.writeUInt32LE(length, offset);
        assert.throws(() => captureHistoryReview(bad, expected, grant), /length/);
    }
    for (const offset of [0, 16, 16 + record.readUInt32LE(8)]) {
        const bad = Buffer.from(record); bad[offset] ^= 1;
        assert.throws(() => captureHistoryReview(bad, expected, grant), /version|statement|signature/);
    }
    assert.throws(() => captureHistoryReview(Buffer.alloc(MAX_HISTORY_REVIEW_BYTES + 1), expected, grant), /bound/);
    const full = envelope(MAX_HISTORY_APPROVAL_BYTES), fullPin = pin(full);
    const fullRecord = encodeHistoryReview(full, signature(fullPin), fullPin, grant);
    assert.ok(fullRecord.length <= MAX_HISTORY_REVIEW_BYTES);
    assert.deepEqual(captureHistoryReview(fullRecord, fullPin, grant), full);
});

test("history review input bounds and regular files only", t => {
    const root = mkdtempSync(join(tmpdir(), "flare-review-input-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const file = join(root, "file"), linked = join(root, "linked");
    writeFileSync(file, Buffer.from([1, 2, 3]));
    assert.deepEqual(readReviewInput(file, 3), Buffer.from([1, 2, 3]));
    assert.throws(() => readReviewInput(file, 2), /limit/);
    assert.throws(() => readReviewInput(root, 3), /regular/);
    assert.throws(() => readReviewInput(file, MAX_HISTORY_REVIEW_BYTES + 1), /limit/);
    if (process.platform !== "win32") {
        symlinkSync(file, linked);
        assert.throws(() => readReviewInput(linked, 3), /nonsymlink/);
    }
});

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

test("native FLHA publication and offline CLI re-verification both require exact replay", t => {
    const fallback = resolve("target", "release", process.platform === "win32" ? "flare-server.exe" : "flare-server");
    const binary = process.env.FLARE_SERVER_FIXTURE_BIN ?? fallback;
    if (!existsSync(binary) && process.env.FLARE_REQUIRE_NATIVE !== "1") { t.skip("native fixture unavailable"); return; }
    const root = mkdtempSync(join(tmpdir(), "flare-review-workflow-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const old = join(root, "old.flw"), current = join(root, "current.flw"), bundle = join(root, "change.flc");
    const history = join(root, "history.flh"), output = join(root, "review.flha"), bad = join(root, "bad.flha");
    const signaturePath = join(root, "signature"), keyPath = join(root, "reviewer.der");
    const run = (program: string, ...args: string[]) => spawnSync(program, args, { encoding: "utf8", timeout: 15_000 });
    const success = (program: string, ...args: string[]) => { const r = run(program, ...args); assert.ifError(r.error); assert.equal(r.status, 0, r.stderr); return r.stdout; };
    writeFileSync(old, checkpoint(1n, 0)); writeFileSync(current, checkpoint(2n, 1));
    success(resolve(binary), "--correct-checkpoint", current, "--from", old, "--entity", "1", "--bundle", bundle);
    success(resolve(binary), "--start-history", bundle, "--output", history);
    const bytes = readFileSync(history), expected = pin(bytes), sig = signature(expected);
    writeFileSync(signaturePath, sig); writeFileSync(keyPath, publicKey.export({ type: "spki", format: "der" }));
    const cli = resolve("sdk/fixture/history-review-cli.ts");
    const trust = [expected.world, "1", expected.sha256, grant.reviewer, keyPath, resolve(binary)];
    const published = JSON.parse(success(process.execPath, cli, "publish", history, signaturePath, output, ...trust));
    assert.equal(published.mode, "published");
    assert.equal(published.historyBytes, bytes.length);
    const record = readFileSync(output);
    assert.equal(published.recordBytes, record.length);
    assert.deepEqual(record, encodeHistoryReview(bytes, sig, expected, grant));
    assert.deepEqual(JSON.parse(success(process.execPath, cli, "verify", output, ...trust)), { ...published, mode: "verified" });
    assert.deepEqual(verifyHistoryReviewFile(output, expected, grant, binary), {
        world: expected.world, revision: 1, sha256: expected.sha256, reviewer: grant.reviewer,
        historyBytes: bytes.length, recordBytes: record.length,
    });
    assert.throws(() => publishHistoryReviewFile(output, bytes, sig, expected, grant, binary), /EEXIST/);
    assert.deepEqual(readFileSync(output), record);
    const invalid = Buffer.from(bytes); invalid[invalid.length - 1] ^= 1;
    const badPin = pin(invalid), badSig = signature(badPin);
    assert.throws(() => publishHistoryReviewFile(bad, invalid, badSig, badPin, grant, binary), /native history replay/);
    assert.equal(existsSync(bad), false);
    writeFileSync(bad, encodeHistoryReview(invalid, badSig, badPin, grant));
    assert.throws(() => verifyHistoryReviewFile(bad, badPin, grant, binary), /native history replay/);
    assert.throws(() => verifyHistoryReviewFile(output, expected, grant, join(root, "missing-executable")), /native history replay/);
    const rejected = run(process.execPath, cli, "verify", output, expected.world, "01", ...trust.slice(2));
    assert.ifError(rejected.error); assert.equal(rejected.status, 1);
    const wrongTrust = [...trust]; wrongTrust[2] = badPin.sha256;
    const wrong = run(process.execPath, cli, "verify", output, ...wrongTrust);
    assert.ifError(wrong.error); assert.equal(wrong.status, 1);
    const pending = join(root, "history.flh.pending"), other = join(root, "other.flha");
    writeFileSync(pending, bytes);
    const pendingResult = run(process.execPath, cli, "publish", pending, signaturePath, other, ...trust);
    assert.ifError(pendingResult.error); assert.equal(pendingResult.status, 1);
    assert.match(pendingResult.stderr, /final \.flh/); assert.equal(existsSync(other), false);
    const privatePath = join(root, "private.der");
    writeFileSync(privatePath, privateKey.export({ type: "pkcs8", format: "der" }));
    const wrongKey = [...trust]; wrongKey[4] = privatePath;
    const privateResult = run(process.execPath, cli, "verify", output, ...wrongKey);
    assert.ifError(privateResult.error); assert.equal(privateResult.status, 1);
    assert.deepEqual(readFileSync(history), bytes);
    assert.deepEqual(readFileSync(output), record);
    assert.ok(readdirSync(root).every(name => !name.startsWith("flare-history-review-")));
});

const transferKeys = generateKeyPairSync("ed25519");
const transferGrant: OfflineTransferGrant = { world: grant.world, source: "source-instance", destination: "target-instance",
    approver: "transfer-approver", role: "offline-world-transfer-approver", publicKey: transferKeys.publicKey };
function transferPin(history: HistoryApprovalPin, checkpointSha256 = "a".repeat(64)): OfflineTransferPin {
    return { history, source: transferGrant.source, destination: transferGrant.destination, transfer: "migration-001", checkpointSha256 };
}
function transferSignature(p: OfflineTransferPin): Buffer { return sign(null, encodeOfflineTransferPermit(p, transferGrant.approver), transferKeys.privateKey); }

test("offline transfer permit binds both instances, exact head, transfer ID, checkpoint and separate approver", () => {
    const p = transferPin(pin(envelope())), sig = transferSignature(p);
    assert.equal(encodeOfflineTransferPermit(p, transferGrant.approver).toString(),
        `FLARE-OFFLINE-WORLD-TRANSFER/1\n${p.history.world}\n${p.source}\n${p.destination}\n${p.transfer}\n1\n${p.history.sha256}\n${p.checkpointSha256}\n${transferGrant.approver}\n`);
    assert.doesNotThrow(() => verifyOfflineTransferPermit(p, sig, transferGrant, grant));
    const alternatives = [{ ...p, destination: "other-target" }, { ...p, source: "other-source" },
        { ...p, transfer: "another-transfer" }, { ...p, history: { ...p.history, revision: 2 } },
        { ...p, history: { ...p.history, sha256: "b".repeat(64) } }, { ...p, checkpointSha256: "b".repeat(64) }];
    for (const other of alternatives) assert.throws(() => verifyOfflineTransferPermit(other, sig, transferGrant, grant), /scope|signature/);
    assert.throws(() => verifyOfflineTransferPermit(p, sig, { ...transferGrant, approver: grant.reviewer }, grant), /separation/);
    assert.throws(() => verifyOfflineTransferPermit(p, sig, { ...transferGrant, publicKey: grant.publicKey }, grant), /separate/);
    assert.throws(() => verifyOfflineTransferPermit(p, sig, { ...transferGrant, publicKey: transferKeys.privateKey }, grant), /public keys/);
    assert.throws(() => verifyOfflineTransferPermit(p, sig, { ...transferGrant, role: "reviewer" } as unknown as OfflineTransferGrant, grant), /scope/);
    assert.throws(() => verifyOfflineTransferPermit(p, sig.subarray(1), transferGrant, grant), /signature/);
    assert.throws(() => encodeOfflineTransferPermit({ ...p, destination: p.source }, transferGrant.approver), /pin/);
    assert.throws(() => encodeOfflineTransferPermit({ ...p, transfer: "invalid\nname" }, transferGrant.approver), /id/);
    assert.throws(() => encodeOfflineTransferPermit({ ...p, checkpointSha256: "A".repeat(64) }, transferGrant.approver), /pin/);
});

test("approved original world transfer stages only the exact native tip, with separate destination permit", t => {
    const fallback = resolve("target", "release", process.platform === "win32" ? "flare-server.exe" : "flare-server");
    const binary = process.env.FLARE_SERVER_FIXTURE_BIN ?? fallback;
    if (!existsSync(binary) && process.env.FLARE_REQUIRE_NATIVE !== "1") { t.skip("native fixture unavailable"); return; }
    const root = mkdtempSync(join(tmpdir(), "flare-transfer-test-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const old = join(root, "old.flw"), current = join(root, "current.flw"), bundle = join(root, "change.flc");
    const history = join(root, "history.flh"), record = join(root, "review.flha"), invalid = join(root, "invalid.flha");
    const source = checkpoint(2n, 1), expectedTip = checkpoint(2n, 0);
    writeFileSync(old, checkpoint(1n, 0)); writeFileSync(current, source);
    const run = (program: string, ...args: string[]) => spawnSync(program, args, { encoding: "utf8", timeout: 15_000 });
    const ok = (program: string, ...args: string[]) => { const r = run(program, ...args); assert.ifError(r.error); assert.equal(r.status, 0, r.stderr); return r.stdout; };
    ok(resolve(binary), "--correct-checkpoint", current, "--from", old, "--entity", "1", "--bundle", bundle);
    ok(resolve(binary), "--start-history", bundle, "--output", history);
    const bytes = readFileSync(history), expected = pin(bytes);
    publishHistoryReviewFile(record, bytes, signature(expected), expected, grant, binary);
    const expectedPreview = { world: expected.world, revision: 1, headSha256: expected.sha256,
        checkpointSha256: createHash("sha256").update(expectedTip).digest("hex"), checkpointBytes: expectedTip.length };
    const beforePreview = readdirSync(root).sort();
    assert.deepEqual(previewOfflineTransfer(record, expected, grant, binary), expectedPreview);
    assert.deepEqual(readdirSync(root).sort(), beforePreview);
    const p = transferPin(expected, expectedPreview.checkpointSha256), sig = transferSignature(p);
    const output = join(root, `transfer-${p.transfer}.flw`);
    const wrong = { ...p, checkpointSha256: "0".repeat(64) };
    assert.throws(() => stageOfflineTransfer(record, output, wrong, transferSignature(wrong), transferGrant, grant, binary), /checkpoint digest/);
    assert.throws(() => stageOfflineTransfer(record, output, p, sig, { ...transferGrant, destination: "wrong-destination" }, grant, binary), /scope/);
    assert.throws(() => stageOfflineTransfer(record, join(root, "tick-00000000000000000002.flw"), p, sig, transferGrant, grant, binary), /filename/);
    assert.equal(existsSync(output), false);
    const corrupt = Buffer.from(bytes); corrupt[corrupt.length - 1] ^= 1;
    const corruptPin = pin(corrupt), corruptTransfer = transferPin(corruptPin, p.checkpointSha256);
    writeFileSync(invalid, encodeHistoryReview(corrupt, signature(corruptPin), corruptPin, grant));
    assert.throws(() => stageOfflineTransfer(invalid, output, corruptTransfer, transferSignature(corruptTransfer), transferGrant, grant, binary), /native reviewed tip extraction/);
    assert.equal(existsSync(output), false);
    const reviewerKey = join(root, "reviewer.der"), approverKey = join(root, "approver.der"), permitPath = join(root, "permit.sig");
    writeFileSync(reviewerKey, grant.publicKey.export({ format: "der", type: "spki" }));
    writeFileSync(approverKey, transferGrant.publicKey.export({ format: "der", type: "spki" }));
    writeFileSync(permitPath, sig);
    const cli = resolve("sdk/fixture/world-transfer-cli.ts"), base = [record, expected.world, "1", expected.sha256, grant.reviewer, reviewerKey, resolve(binary)];
    assert.deepEqual(JSON.parse(ok(process.execPath, cli, "preview", ...base)), { mode: "preview", ...expectedPreview });
    const stageArgs = [...base, p.source, p.destination, p.transfer, p.checkpointSha256, transferGrant.approver, approverKey, permitPath, output];
    const staged = JSON.parse(ok(process.execPath, cli, "stage", ...stageArgs));
    assert.deepEqual(staged, { mode: "staged", source: p.source, destination: p.destination, transfer: p.transfer, approver: transferGrant.approver, ...expectedPreview });
    assert.deepEqual(readFileSync(output), expectedTip);
    const repeated = run(process.execPath, cli, "stage", ...stageArgs);
    assert.ifError(repeated.error); assert.equal(repeated.status, 1); assert.match(repeated.stderr, /EEXIST/);
    assert.deepEqual(readFileSync(output), expectedTip);
    assert.deepEqual(readFileSync(current), source);
    assert.deepEqual(readFileSync(history), bytes);
    assert.deepEqual(readFileSync(record), encodeHistoryReview(bytes, signature(expected), expected, grant));
    assert.ok(readdirSync(root).every(name => !name.startsWith("flare-history-review-") && !name.startsWith("flare-world-transfer-")));
});

test("full-capacity 16-revision original archive derives and stages the exact 10,000-record tip", t => {
    const fallback = resolve("target", "release", process.platform === "win32" ? "flare-server.exe" : "flare-server");
    const binary = process.env.FLARE_SERVER_FIXTURE_BIN ?? fallback;
    if (!existsSync(binary) && process.env.FLARE_REQUIRE_NATIVE !== "1") { t.skip("native fixture unavailable"); return; }
    const root = mkdtempSync(join(tmpdir(), "flare-transfer-capacity-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    function fullCheckpoint(tick: bigint, position: number) {
        const b = Buffer.alloc(330_032);
        b.write("FLWCP001"); b.writeBigUInt64LE(tick, 8); b.writeBigUInt64LE(10_000n, 16); b.writeUInt32LE(10_000, 24);
        for (let i = 0; i < 10_000; i++) {
            const at = 28 + i * 33;
            b.writeBigUInt64LE(BigInt(i + 1), at); b[at + 8] = 4;
            b.writeFloatLE(i < 128 ? position : 0, at + 13);
        }
        b.writeUInt32LE(crc32(b.subarray(0, b.length - 4)), b.length - 4);
        return b;
    }
    const old = join(root, "old.flw"), middle = join(root, "middle.flw"), initial = join(root, "root.flw");
    const atZero = join(root, "zero.flw"), atOne = join(root, "one.flw");
    const expectedTip = fullCheckpoint(3n, 1);
    for (const [path, bytes] of [[old, fullCheckpoint(1n, 0)], [middle, fullCheckpoint(2n, 1)],
        [initial, fullCheckpoint(3n, 2)], [atZero, fullCheckpoint(3n, 0)], [atOne, expectedTip]] as const) writeFileSync(path, bytes);
    const selected = Array.from({ length: 128 }, (_, i) => ["--entity", String(i + 1)]).flat();
    function correction(current: string, historical: string, name: string) {
        const path = join(root, name);
        const r = spawnSync(resolve(binary), ["--correct-checkpoint", current, "--from", historical, ...selected, "--bundle", path],
            { encoding: "utf8", timeout: 10_000 });
        assert.ifError(r.error); assert.equal(r.status, 0, r.stderr);
        const bytes = readFileSync(path); assert.equal(bytes.length, 991_144);
        const prefix = Buffer.alloc(4); prefix.writeUInt32LE(bytes.length);
        return Buffer.concat([prefix, bytes]);
    }
    const first = correction(initial, old, "first.flc"), even = correction(atZero, middle, "even.flc"), odd = correction(atOne, old, "odd.flc");
    const header = Buffer.alloc(12); header.write("FLHIS001"); header.writeUInt32LE(16, 8);
    const history = Buffer.concat([header, first, ...Array.from({ length: 15 }, (_, i) => i % 2 === 0 ? even : odd)]);
    assert.equal(history.length, MAX_HISTORY_APPROVAL_BYTES);
    const expected = pin(history, 16), record = join(root, "max.flha");
    publishHistoryReviewFile(record, history, signature(expected), expected, grant, binary);
    const candidate = previewOfflineTransfer(record, expected, grant, binary);
    assert.equal(candidate.checkpointBytes, 330_032);
    assert.equal(candidate.checkpointSha256, createHash("sha256").update(expectedTip).digest("hex"));
    const transfer = transferPin(expected, candidate.checkpointSha256), output = join(root, `transfer-${transfer.transfer}.flw`);
    assert.deepEqual(stageOfflineTransfer(record, output, transfer, transferSignature(transfer), transferGrant, grant, binary), candidate);
    assert.deepEqual(readFileSync(output), expectedTip);
    assert.ok(readdirSync(root).every(name => !name.startsWith("flare-history-review-") && !name.startsWith("flare-world-transfer-")));
});
