/** Offline signature/digest gate for original FLH evidence, not a native replay or live authorization. */
import { createHash, KeyObject, verify } from "node:crypto";
import { validateResourceId } from "./index.ts";

export const MAX_HISTORY_APPROVAL_BYTES = 15_858_380;
export const MAX_HISTORY_APPROVAL_REVISION = 16;
export interface HistoryApprovalPin {
    readonly world: string;
    readonly revision: number;
    readonly sha256: string;
}

/** Independent operator configuration, never populated from the evidence or its signature. */
export interface HistoryReviewerGrant {
    readonly world: string;
    readonly reviewer: string;
    readonly role: "offline-spatial-history-reviewer";
    readonly publicKey: KeyObject;
}

/** Canonical domain-separated statement to sign outside the verifier. */
export function encodeHistoryApproval(pin: HistoryApprovalPin, reviewer: string): Buffer {
    validateResourceId(pin.world);
    validateResourceId(reviewer);
    if (!Number.isSafeInteger(pin.revision) || pin.revision < 1 || pin.revision > MAX_HISTORY_APPROVAL_REVISION
        || typeof pin.sha256 !== "string" || pin.sha256.length !== 64 || /[^0-9a-f]/u.test(pin.sha256)) {
        throw new Error("history approval pin rejected");
    }
    return Buffer.from(["FLARE-OFFLINE-SPATIAL-HISTORY-APPROVAL/1", pin.world, reviewer,
        String(pin.revision), pin.sha256, ""].join("\n"), "ascii");
}

/** Verify against a separately retained exact head pin and world-scoped reviewer key.
 * Return a private copy for subsequent native full-sequence replay. The FLH header check is
 * only a version/count guard; neither the signature nor this function validates FLC contents.
 */
export function captureApprovedHistory(
    bytes: Uint8Array, signature: Uint8Array, expected: HistoryApprovalPin, grant: HistoryReviewerGrant,
): Buffer {
    const statement = encodeHistoryApproval(expected, grant.reviewer);
    if (grant.world !== expected.world || grant.role !== "offline-spatial-history-reviewer") {
        throw new Error("history reviewer scope rejected");
    }
    const key = grant.publicKey;
    if (!(key instanceof KeyObject) || key.type !== "public" || key.asymmetricKeyType !== "ed25519") {
        throw new Error("expected trusted history reviewer Ed25519 public key");
    }
    if (!(bytes instanceof Uint8Array) || bytes.byteLength < 12 || bytes.byteLength > MAX_HISTORY_APPROVAL_BYTES
        || !(signature instanceof Uint8Array) || signature.byteLength !== 64) {
        throw new Error("history approval bounds rejected");
    }
    if (!verify(null, statement, key, Buffer.from(signature))) throw new Error("history approval signature rejected");
    const captured = Buffer.from(bytes);
    if (captured.length < 12 || captured.length > MAX_HISTORY_APPROVAL_BYTES
        || !captured.subarray(0, 8).equals(Buffer.from("FLHIS001", "ascii"))
        || captured.readUInt32LE(8) !== expected.revision) {
        throw new Error("history approval header rejected");
    }
    if (createHash("sha256").update(captured).digest("hex") !== expected.sha256) {
        throw new Error("history approval digest rejected");
    }
    return captured;
}
