/** Synthetic local presentation residency; no native entity, renderer or world access. */
import { AssetCatalog, MAX_TRANSFER_BYTES, VerifiedAsset, AssetBackpressureError } from "./assets.ts";
import { LocalAssetDemand, MAX_ASSET_DEMANDS, type AssetDemandTicket } from "./asset-demand.ts";

export interface ResidentTicket { readonly slot: number; readonly id: string; readonly generation: number }
export interface ResidentRequest { readonly ticket: ResidentTicket; readonly ready: Promise<ResidentTicket> }
interface Content {
    readonly length: number;
    refs: number;
    verified?: VerifiedAsset;
}
interface Slot {
    readonly ticket: ResidentTicket;
    readonly digest: string;
    readonly content: Content;
    pending?: AssetDemandTicket;
    ready: boolean;
}

/** Reserve unique content through pending and ready slots, sharing immutable verified backing bytes. */
export class LocalAssetScene {
    #catalog: AssetCatalog;
    #demand: LocalAssetDemand;
    #slots = new Map<number,Slot>();
    #content = new Map<string,Content>();
    #generation = 0;
    #reserved = 0;
    #closed = false;
    #maxSlots: number;
    #maxBytes: number;

    constructor(root: string, catalog: AssetCatalog, sources: ReadonlyMap<string,string>,
        maxSlots = MAX_ASSET_DEMANDS, maxBytes = MAX_TRANSFER_BYTES, framingEpoch?:number,maxKnownCacheBytes?:number) {
        if (!Number.isSafeInteger(maxSlots) || maxSlots < 1 || maxSlots > MAX_ASSET_DEMANDS ||
            !Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_TRANSFER_BYTES) throw new Error("asset scene policy rejected");
        this.#catalog = catalog;
        this.#demand = new LocalAssetDemand(root,catalog,sources,MAX_ASSET_DEMANDS,MAX_TRANSFER_BYTES,framingEpoch,maxKnownCacheBytes);
        this.#maxSlots = maxSlots;
        this.#maxBytes = maxBytes;
    }

    stats(): { pending: number; resident: number; uniqueContents: number; reservedBytes: number; residentBytes: number; closed: boolean } {
        let resident = 0, residentBytes = 0;
        for (const slot of this.#slots.values()) if (slot.ready) resident++;
        for (const content of this.#content.values()) if (content.verified) residentBytes += content.length;
        return { pending:this.#slots.size-resident, resident, uniqueContents:this.#content.size,
            reservedBytes:this.#reserved, residentBytes, closed:this.#closed };
    }
    diagnostics():ReturnType<LocalAssetDemand["diagnostics"]> {return this.#demand.diagnostics();}
    settlePhysical():Promise<void> {return this.#demand.settlePhysical();}

    request(slot: number, id: string): ResidentRequest {
        if (this.#closed) throw new Error("asset scene closed");
        if (!Number.isSafeInteger(slot) || slot < 1 || slot > 0xffff_ffff) throw new Error("presentation slot rejected");
        const spec = this.#catalog.spec(id);
        if (this.#slots.has(slot)) throw new Error("presentation slot occupied");
        const old = this.#content.get(spec.sha256);
        if (this.#slots.size >= this.#maxSlots || this.#reserved + (old ? 0 : spec.length) > this.#maxBytes) {
            throw new AssetBackpressureError("asset scene backpressure");
        }
        if (this.#generation === Number.MAX_SAFE_INTEGER) throw new Error("asset scene generation exhausted");
        // Admission may fail in the lower queue; do not change scene state until it succeeds.
        const demand = old?.verified ? undefined : this.#demand.request(slot,id);
        const content: Content = old ?? {length:spec.length,refs:0};
        if (!old) {
            this.#content.set(spec.sha256,content);
            this.#reserved += spec.length;
        }
        content.refs++;
        const ticket = Object.freeze({slot,id,generation:++this.#generation});
        const record: Slot = {ticket,digest:spec.sha256,content,pending:demand?.ticket,ready:!demand};
        this.#slots.set(slot,record);
        const ready = demand ? demand.result.then(result=>{
            if (this.#slots.get(slot) !== record) throw new DOMException("Asset scene slot retired","AbortError");
            if (!content.verified) content.verified = new VerifiedAsset(spec,result.bytes);
            record.pending = undefined;
            record.ready = true;
            return ticket;
        }).catch(error=>{
            if (this.#slots.get(slot) === record) this.#drop(record);
            throw error;
        }) : Promise.resolve(ticket);
        return Object.freeze({ticket,ready});
    }

    /** Only the current ready slot's exact ticket can read a defensive copy. */
    read(ticket: ResidentTicket): Buffer {
        const record = this.#slots.get(ticket.slot);
        if (!record || record.ticket !== ticket || !record.ready || !record.content.verified) throw new Error("asset scene ticket not resident");
        return record.content.verified.bytes();
    }

    release(ticket: ResidentTicket): boolean {
        const record = this.#slots.get(ticket.slot);
        if (!record || record.ticket !== ticket) return false;
        if (record.pending) this.#demand.cancel(record.pending);
        this.#drop(record);
        return true;
    }

    async close(): Promise<void> {
        this.#closed = true;
        for (const record of [...this.#slots.values()]) this.release(record.ticket);
        await this.#demand.close();
    }

    #drop(record: Slot): void {
        this.#slots.delete(record.ticket.slot);
        record.content.refs--;
        if (record.content.refs === 0) {
            this.#content.delete(record.digest);
            this.#reserved -= record.content.length;
            // Drop the backing copy even if a cancelled completion temporarily retains the record.
            record.content.verified = undefined;
        }
    }
}
