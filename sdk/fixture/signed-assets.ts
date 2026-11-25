/** Local original-data catalog signature fixture; no downloading, key discovery or installation. */
import { KeyObject, verify } from "node:crypto";
import { AssetCatalog, MAX_ASSETS, type AssetSpec } from "./assets.ts";
import { validateResourceId } from "./index.ts";

export const MAX_SIGNED_CATALOG_BYTES = 8192;
const MAGIC = "FLARE-ASSET-CATALOG/1";
export interface CatalogPin {
    readonly id: string;
    readonly revision: number;
}

function validatePin(pin: CatalogPin): void {
    validateResourceId(pin.id);
    if (!Number.isSafeInteger(pin.revision) || pin.revision < 1 || pin.revision > 0xffff_ffff) {
        throw new Error("catalog revision rejected");
    }
}

/** Canonical ASCII: domain marker, catalog identity, revision, sorted exact asset records, final LF. */
export function encodeAssetCatalog(pin: CatalogPin, catalog: AssetCatalog): Buffer {
    validatePin(pin);
    const specs = [...catalog.entries()].sort((a, b) => a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
    const bytes = Buffer.from([
        MAGIC, pin.id, String(pin.revision),
        ...specs.map(s => `${s.id} ${s.length} ${s.sha256}`), "",
    ].join("\n"), "ascii");
    if (bytes.length > MAX_SIGNED_CATALOG_BYTES) throw new Error("signed catalog byte limit");
    return bytes;
}

/** The caller supplies an independently trusted Ed25519 public key and exact catalog revision. */
export function verifySignedAssetCatalog(
    bytes: Uint8Array, signature: Uint8Array, trustedKey: KeyObject, expected: CatalogPin,
): AssetCatalog {
    validatePin(expected);
    if (!(trustedKey instanceof KeyObject) || trustedKey.type !== "public" || trustedKey.asymmetricKeyType !== "ed25519") {
        throw new Error("expected trusted Ed25519 public key");
    }
    if (!(bytes instanceof Uint8Array) || bytes.byteLength < 1 || bytes.byteLength > MAX_SIGNED_CATALOG_BYTES
        || !(signature instanceof Uint8Array) || signature.byteLength !== 64) {
        throw new Error("signed catalog bounds rejected");
    }
    const captured = Buffer.from(bytes);
    if (!verify(null, captured, trustedKey, Buffer.from(signature))) throw new Error("catalog signature rejected");
    // Verify exact bytes before decoding; ASCII excludes all noncanonical text/control characters.
    if (captured.some(b => b !== 10 && (b < 32 || b > 126))) throw new Error("catalog encoding rejected");
    const lines = captured.toString("ascii").split("\n");
    if (lines[0] !== MAGIC || lines[1] !== expected.id || lines[2] !== String(expected.revision)
        || lines[lines.length - 1] !== "" || lines.length < 5 || lines.length > MAX_ASSETS + 4) {
        throw new Error("catalog identity, revision or record count rejected");
    }
    const specs: AssetSpec[] = lines.slice(3, -1).map(line => {
        const fields = line.split(" ");
        if (fields.length !== 3 || !/^[1-9][0-9]{0,6}$/u.test(fields[1])) throw new Error("catalog asset record rejected");
        return { id: fields[0], length: Number(fields[1]), sha256: fields[2] };
    });
    const catalog = new AssetCatalog(specs);
    if (!encodeAssetCatalog(expected, catalog).equals(captured)) throw new Error("noncanonical catalog rejected");
    return catalog;
}
