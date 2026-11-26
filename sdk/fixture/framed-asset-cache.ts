/** Local data-only cache/receiver owner. No network listener or external admission. */
import { setImmediate } from "node:timers/promises";
import { AssetCatalog, LocalAssetCache, readVerifiedLocalSource, VerifiedAsset, CHUNK_BYTES, MAX_ASSET_BYTES, type TransferTicket } from "./assets.ts";
import { LocalFramedAssetReceiver, LocalAssetFrameSource, MAX_ASSET_FRAME_BYTES } from "./asset-frame.ts";
import { saturatingAdd } from "./asset-metrics.ts";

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
    #acceptedFrames=0;
    #duplicateFrames=0;
    #encodedBytes=0;
    constructor(root:string,catalog:AssetCatalog,epoch:number,maxKnownCacheBytes?:number) {
        this.#cache=new LocalAssetCache(root,catalog,maxKnownCacheBytes);
        this.#receiver=new LocalFramedAssetReceiver(catalog,epoch,1);
    }
    get epoch():number {return this.#receiver.epoch;}
    stats():{phase:CacheTransferPhase; active:number; reservedBytes:number} {
        return {phase:this.#phase,...this.#receiver.stats()};
    }
    diagnostics():Readonly<{acceptedFrames:number;duplicateFrames:number;encodedBytes:number}> {
        return Object.freeze({acceptedFrames:this.#acceptedFrames,duplicateFrames:this.#duplicateFrames,encodedBytes:this.#encodedBytes});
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
            const bytes=await this.#cache.prepare(id,signal);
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
        try {
            const result=this.#receiver.receive(ticket,encoded);
            if(result==="accepted") this.#acceptedFrames=saturatingAdd(this.#acceptedFrames,1);
            else this.#duplicateFrames=saturatingAdd(this.#duplicateFrames,1);
            this.#encodedBytes=saturatingAdd(this.#encodedBytes,encoded.byteLength);
            return result;
        }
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

/** Optional asynchronous original local transfer path. Explicit bounded batches, no socket or retry loop. */
export async function loadLocalFramedAsset(catalog:AssetCatalog,owner:LocalFramedAssetCache,id:string,
    trustedSourcePath:string,signal?:AbortSignal):Promise<{source:"cache"|"local";bytes:Buffer}> {
    signal?.throwIfAborted();
    const spec=catalog.spec(id);
    const opened=await owner.open(id,signal);
    if(opened.kind==="cache") {
        signal?.throwIfAborted();
        return {source:"cache",bytes:new VerifiedAsset(spec,opened.bytes).bytes()};
    }
    const ticket=opened.ticket;
    try {
        const verified=await readVerifiedLocalSource(catalog,id,trustedSourcePath,signal);
        const source=new LocalAssetFrameSource(verified,owner.epoch,ticket);
        for(let step=0;step<MAX_ASSET_BYTES/CHUNK_BYTES;step++) {
            signal?.throwIfAborted();
            const missing=owner.missingOffsets(ticket);
            if(missing.length===0) break;
            const batch=source.batch(missing,4*MAX_ASSET_FRAME_BYTES);
            if(batch.frames.length===0) throw new Error("framed asset batch made no progress");
            for(const frame of batch.frames) owner.receive(ticket,frame);
            // Yield between encoded batches without introducing an unbounded retry/timer.
            await setImmediate(undefined,{signal});
        }
        const result=await owner.finish(ticket,signal);
        signal?.throwIfAborted();
        // Check the caller's independent pin even if the owner was built from a different catalog.
        return {source:"local",bytes:new VerifiedAsset(spec,result.bytes).bytes()};
    } catch(error) {owner.cancel(ticket);throw error;}
}
