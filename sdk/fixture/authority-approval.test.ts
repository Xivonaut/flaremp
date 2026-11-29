import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { test } from "node:test";
import { crc32 } from "node:zlib";
import { captureApprovedAuthorityRecovery, encodeAuthorityRecoveryApproval, readApprovedAuthorityRecovery,
    MAX_PARKED_APPROVAL_BYTES, type AuthorityRecoveryPin, type AuthorityRecoveryGrant, type RecoveryDecision } from "./authority-approval.ts";
import { exerciseApprovedAuthorityRecovery, exerciseRegisteredAuthorityRecovery } from "./authority-approval-fixture.ts";

const keys = generateKeyPairSync("ed25519");
const world = 9_007_199_254_740_993n;
const grant: AuthorityRecoveryGrant = { world, source: 10n, destination: 20n, approver: "recovery-reviewer",
    role: "offline-authority-recovery-approver", publicKey: keys.publicKey };
const recordName = `handover-${String(world).padStart(20, "0")}-00000000000000000002.fah`;
const claimName = recordName.replace(/\.fah$/u, ".claimed");
function pin(bytes: Uint8Array, decision: RecoveryDecision = "commit"): AuthorityRecoveryPin {
    return { world, source: 10n, oldEpoch: 1n, destination: 20n, nextEpoch: 2n, tick: 1n,
        recordBytes: bytes.byteLength, sha256: createHash("sha256").update(bytes).digest("hex"), decision };
}
function signature(p: AuthorityRecoveryPin): Buffer { return sign(null, encodeAuthorityRecoveryApproval(p, grant.approver), keys.privateKey); }
function originalRecord(count = 1): Buffer {
    const checkpoint = Buffer.alloc(32 + count * 33);
    checkpoint.write("FLWCP001"); checkpoint.writeBigUInt64LE(1n, 8); checkpoint.writeBigUInt64LE(BigInt(count), 16); checkpoint.writeUInt32LE(count, 24);
    for (let i = 0; i < count; i++) {
        const offset = 28 + i * 33;
        checkpoint.writeBigUInt64LE(BigInt(i + 1), offset); checkpoint[offset + 8] = 4; checkpoint.writeUInt32LE(i % 4, offset + 9);
    }
    checkpoint.writeUInt32LE(crc32(checkpoint.subarray(0, checkpoint.length - 4)), checkpoint.length - 4);
    const header = Buffer.alloc(60); header.write("FLAUT001");
    [world, 10n, 1n, 20n, 2n, 1n].forEach((v, i) => header.writeBigUInt64LE(v, 8 + i * 8));
    header.writeUInt32LE(checkpoint.length, 56);
    return Buffer.concat([header, checkpoint]);
}

test("exact recovery approval binds full uint64 identity, record digest and decision to canonical bytes", () => {
    const bytes = originalRecord(), p = pin(bytes), sig = signature(p);
    assert.equal(encodeAuthorityRecoveryApproval(p, grant.approver).toString(),
        `FLARE-OFFLINE-AUTHORITY-RECOVERY/1\n${world}\n10\n1\n20\n2\n1\n${bytes.length}\n${p.sha256}\ncommit\nrecovery-reviewer\n`);
    const capture = captureApprovedAuthorityRecovery(bytes, sig, p, grant);
    assert.deepEqual(capture.bytes, bytes);
    assert.equal(capture.checkpointBytes, 65);
    assert.equal(capture.decision, "commit");
    bytes[bytes.length - 1] ^= 1;
    assert.notDeepEqual(capture.bytes, bytes);
    assert.throws(() => captureApprovedAuthorityRecovery(bytes, sig, p, grant), /digest/);
    const abort = { ...p, decision: "abort" as const };
    assert.throws(() => captureApprovedAuthorityRecovery(capture.bytes, sig, abort, grant), /signature/);
    assert.equal(captureApprovedAuthorityRecovery(capture.bytes, signature(abort), abort, grant).decision, "abort");
});

test("wrong grants, keys, epochs, canonical identities and exact digest are refused", () => {
    const bytes = originalRecord(), p = pin(bytes), sig = signature(p);
    for (const bad of [{ ...grant, world: 1n }, { ...grant, source: 11n }, { ...grant, destination: 21n },
        { ...grant, role: "viewer" } as unknown as AuthorityRecoveryGrant]) assert.throws(() => captureApprovedAuthorityRecovery(bytes, sig, p, bad), /scope/);
    assert.throws(() => captureApprovedAuthorityRecovery(bytes, sig, p, { ...grant, approver: "other" }), /signature/);
    assert.throws(() => captureApprovedAuthorityRecovery(bytes, sig, p, { ...grant, publicKey: generateKeyPairSync("ed25519").publicKey }), /signature/);
    assert.throws(() => captureApprovedAuthorityRecovery(bytes, sig, p, { ...grant, publicKey: keys.privateKey }), /public key/);
    assert.throws(() => captureApprovedAuthorityRecovery(bytes, sig.subarray(1), p, grant), /bounds/);
    for (const bad of [{ ...p, world: 0n }, { ...p, source: 20n }, { ...p, oldEpoch: (1n << 64n) - 1n },
        { ...p, nextEpoch: 3n }, { ...p, tick: -1n }, { ...p, tick: 1n << 63n }, { ...p, recordBytes: 91 },
        { ...p, recordBytes: MAX_PARKED_APPROVAL_BYTES + 1 }, { ...p, sha256: "A".repeat(64) }]) assert.throws(() => encodeAuthorityRecoveryApproval(bad, grant.approver), /pin/);
    assert.throws(() => encodeAuthorityRecoveryApproval(p, "reviewer\n"), /id/);
    const other = { ...p, sha256: "a".repeat(64) };
    assert.throws(() => captureApprovedAuthorityRecovery(bytes, signature(other), p, grant), /signature/);
});

test("signed malformed FAH header and length fail, maximum original record is accepted by byte gate", () => {
    const bytes = originalRecord();
    for (const offset of [0, 8, 16, 24, 32, 40, 48, 56, 60, 68, 84]) {
        const bad = Buffer.from(bytes); bad[offset] ^= 1; const p = pin(bad);
        assert.throws(() => captureApprovedAuthorityRecovery(bad, signature(p), p, grant), /header/);
    }
    const p = pin(bytes);
    assert.throws(() => captureApprovedAuthorityRecovery(bytes.subarray(0, bytes.length - 1), signature(p), p, grant), /bounds/);
    const maximum = originalRecord(10_000), maxPin = pin(maximum);
    assert.equal(maximum.length, MAX_PARKED_APPROVAL_BYTES);
    assert.deepEqual(captureApprovedAuthorityRecovery(maximum, signature(maxPin), maxPin, grant).bytes, maximum);
});

test("canonical file lookup is read-only and rejects nonregular or symlink artifact", t => {
    const root = mkdtempSync(join(tmpdir(), "flare-authority-approval-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const bytes = originalRecord(), p = pin(bytes), final = join(root, recordName);
    writeFileSync(final, bytes);
    assert.deepEqual(readApprovedAuthorityRecovery(root, signature(p), p, grant).bytes, bytes);
    assert.deepEqual(readdirSync(root), [recordName]);
    if (process.platform !== "win32") {
        rmSync(final); const other = join(root, "other"); writeFileSync(other, bytes); symlinkSync(other, final);
        assert.throws(() => readApprovedAuthorityRecovery(root, signature(p), p, grant), /nonsymlink/);
    }
});

test("strict native exact claim consumes only captured approved bytes and the selected decision", t => {
    const fallback = resolve("target", "release", "examples", process.platform === "win32" ? "authority_approval_fixture.exe" : "authority_approval_fixture");
    const fixture = process.env.FLARE_AUTHORITY_FIXTURE_BIN ?? fallback;
    if (!existsSync(fixture) && process.env.FLARE_REQUIRE_AUTHORITY_NATIVE !== "1") { t.skip("native authority fixture unavailable"); return; }
    const root = mkdtempSync(join(tmpdir(), "flare-authority-native-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    for (const [decision, size, count, instance] of [["commit", "max", 10_000, 20], ["abort", "small", 1, 10]] as const) {
        const dir = join(root, decision); mkdirSync(dir);
        const prepared = spawnSync(resolve(fixture), ["prepare", dir, size], { encoding: "utf8", timeout: 10_000, maxBuffer: 16_384 });
        assert.ifError(prepared.error); assert.equal(prepared.status, 0, prepared.stderr);
        const path = join(dir, recordName), bytes = readFileSync(path);
        assert.deepEqual(bytes, originalRecord(count));
        const expected = pin(bytes, decision), sig = signature(expected);
        const capture = readApprovedAuthorityRecovery(dir, sig, expected, grant);
        const native = (approved: typeof capture) => spawnSync(resolve(fixture), ["recover", dir, approved.decision,
            String(approved.checkpointBytes), String(approved.checkpointCrc32)], { input: approved.bytes, encoding: "utf8", timeout: 10_000, maxBuffer: 16_384 });
        // A file changed after approval never consumes a claim; restore original fixture bytes for the positive case.
        const changed = Buffer.from(bytes); changed[changed.length - 1] ^= 1; writeFileSync(path, changed);
        const mismatch = native(capture); assert.ifError(mismatch.error); assert.notEqual(mismatch.status, 0); assert.match(mismatch.stderr, /ExactRecordMismatch/);
        assert.equal(existsSync(join(dir, claimName)), false);
        // The same changed original file may be signed by a test key; semantic native decode is still required.
        const invalidPin = pin(changed, decision), invalidCapture = readApprovedAuthorityRecovery(dir, signature(invalidPin), invalidPin, grant);
        const invalid = native(invalidCapture); assert.ifError(invalid.error); assert.notEqual(invalid.status, 0); assert.match(invalid.stderr, /Checksum/);
        assert.equal(existsSync(join(dir, claimName)), false);
        writeFileSync(path, bytes);
        const invalidSignature = Buffer.from(sig); invalidSignature[0] ^= 1;
        assert.throws(() => exerciseApprovedAuthorityRecovery(dir, invalidSignature, expected, grant, fixture), /signature/);
        assert.equal(existsSync(join(dir, claimName)), false);
        assert.equal(exerciseApprovedAuthorityRecovery(dir, sig, expected, grant, fixture), `recovered instance=${instance} epoch=2 tick=1 records=${count}`);
        assert.deepEqual(readFileSync(path), bytes);
        assert.equal(existsSync(join(dir, claimName)), true);
        const repeated = native(capture); assert.ifError(repeated.error); assert.notEqual(repeated.status, 0); assert.match(repeated.stderr, /AlreadyClaimed/);
    }
});

test("signed original FAH decision uses the real SHA-256 pointer and shared registry rejects a second root", t => {
    const fallback = resolve("target", "release", "examples", process.platform === "win32" ? "authority_approval_fixture.exe" : "authority_approval_fixture");
    const fixture = process.env.FLARE_AUTHORITY_FIXTURE_BIN ?? fallback;
    if (!existsSync(fixture) && process.env.FLARE_REQUIRE_AUTHORITY_NATIVE !== "1") { t.skip("native authority fixture unavailable"); return; }
    const root = mkdtempSync(join(tmpdir(), "flare-authority-registry-native-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const registry = join(root, "registry"), first = join(root, "first"), second = join(root, "second");
    for (const path of [registry, first, second]) mkdirSync(path);
    const init = spawnSync(resolve(fixture), ["registry-init", registry], { encoding: "utf8", timeout: 10_000 });
    assert.ifError(init.error); assert.equal(init.status, 0, init.stderr);
    const prepare = spawnSync(resolve(fixture), ["prepare", first, "max"], { encoding: "utf8", timeout: 10_000 });
    assert.ifError(prepare.error); assert.equal(prepare.status, 0, prepare.stderr);
    const bytes = readFileSync(join(first, recordName)); writeFileSync(join(second, recordName), bytes);
    const approved = pin(bytes, "commit"), sig = signature(approved), bad = Buffer.from(sig); bad[0] ^= 1;
    assert.throws(() => exerciseRegisteredAuthorityRecovery(first, registry, bad, approved, grant, fixture), /signature/);
    assert.equal(existsSync(join(first, claimName)), false);
    assert.equal(readdirSync(registry).length, 1);
    assert.equal(exerciseRegisteredAuthorityRecovery(first, registry, sig, approved, grant, fixture), "recovered instance=20 epoch=2 tick=1 records=10000");
    const saved = readFileSync(join(registry, "epoch-00000000000000000002.far"));
    assert.equal(saved.length, 104); assert.equal(saved.subarray(64, 96).toString("hex"), approved.sha256); assert.equal(saved[96], 1);
    const conflicting = pin(bytes, "abort");
    assert.throws(() => exerciseRegisteredAuthorityRecovery(second, registry, signature(conflicting), conflicting, grant, fixture), /native approved authority fixture rejected/);
    assert.equal(existsSync(join(second, claimName)), false);
    assert.deepEqual(readFileSync(join(registry, "epoch-00000000000000000002.far")), saved);
    assert.equal(readdirSync(registry).length, 2);
});
