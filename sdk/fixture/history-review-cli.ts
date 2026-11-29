/** Explicit local operator workflow; no private keys, automatic signing or restore. */
import { createPublicKey } from "node:crypto";
import { extname } from "node:path";
import { MAX_HISTORY_APPROVAL_BYTES, type HistoryApprovalPin, type HistoryReviewerGrant } from "./history-approval.ts";
import { publishHistoryReviewFile, readReviewInput, verifyHistoryReviewFile } from "./history-review.ts";

const [command, ...args] = process.argv.slice(2);
try {
    const publish = command === "publish" && args.length === 9;
    const verify = command === "verify" && args.length === 7;
    if (!publish && !verify) throw new Error("usage: history-review-cli.ts publish HISTORY SIGNATURE NEW.flha WORLD REVISION SHA256 REVIEWER PUBLIC_SPKI_DER SERVER | verify RECORD.flha WORLD REVISION SHA256 REVIEWER PUBLIC_SPKI_DER SERVER");
    if (publish && extname(args[0]) !== ".flh") throw new Error("expected final .flh history filename");
    const [world, ordinal, sha256, reviewer, keyPath, server] = args.slice(publish ? 3 : 1);
    if (!/^(?:[1-9]|1[0-6])$/u.test(ordinal) || String(Number(ordinal)) !== ordinal) throw new Error("noncanonical revision");
    const der = readReviewInput(keyPath, 44);
    const publicKey = createPublicKey({ key: der, format: "der", type: "spki" });
    if (publicKey.asymmetricKeyType !== "ed25519" || !publicKey.export({ format: "der", type: "spki" }).equals(der)) {
        throw new Error("expected canonical Ed25519 public SPKI DER");
    }
    const expected: HistoryApprovalPin = { world, revision: Number(ordinal), sha256 };
    const grant: HistoryReviewerGrant = { world, reviewer, role: "offline-spatial-history-reviewer", publicKey };
    const result = publish
        ? publishHistoryReviewFile(args[2], readReviewInput(args[0], MAX_HISTORY_APPROVAL_BYTES), readReviewInput(args[1], 64), expected, grant, server)
        : verifyHistoryReviewFile(args[0], expected, grant, server);
    console.log(JSON.stringify({ mode: publish ? "published" : "verified", ...result }));
} catch (error) {
    console.error(error instanceof Error ? error.message : "history review failed");
    process.exitCode = 1;
}
