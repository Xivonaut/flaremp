/** Local data-only cache/receiver owner. No network listener or external admission. */
import { AssetCatalog, LocalAssetCache, type TransferTicket } from "./assets.ts";
import { LocalFramedAssetReceiver } from "./asset-frame.ts";

export type CacheTransferOpen =
    | { readonly kind:"cache"; readonly bytes:Buffer }
    | { readonly kind:"transfer"; readonly ticket:TransferTicket };
export type CacheTransferPhase = "idle" | "checking" | "receiving" | "publishing";

/** One explicit local transfer at a time; serialized through cache verification/publication. */
export class LocalFramedAssetCache {
    #cache:LocalAssetCache;
    #receiver:LocalFramedAssetReceiver;
    #phase:CacheTransferPhase="idle";
    #ticket:TransferTicket|undefined;
    constructor(root:string,catalog:AssetCatalog,epoch:number) {
        this.#cache=new LocalAssetCache(root,catalog);
        this.#receiver=new LocalFramedAssetReceiver(catalog,epoch,1);
    }
    get epoch():number {return this.#receiver.epoch;}
    stats():{phase:CacheTransferPhase; active:number; reservedBytes:number} {
        return {phase:this.#phase,...this.#receiver.stats()};
    }
    #require(ticket:TransferTicket):void {
        if(this.#phase!=="receiving" || this.#ticket!==ticket) throw new Error("unknown or stale cache transfer");
    }
    #reset():void {
        this.#ticket=undefined;
        this.#phase="idle";
    }
    async open(id:string,signal?:AbortSignal):Promise<CacheTransferOpen> {
        if(this.#phase!=="idle") throw new Error("framed asset cache busy");
        signal?.throwIfAborted();
        this.#phase="checking";
        try {
            const bytes=await this.#cache.read(id,signal);
            signal?.throwIfAborted();
            if(bytes) {this.#reset();return {kind:"cache",bytes};}
            const ticket=this.#receiver.begin(id);
            this.#ticket=ticket;
            this.#phase="receiving";
            return {kind:"transfer",ticket};
        } catch(error) {this.#reset();throw error;}
    }
    missingOffsets(ticket:TransferTicket):readonly number[] {
        this.#require(ticket);
        return this.#receiver.missingOffsets(ticket);
    }
    receive(ticket:TransferTicket,encoded:Uint8Array):"accepted"|"duplicate" {
        this.#require(ticket);
        try {return this.#receiver.receive(ticket,encoded);}
        catch(error) {
            // Conflicting duplicates discard the reservation. Ordinary malformed frames do not.
            if(this.#receiver.stats().active===0) this.#reset();
            throw error;
        }
    }
    cancel(ticket:TransferTicket):boolean {
        if(this.#phase!=="receiving" || this.#ticket!==ticket) return false;
        const cancelled=this.#receiver.cancel(ticket);
        this.#reset();
        return cancelled;
    }
    async finish(ticket:TransferTicket,signal?:AbortSignal):Promise<{status:"stored"|"hit";bytes:Buffer}> {
        this.#require(ticket);
        if(signal?.aborted) {this.cancel(ticket);signal.throwIfAborted();}
        // Explicitly incomplete finish retains the current reservation for later chunks.
        if(this.#receiver.missingOffsets(ticket).length!==0) throw new Error("asset transfer incomplete");
        this.#phase="publishing";
        try {
            const verified=this.#receiver.finish(ticket);
            const status=await this.#cache.put(ticket.id,verified,signal);
            signal?.throwIfAborted();
            return {status,bytes:verified.bytes()};
        } finally {
            // Release on integrity, cancellation or I/O failure as well as success.
            this.#receiver.cancel(ticket);
            this.#reset();
        }
    }
}
