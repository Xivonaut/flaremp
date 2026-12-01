/** Internal local synthetic asset transfer/cache fixture. No network, archive or engine loader. */
import { createHash } from "node:crypto";
import { lstat, open, link, mkdtemp, rm, writeFile } from "node:fs/promises";
import { join } from "node:path";
import { validateResourceId } from "./index.ts";

export const CHUNK_BYTES = 16 * 1024;
export const MAX_ASSET_BYTES = 2 * 1024 * 1024;
export const MAX_CATALOG_BYTES = 16 * 1024 * 1024;
export const MAX_ASSETS = 64;
export const MAX_TRANSFERS = 4;
export const MAX_TRANSFER_BYTES = 8 * 1024 * 1024;

/** Temporary admission pressure; callers may reconsider on a later explicit scheduling step. */
export class AssetBackpressureError extends Error {}
export class AssetCacheCapacityError extends Error {}

export interface AssetSpec { readonly id: string; readonly length: number; readonly sha256: string }
export interface TransferTicket { readonly id: string; readonly generation: number }
function sha256(bytes: Uint8Array): string { return createHash("sha256").update(bytes).digest("hex"); }
function verifyBytes(spec: AssetSpec, bytes: Uint8Array): void {
    if (bytes.byteLength !== spec.length || sha256(bytes) !== spec.sha256) throw new Error("asset integrity mismatch");
}

/** Trust anchor: caller supplies separately reviewed exact byte lengths and SHA-256 pins. */
export class AssetCatalog {
    #specs = new Map<string, AssetSpec>();
    readonly declaredBytes: number;
    constructor(specs: readonly AssetSpec[]) {
        if (!Array.isArray(specs) || specs.length === 0 || specs.length > MAX_ASSETS) throw new Error("asset catalog count rejected");
        let bytes = 0;
        const digests = new Map<string, number>();
        for (const item of specs) {
            validateResourceId(item.id);
            if (!Number.isSafeInteger(item.length) || item.length < 1 || item.length > MAX_ASSET_BYTES
                || typeof item.sha256 !== "string" || item.sha256.length !== 64 || /[^0-9a-f]/u.test(item.sha256)) throw new Error("asset descriptor rejected");
            if (this.#specs.has(item.id)) throw new Error("duplicate asset id");
            if (digests.has(item.sha256) && digests.get(item.sha256) !== item.length) throw new Error("conflicting digest length");
            digests.set(item.sha256, item.length);
            bytes += item.length;
            if (bytes > MAX_CATALOG_BYTES) throw new Error("asset catalog byte limit");
            this.#specs.set(item.id, Object.freeze({ id: item.id, length: item.length, sha256: item.sha256 }));
        }
        this.declaredBytes = bytes;
    }
    spec(id: string): AssetSpec {
        const spec = this.#specs.get(id);
        if (!spec) throw new Error("asset not in trusted catalog");
        return spec;
    }
    entries(): readonly AssetSpec[] { return Object.freeze([...this.#specs.values()]); }
}

export class VerifiedAsset {
    readonly spec: AssetSpec;
    #bytes: Buffer;
    constructor(spec: AssetSpec, bytes: Uint8Array) {
        // Copy before validating; do not expose the verified backing buffer.
        if (bytes.byteLength > MAX_ASSET_BYTES) throw new Error("asset byte limit");
        this.spec = Object.freeze({ ...spec });
        this.#bytes = Buffer.from(bytes);
        verifyBytes(this.spec, this.#bytes);
    }
    bytes(): Buffer { return Buffer.from(this.#bytes); }
}

interface Transfer {
    readonly ticket: TransferTicket;
    readonly spec: AssetSpec;
    readonly buffer: Buffer;
    readonly received: Uint8Array;
    receivedCount: number;
}
export class AssetReceiver {
    #catalog: AssetCatalog;
    #active = new Map<string, Transfer>();
    #generation = 0;
    #reserved = 0;
    #maxTransfers: number;
    #maxBytes: number;
    constructor(catalog: AssetCatalog, maxTransfers = MAX_TRANSFERS, maxBytes = MAX_TRANSFER_BYTES) {
        if (!Number.isSafeInteger(maxTransfers) || maxTransfers < 1 || maxTransfers > MAX_TRANSFERS || !Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_TRANSFER_BYTES) throw new Error("transfer policy rejected");
        this.#catalog = catalog;
        this.#maxTransfers = maxTransfers;
        this.#maxBytes = maxBytes;
    }
    stats(): { active: number; reservedBytes: number } { return { active: this.#active.size, reservedBytes: this.#reserved }; }
    begin(id: string): TransferTicket {
        const spec = this.#catalog.spec(id);
        if (this.#active.has(id)) throw new Error("asset transfer already active");
        if (this.#active.size >= this.#maxTransfers || this.#reserved + spec.length > this.#maxBytes) throw new Error("asset transfer backpressure");
        if (this.#generation === Number.MAX_SAFE_INTEGER) throw new Error("transfer generation exhausted");
        const ticket = Object.freeze({ id, generation: ++this.#generation });
        this.#active.set(id, { ticket, spec, buffer: Buffer.alloc(spec.length), received: new Uint8Array(Math.ceil(spec.length / CHUNK_BYTES)), receivedCount: 0 });
        this.#reserved += spec.length;
        return ticket;
    }
    #lookup(ticket: TransferTicket): Transfer {
        const active = this.#active.get(ticket.id);
        if (!active || active.ticket !== ticket) throw new Error("unknown or stale asset transfer");
        return active;
    }
    #release(active: Transfer): void {
        this.#active.delete(active.ticket.id);
        this.#reserved -= active.spec.length;
    }
    receive(ticket: TransferTicket, offset: number, chunk: Uint8Array): "accepted" | "duplicate" {
        const active = this.#lookup(ticket);
        if (!Number.isSafeInteger(offset) || offset < 0 || offset >= active.spec.length || offset % CHUNK_BYTES !== 0
            || !(chunk instanceof Uint8Array) || chunk.byteLength !== Math.min(CHUNK_BYTES, active.spec.length - offset)) throw new Error("asset chunk bounds rejected");
        const index = offset / CHUNK_BYTES;
        const bytes = Buffer.from(chunk);
        if (active.received[index]) {
            if (!active.buffer.subarray(offset, offset + bytes.length).equals(bytes)) {
                this.#release(active);
                throw new Error("conflicting asset chunk; transfer discarded");
            }
            return "duplicate";
        }
        bytes.copy(active.buffer, offset);
        active.received[index] = 1;
        active.receivedCount++;
        return "accepted";
    }
    /** Bounded immutable snapshot of exact outstanding ranges, not a retry command. */
    missingOffsets(ticket: TransferTicket): readonly number[] {
        const active = this.#lookup(ticket);
        const missing: number[] = [];
        for (let index = 0; index < active.received.length; index++) {
            if (!active.received[index]) missing.push(index * CHUNK_BYTES);
        }
        return Object.freeze(missing);
    }
    finish(ticket: TransferTicket): VerifiedAsset {
        const active = this.#lookup(ticket);
        if (active.receivedCount !== active.received.length) throw new Error("asset transfer incomplete");
        this.#release(active);
        return new VerifiedAsset(active.spec, active.buffer); // SHA mismatch leaves no active transfer
    }
    cancel(ticket: TransferTicket): boolean {
        const active = this.#active.get(ticket.id);
        if (!active || active.ticket !== ticket) return false;
        this.#release(active);
        return true;
    }
}

function isMissing(error: unknown): boolean { return typeof error === "object" && error !== null && "code" in error && error.code === "ENOENT"; }
function isExists(error: unknown): boolean { return typeof error === "object" && error !== null && "code" in error && error.code === "EEXIST"; }
async function regular(path: string, length: number): Promise<void> {
    const info = await lstat(path);
    if (!info.isFile() || info.size !== length) throw new Error("asset file type or length rejected");
}

export type CacheAuditStatus = "verified" | "missing" | "unusable";
export interface CacheAuditEntry {
    readonly sha256: string;
    readonly length: number;
    readonly ids: readonly string[];
    readonly status: CacheAuditStatus;
}
export interface CacheAudit {
    readonly entries: readonly CacheAuditEntry[];
    readonly declaredUniqueBytes: number;
    readonly verifiedBytes: number;
    readonly missingBytes: number;
    readonly unusableBytes: number;
}
export interface CacheCapacity {
    readonly limitBytes:number|null;
    readonly knownBytes:number;
    readonly availableBytes:number|null;
    readonly overBudget:boolean;
}

/** Dedicated operator-controlled directory for ONE reviewed catalog. No scan or overwrite. */
export class LocalAssetCache {
    #root: string;
    #catalog: AssetCatalog;
    #busy = false;
    #maxKnownBytes:number|undefined;
    constructor(root: string, catalog: AssetCatalog,maxKnownBytes?:number) {
        if(maxKnownBytes!==undefined&&(!Number.isSafeInteger(maxKnownBytes)||maxKnownBytes<0||maxKnownBytes>MAX_CATALOG_BYTES))
            throw new Error("asset cache capacity rejected");
        this.#root=root;this.#catalog=catalog;this.#maxKnownBytes=maxKnownBytes;
    }
    async #exclusive<T>(operation: () => Promise<T>): Promise<T> {
        if (this.#busy) throw new Error("asset cache busy");
        this.#busy = true;
        try {
            if (!(await lstat(this.#root)).isDirectory()) throw new Error("expected trusted nonsymlink cache directory");
            return await operation();
        } finally { this.#busy = false; }
    }
    #path(spec: AssetSpec): string { return join(this.#root, `sha256-${spec.sha256}.bin`); }
    /** Known exact-size regular entries only, unique by digest. No directory traversal or repair. */
    async #knownBytes(signal?:AbortSignal):Promise<number> {
        const seen=new Set<string>();
        let bytes=0;
        for(const spec of this.#catalog.entries()) {
            if(seen.has(spec.sha256)) continue;
            seen.add(spec.sha256);
            signal?.throwIfAborted();
            try {await regular(this.#path(spec),spec.length);}
            catch(error) {signal?.throwIfAborted();if(isMissing(error)) continue;throw error;}
            bytes+=spec.length;
        }
        signal?.throwIfAborted();
        return bytes;
    }
    async capacity(signal?:AbortSignal):Promise<CacheCapacity> {
        signal?.throwIfAborted();
        return this.#exclusive(async()=>{
            const knownBytes=await this.#knownBytes(signal);
            const limit=this.#maxKnownBytes;
            return Object.freeze({limitBytes:limit??null,knownBytes,
                availableBytes:limit===undefined?null:Math.max(0,limit-knownBytes),
                overBudget:limit!==undefined&&knownBytes>limit});
        });
    }
    async #read(spec: AssetSpec, signal?: AbortSignal): Promise<Buffer | undefined> {
        signal?.throwIfAborted();
        const path = this.#path(spec);
        try { await regular(path, spec.length); }
        catch (error) { signal?.throwIfAborted(); if (isMissing(error)) return undefined; throw error; }
        signal?.throwIfAborted();
        const handle = await open(path, "r");
        try {
            signal?.throwIfAborted();
            const stat = await handle.stat();
            signal?.throwIfAborted();
            if (!stat.isFile() || stat.size !== spec.length) throw new Error("asset file type or length rejected");
            const bytes = Buffer.alloc(spec.length + 1);
            let used = 0;
            while (used < bytes.length) {
                const { bytesRead } = await handle.read(bytes, used, bytes.length - used, used);
                signal?.throwIfAborted();
                if (bytesRead === 0) break;
                used += bytesRead;
            }
            const content = bytes.subarray(0, used);
            verifyBytes(spec, content);
            return Buffer.from(content);
        } finally { await handle.close(); }
    }
    async read(id: string, signal?: AbortSignal): Promise<Buffer | undefined> {
        signal?.throwIfAborted();
        const spec = this.#catalog.spec(id);
        const result = await this.#exclusive(() => this.#read(spec, signal));
        signal?.throwIfAborted();
        return result;
    }
    async #requireCapacity(spec:AssetSpec,signal?:AbortSignal):Promise<void> {
        if(this.#maxKnownBytes!==undefined&&(await this.#knownBytes(signal))+spec.length>this.#maxKnownBytes)
            throw new AssetCacheCapacityError("asset cache capacity exhausted");
        signal?.throwIfAborted();
    }
    /** Verified hit or advisory miss admission before source I/O; put rechecks capacity. */
    async prepare(id:string,signal?:AbortSignal):Promise<Buffer|undefined> {
        signal?.throwIfAborted();
        const spec=this.#catalog.spec(id);
        const result=await this.#exclusive(async()=>{
            const existing=await this.#read(spec,signal);
            signal?.throwIfAborted();
            if(existing) return existing;
            await this.#requireCapacity(spec,signal);
            return undefined;
        });
        signal?.throwIfAborted();
        return result;
    }
    /** Read-only, bounded inspection of known content; never scan or repair the directory. */
    async audit(): Promise<CacheAudit> {
        return this.#exclusive(async () => {
            const unique = new Map<string, { spec: AssetSpec; ids: string[] }>();
            for (const spec of this.#catalog.entries()) {
                const entry = unique.get(spec.sha256);
                if (entry) entry.ids.push(spec.id);
                else unique.set(spec.sha256, { spec, ids: [spec.id] });
            }
            const entries: CacheAuditEntry[] = [];
            const bytes = { verified: 0, missing: 0, unusable: 0 };
            for (const { spec, ids } of unique.values()) {
                let status: CacheAuditStatus;
                try { status = await this.#read(spec) ? "verified" : "missing"; }
                catch { status = "unusable"; }
                bytes[status] += spec.length;
                entries.push(Object.freeze({ sha256: spec.sha256, length: spec.length, ids: Object.freeze(ids), status }));
            }
            return Object.freeze({
                entries: Object.freeze(entries),
                declaredUniqueBytes: bytes.verified + bytes.missing + bytes.unusable,
                verifiedBytes: bytes.verified, missingBytes: bytes.missing, unusableBytes: bytes.unusable,
            });
        });
    }
    /** Exclusive atomic publication via hard link; a corrupt existing entry is never overwritten. */
    async put(id: string, asset: VerifiedAsset, signal?: AbortSignal): Promise<"stored" | "hit"> {
        signal?.throwIfAborted();
        const spec = this.#catalog.spec(id);
        return this.#exclusive(async () => {
            signal?.throwIfAborted();
            if (asset.spec.id !== id || asset.spec.sha256 !== spec.sha256 || asset.spec.length !== spec.length) throw new Error("asset catalog mismatch");
            const bytes = asset.bytes();
            verifyBytes(spec, bytes);
            const existing = await this.#read(spec, signal);
            signal?.throwIfAborted();
            if (existing) return "hit";
            await this.#requireCapacity(spec,signal);
            const stage = await mkdtemp(join(this.#root, "flare-asset-stage-"));
            try {
                signal?.throwIfAborted();
                const staged = join(stage, "content");
                await writeFile(staged, bytes, { flag: "wx", mode: 0o600 });
                signal?.throwIfAborted();
                // Commit point: after starting the exclusive link, finish publication/cleanup even if cancelled.
                try { await link(staged, this.#path(spec)); }
                catch (error) {
                    if (!isExists(error)) throw error;
                    if (!(await this.#read(spec))) throw new Error("cache entry disappeared");
                    return "hit";
                }
                return "stored";
            } finally { await rm(stage, { recursive: true, force: true }); }
        });
    }
}

/** Shared exact-length local read; consumers receive only a new bounded chunk at a time. */
async function readLocalChunks(spec:AssetSpec,trustedSourcePath:string,
    receive:(offset:number,chunk:Buffer)=>void,signal?:AbortSignal):Promise<void> {
    const handle = await open(trustedSourcePath, "r");
    try {
        signal?.throwIfAborted();
        const info = await handle.stat();
        signal?.throwIfAborted();
        if (!info.isFile() || info.size !== spec.length) throw new Error("asset source type or length rejected");
        for (let offset = 0; offset < spec.length; offset += CHUNK_BYTES) {
            signal?.throwIfAborted();
            const chunk = Buffer.alloc(Math.min(CHUNK_BYTES, spec.length - offset));
            let used = 0;
            while (used < chunk.length) {
                const { bytesRead } = await handle.read(chunk, used, chunk.length - used, offset + used);
                signal?.throwIfAborted();
                if (bytesRead === 0) throw new Error("asset source interrupted");
                used += bytesRead;
            }
            receive(offset,chunk);
            signal?.throwIfAborted();
        }
        if ((await handle.stat()).size !== spec.length) throw new Error("asset source length changed");
    } finally { await handle.close(); }
    signal?.throwIfAborted();
}

/** Capture a verified, bounded original local source for the optional framed fixture path. */
export async function readVerifiedLocalSource(catalog:AssetCatalog,id:string,trustedSourcePath:string,signal?:AbortSignal):Promise<VerifiedAsset> {
    signal?.throwIfAborted();
    const spec=catalog.spec(id);
    await regular(trustedSourcePath,spec.length);
    signal?.throwIfAborted();
    const bytes=Buffer.alloc(spec.length);
    await readLocalChunks(spec,trustedSourcePath,(offset,chunk)=>{chunk.copy(bytes,offset);},signal);
    return new VerifiedAsset(spec,bytes);
}

/** Sequential asynchronous source reads use the same bounded receiver, no executable paths from data. */
export async function loadLocalAsset(catalog: AssetCatalog, cache: LocalAssetCache, receiver: AssetReceiver, id: string, trustedSourcePath: string, signal?: AbortSignal): Promise<{ source: "cache" | "local"; bytes: Buffer }> {
    signal?.throwIfAborted();
    const spec = catalog.spec(id);
    const cached = await cache.prepare(id, signal);
    signal?.throwIfAborted();
    if (cached) { verifyBytes(spec, cached); return { source: "cache", bytes: cached }; }
    await regular(trustedSourcePath, spec.length);
    signal?.throwIfAborted();
    const ticket = receiver.begin(id);
    try {
        await readLocalChunks(spec,trustedSourcePath,(offset,chunk)=>receiver.receive(ticket,offset,chunk),signal);
        signal?.throwIfAborted();
        const verified = receiver.finish(ticket);
        const bytes = verified.bytes();
        verifyBytes(spec, bytes);
        await cache.put(id, verified, signal);
        // A verified cache entry may have committed; stale callers must still not receive it.
        signal?.throwIfAborted();
        return { source: "local", bytes };
    } catch (error) { receiver.cancel(ticket); throw error; }
}
