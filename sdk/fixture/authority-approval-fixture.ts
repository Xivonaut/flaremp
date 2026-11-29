/** Finite local integration fixture only; never starts a live server. */
import { spawnSync } from "node:child_process";
import { resolve } from "node:path";
import { readApprovedAuthorityRecovery, type AuthorityRecoveryPin, type AuthorityRecoveryGrant } from "./authority-approval.ts";

/** Verify an independent signature before invoking the trusted fixed original
 * native example. Its stdin is the exact approved copy; no untrusted command,
 * shell, key discovery, network or general activation interface is involved.
 */
export function exerciseApprovedAuthorityRecovery(root: string, signature: Uint8Array, expected: AuthorityRecoveryPin,
    grant: AuthorityRecoveryGrant, trustedFixture: string): string {
    return exercise(root, signature, expected, grant, trustedFixture);
}

/** Same finite original fixture with an explicitly initialized local decision registry. */
export function exerciseRegisteredAuthorityRecovery(root: string, registryRoot: string, signature: Uint8Array,
    expected: AuthorityRecoveryPin, grant: AuthorityRecoveryGrant, trustedFixture: string): string {
    return exercise(root, signature, expected, grant, trustedFixture, registryRoot);
}

function exercise(root: string, signature: Uint8Array, expected: AuthorityRecoveryPin,
    grant: AuthorityRecoveryGrant, trustedFixture: string, registryRoot?: string): string {
    const captured = readApprovedAuthorityRecovery(root, signature, expected, grant);
    // The example is intentionally restricted to these known original labels.
    if (expected.world !== 9_007_199_254_740_993n || expected.source !== 10n || expected.destination !== 20n
        || expected.oldEpoch !== 1n || expected.nextEpoch !== 2n || expected.tick !== 1n) throw new Error("unsupported original authority fixture identity");
    const records = (captured.checkpointBytes - 32) / 33;
    if (records !== 1 && records !== 10_000) throw new Error("unsupported original authority fixture size");
    const args = [registryRoot === undefined ? "recover" : "recover-registered", resolve(root), captured.decision,
        String(captured.checkpointBytes), String(captured.checkpointCrc32)];
    if (registryRoot !== undefined) args.push(resolve(registryRoot), expected.sha256);
    const result = spawnSync(resolve(trustedFixture), args, {
        input: captured.bytes, encoding: "utf8", timeout: 10_000, maxBuffer: 16_384, shell: false, windowsHide: true,
    });
    const instance = captured.decision === "commit" ? expected.destination : expected.source;
    const required = `recovered instance=${instance} epoch=${expected.nextEpoch} tick=${expected.tick} records=${records}`;
    if (result.error || result.status !== 0 || result.stderr !== "" || result.stdout.trim() !== required) {
        throw new Error("native approved authority fixture rejected (inspect claim before retry)");
    }
    return required;
}
