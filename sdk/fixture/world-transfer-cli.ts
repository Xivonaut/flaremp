/** Offline source preview and destination staging; no private keys or server start. */
import { type HistoryApprovalPin, type HistoryReviewerGrant } from "./history-approval.ts";
import { readReviewInput, readReviewPublicKey } from "./history-review.ts";
import { previewOfflineTransfer, stageOfflineTransfer, type OfflineTransferPin, type OfflineTransferGrant } from "./world-transfer.ts";

const [command, ...args] = process.argv.slice(2);
try {
    const preview = command === "preview" && args.length === 7;
    const stage = command === "stage" && args.length === 15;
    if (!preview && !stage) throw new Error("usage: world-transfer-cli.ts preview RECORD.flha WORLD REVISION HEAD_SHA256 REVIEWER REVIEWER_DER SERVER | stage RECORD.flha WORLD REVISION HEAD_SHA256 REVIEWER REVIEWER_DER SERVER SOURCE DESTINATION TRANSFER CHECKPOINT_SHA256 APPROVER APPROVER_DER PERMIT_SIG NEW_TRANSFER.flw");
    const [record, world, ordinal, sha256, reviewer, reviewerKey, server] = args;
    if (!/^(?:[1-9]|1[0-6])$/u.test(ordinal) || String(Number(ordinal)) !== ordinal) throw new Error("noncanonical revision");
    const history: HistoryApprovalPin = { world, revision: Number(ordinal), sha256 };
    const reviewGrant: HistoryReviewerGrant = { world, reviewer, role: "offline-spatial-history-reviewer", publicKey: readReviewPublicKey(reviewerKey) };
    if (preview) console.log(JSON.stringify({ mode: "preview", ...previewOfflineTransfer(record, history, reviewGrant, server) }));
    else {
        const [source, destination, transfer, checkpointSha256, approver, approverKey, sig, output] = args.slice(7);
        const pin: OfflineTransferPin = { history, source, destination, transfer, checkpointSha256 };
        const grant: OfflineTransferGrant = { world, source, destination, approver, role: "offline-world-transfer-approver", publicKey: readReviewPublicKey(approverKey) };
        const result = stageOfflineTransfer(record, output, pin, readReviewInput(sig, 64), grant, reviewGrant, server);
        console.log(JSON.stringify({ mode: "staged", source, destination, transfer, approver, ...result }));
    }
} catch (error) {
    console.error(error instanceof Error ? error.message : "offline transfer failed");
    process.exitCode = 1;
}
