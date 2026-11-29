/** Offline transfer preparation for original reviewed world state. No activation or authority handover. */
import { createHash, KeyObject, verify } from "node:crypto";
import { linkSync, lstatSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { validateResourceId } from "./index.ts";
import { encodeHistoryApproval, type HistoryApprovalPin, type HistoryReviewerGrant } from "./history-approval.ts";
import { captureReviewedTip } from "./history-review.ts";

export interface OfflineTransferPin {
    readonly history: HistoryApprovalPin;
    readonly source: string;
    readonly destination: string;
    readonly transfer: string;
    readonly checkpointSha256: string;
}
/** Independently provisioned local policy; not an activation credential or lease. */
export interface OfflineTransferGrant {
    readonly world: string;
    readonly source: string;
    readonly destination: string;
    readonly approver: string;
    readonly role: "offline-world-transfer-approver";
    readonly publicKey: KeyObject;
}

export function encodeOfflineTransferPermit(pin: OfflineTransferPin, approver: string): Buffer {
    // Reuse existing world/tip/digest and portable actor validation.
    encodeHistoryApproval(pin.history, approver);
    for (const id of [pin.source, pin.destination, pin.transfer]) validateResourceId(id);
    if (pin.source === pin.destination || typeof pin.checkpointSha256 !== "string" || pin.checkpointSha256.length !== 64
        || /[^0-9a-f]/u.test(pin.checkpointSha256)) throw new Error("offline transfer pin rejected");
    return Buffer.from(["FLARE-OFFLINE-WORLD-TRANSFER/1", pin.history.world, pin.source, pin.destination,
        pin.transfer, String(pin.history.revision), pin.history.sha256, pin.checkpointSha256, approver, ""].join("\n"), "ascii");
}

export function verifyOfflineTransferPermit(pin: OfflineTransferPin, signature: Uint8Array,
    grant: OfflineTransferGrant, reviewer: HistoryReviewerGrant): void {
    const statement = encodeOfflineTransferPermit(pin, grant.approver);
    if (grant.world !== pin.history.world || grant.source !== pin.source || grant.destination !== pin.destination
        || grant.role !== "offline-world-transfer-approver" || reviewer.world !== pin.history.world
        || reviewer.role !== "offline-spatial-history-reviewer" || reviewer.reviewer === grant.approver) {
        throw new Error("offline transfer scope or separation of duties rejected");
    }
    for (const key of [grant.publicKey, reviewer.publicKey]) {
        if (!(key instanceof KeyObject) || key.type !== "public" || key.asymmetricKeyType !== "ed25519") {
            throw new Error("expected separate trusted Ed25519 public keys");
        }
    }
    if (grant.publicKey.export({ format: "der", type: "spki" }).equals(reviewer.publicKey.export({ format: "der", type: "spki" }))) {
        throw new Error("offline transfer requires separate reviewer and approver keys");
    }
    if (!(signature instanceof Uint8Array) || signature.byteLength !== 64
        || !verify(null, statement, grant.publicKey, Buffer.from(signature))) throw new Error("offline transfer signature rejected");
}

export interface ReviewedTipPreview {
    readonly world: string;
    readonly revision: number;
    readonly headSha256: string;
    readonly checkpointSha256: string;
    readonly checkpointBytes: number;
}
function preview(bytes: Buffer, history: HistoryApprovalPin): ReviewedTipPreview {
    return Object.freeze({ world: history.world, revision: history.revision, headSha256: history.sha256,
        checkpointSha256: createHash("sha256").update(bytes).digest("hex"), checkpointBytes: bytes.length });
}
/** Source-side read-only candidate digest; no exported checkpoint or approval is created. */
export function previewOfflineTransfer(record: string, history: HistoryApprovalPin, reviewer: HistoryReviewerGrant,
    server: string): ReviewedTipPreview {
    return preview(captureReviewedTip(record, history, reviewer, server), history);
}

/** Destination-side staging: both independent grants, exact approved tip and selected transfer identity.
 * Output must be a new manual filename outside the periodic checkpoint naming scheme.
 * A separate stopped-authority/fencing procedure is required before any explicit restore.
 */
export function stageOfflineTransfer(record: string, output: string, pin: OfflineTransferPin, signature: Uint8Array,
    grant: OfflineTransferGrant, reviewer: HistoryReviewerGrant, server: string): ReviewedTipPreview {
    verifyOfflineTransferPermit(pin, signature, grant, reviewer);
    if (basename(output) !== `transfer-${pin.transfer}.flw`) throw new Error("expected exact manual transfer filename");
    const checkpoint = captureReviewedTip(record, pin.history, reviewer, server);
    const result = preview(checkpoint, pin.history);
    if (result.checkpointSha256 !== pin.checkpointSha256) throw new Error("offline transfer checkpoint digest rejected");
    const parent = dirname(output);
    if (!lstatSync(parent).isDirectory()) throw new Error("expected trusted nonsymlink transfer directory");
    const stage = mkdtempSync(join(parent, "flare-world-transfer-"));
    try {
        const temporary = join(stage, "candidate.flw");
        writeFileSync(temporary, checkpoint, { flag: "wx", mode: 0o600, flush: true });
        linkSync(temporary, output);
        return result;
    } finally { rmSync(stage, { recursive: true, force: true }); }
}
