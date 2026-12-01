/** Offline approval of exact original FAH bytes and one explicit recovery decision. */
import { createHash, KeyObject, verify } from "node:crypto";
import { validateResourceId } from "./index.ts";
import { readReviewInput } from "./history-review.ts";
import { join } from "node:path";
import { lstatSync } from "node:fs";

export const MAX_PARKED_APPROVAL_BYTES = 330_092;
const U64_MAX = (1n << 64n) - 1n;
export type RecoveryDecision = "commit" | "abort";
export interface AuthorityRecoveryPin {
    readonly world: bigint;
    readonly source: bigint;
    readonly oldEpoch: bigint;
    readonly destination: bigint;
    readonly nextEpoch: bigint;
    readonly tick: bigint;
    readonly recordBytes: number;
    readonly sha256: string;
    readonly decision: RecoveryDecision;
}
export interface AuthorityRecoveryGrant {
    readonly world: bigint;
    readonly source: bigint;
    readonly destination: bigint;
    readonly approver: string;
    readonly role: "offline-authority-recovery-approver";
    readonly publicKey: KeyObject;
}
function positiveU64(value: unknown): value is bigint {
    return typeof value === "bigint" && value > 0n && value <= U64_MAX;
}
export function encodeAuthorityRecoveryApproval(pin: AuthorityRecoveryPin, approver: string): Buffer {
    validateResourceId(approver);
    if (![pin.world, pin.source, pin.oldEpoch, pin.destination, pin.nextEpoch].every(positiveU64)
        || pin.source === pin.destination || pin.nextEpoch !== pin.oldEpoch + 1n
        || typeof pin.tick !== "bigint" || pin.tick < 0n || pin.tick > U64_MAX / 2n
        || !Number.isSafeInteger(pin.recordBytes) || pin.recordBytes < 92 || pin.recordBytes > MAX_PARKED_APPROVAL_BYTES
        || typeof pin.sha256 !== "string" || pin.sha256.length !== 64 || /[^0-9a-f]/u.test(pin.sha256)
        || (pin.decision !== "commit" && pin.decision !== "abort")) throw new Error("authority recovery pin rejected");
    return Buffer.from(["FLARE-OFFLINE-AUTHORITY-RECOVERY/1", String(pin.world), String(pin.source), String(pin.oldEpoch),
        String(pin.destination), String(pin.nextEpoch), String(pin.tick), String(pin.recordBytes), pin.sha256, pin.decision, approver, ""].join("\n"), "ascii");
}

export interface CapturedAuthorityRecovery {
    readonly bytes: Buffer;
    readonly checkpointBytes: number;
    readonly checkpointCrc32: number;
    readonly decision: RecoveryDecision;
}
/** The signed pin and grant are independent input. Native full decode and exact-byte claim remain required. */
export function captureApprovedAuthorityRecovery(bytes: Uint8Array, signature: Uint8Array, expected: AuthorityRecoveryPin,
    grant: AuthorityRecoveryGrant): CapturedAuthorityRecovery {
    const statement = encodeAuthorityRecoveryApproval(expected, grant.approver);
    if (grant.world !== expected.world || grant.source !== expected.source || grant.destination !== expected.destination
        || grant.role !== "offline-authority-recovery-approver") throw new Error("authority recovery grant scope rejected");
    const key = grant.publicKey;
    if (!(key instanceof KeyObject) || key.type !== "public" || key.asymmetricKeyType !== "ed25519") throw new Error("expected trusted Ed25519 public key");
    if (!(bytes instanceof Uint8Array) || bytes.byteLength !== expected.recordBytes || !(signature instanceof Uint8Array)
        || signature.byteLength !== 64) throw new Error("authority recovery byte bounds rejected");
    if (!verify(null, statement, key, Buffer.from(signature))) throw new Error("authority recovery signature rejected");
    const captured = Buffer.from(bytes);
    if (captured.length !== expected.recordBytes || !captured.subarray(0, 8).equals(Buffer.from("FLAUT001"))
        || [expected.world, expected.source, expected.oldEpoch, expected.destination, expected.nextEpoch, expected.tick]
            .some((value, index) => captured.readBigUInt64LE(8 + index * 8) !== value)) throw new Error("authority recovery header rejected");
    const checkpointBytes = captured.readUInt32LE(56);
    if (checkpointBytes !== captured.length - 60 || checkpointBytes < 32 || !captured.subarray(60, 68).equals(Buffer.from("FLWCP001"))
        || captured.readBigUInt64LE(68) !== expected.tick || checkpointBytes !== 32 + 33 * captured.readUInt32LE(84)) {
        throw new Error("authority recovery checkpoint header rejected");
    }
    if (createHash("sha256").update(captured).digest("hex") !== expected.sha256) throw new Error("authority recovery digest rejected");
    return Object.freeze({ bytes: captured, checkpointBytes, checkpointCrc32: captured.readUInt32LE(captured.length - 4), decision: expected.decision });
}

/** Explicit canonical file selection only; no claim, discovery or write. */
export function readApprovedAuthorityRecovery(root: string, signature: Uint8Array, expected: AuthorityRecoveryPin,
    grant: AuthorityRecoveryGrant): CapturedAuthorityRecovery {
    encodeAuthorityRecoveryApproval(expected, grant.approver);
    if (!lstatSync(root).isDirectory()) throw new Error("expected trusted nonsymlink authority directory");
    const name = `handover-${String(expected.world).padStart(20, "0")}-${String(expected.nextEpoch).padStart(20, "0")}.fah`;
    return captureApprovedAuthorityRecovery(readReviewInput(join(root, name), MAX_PARKED_APPROVAL_BYTES), signature, expected, grant);
}
