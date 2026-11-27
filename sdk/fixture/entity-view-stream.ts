/** Bounded asynchronous reader for trusted original local fixture byte streams only. */
import { addAbortSignal, Readable } from "node:stream";
import { setImmediate as yieldImmediate } from "node:timers/promises";
import type { LocalEntityAssets } from "./entity-assets.ts";
import { LocalFullViewRecordIngress, MAX_LOCAL_VIEW_RECORD_BYTES } from "./entity-view-record.ts";

export const MAX_LOCAL_VIEW_STREAM_RECORDS=300;
export const MAX_LOCAL_VIEW_STREAM_BYTES=MAX_LOCAL_VIEW_STREAM_RECORDS*MAX_LOCAL_VIEW_RECORD_BYTES;
export const MAX_LOCAL_VIEW_CHUNK_BYTES=64*1024;
export const MAX_LOCAL_VIEW_STREAM_CHUNKS=4096;
export const MAX_LOCAL_VIEW_STREAM_TIMEOUT_MS=30_000;

export interface LocalViewStreamPolicy {
    readonly maxRecords?:number;
    readonly maxBytes?:number;
    readonly maxChunks?:number;
    readonly timeoutMs?:number;
    readonly signal?:AbortSignal;
}

function bounded(value:number,min:number,max:number):boolean {
    return Number.isSafeInteger(value)&&value>=min&&value<=max;
}

/**
 * Own a fresh local binary Readable for one finite ingestion. Pull chunks, consume
 * at most one record per ingress call and yield between bounded groups. Never
 * apply a view or start assets: the separate owner controls presentation scheduling.
 */
export async function readLocalFullViewStream(source:Readable,owner:LocalEntityAssets,epoch:bigint,
    policy:LocalViewStreamPolicy={}) {
    const maxRecords=policy.maxRecords??MAX_LOCAL_VIEW_STREAM_RECORDS;
    const maxBytes=policy.maxBytes??MAX_LOCAL_VIEW_STREAM_BYTES;
    const maxChunks=policy.maxChunks??MAX_LOCAL_VIEW_STREAM_CHUNKS;
    const timeoutMs=policy.timeoutMs??10_000;
    if(!(source instanceof Readable)||source.readableObjectMode||source.destroyed||source.readableEnded||source.readableDidRead||source.readableFlowing===true||
        !bounded(maxRecords,1,MAX_LOCAL_VIEW_STREAM_RECORDS)||!bounded(maxBytes,1,MAX_LOCAL_VIEW_STREAM_BYTES)||
        !bounded(maxChunks,1,MAX_LOCAL_VIEW_STREAM_CHUNKS)||
        !bounded(timeoutMs,1,MAX_LOCAL_VIEW_STREAM_TIMEOUT_MS)) throw new Error("local view stream policy/source rejected");
    policy.signal?.throwIfAborted();
    const ingress=new LocalFullViewRecordIngress(owner,epoch);
    const deadline=new AbortController();
    const signal=policy.signal?AbortSignal.any([deadline.signal,policy.signal]):deadline.signal;
    const timer=setTimeout(()=>deadline.abort(new Error("local view stream timeout")),timeoutMs);
    let records=0,chunks=0,bytes=0,peakChunkBytes=0,peakPartialPayloadBytes=0;
    try {
        addAbortSignal(signal,source);
        for await(const chunk of source) {
            signal.throwIfAborted();
            if(!(chunk instanceof Uint8Array)||chunk.byteLength<1||chunk.byteLength>MAX_LOCAL_VIEW_CHUNK_BYTES)
                throw new Error("local view stream chunk rejected");
            if(chunks===maxChunks||bytes+chunk.byteLength>maxBytes)
                throw new Error("local view stream byte/chunk budget exceeded");
            chunks++;bytes+=chunk.byteLength;peakChunkBytes=Math.max(peakChunkBytes,chunk.byteLength);
            for(let offset=0;offset<chunk.byteLength;) {
                if(records===maxRecords) throw new Error("local view stream record budget exceeded");
                const progress=ingress.push(chunk.subarray(offset));
                if(progress.consumed<1) throw new Error("local view stream made no progress");
                offset+=progress.consumed;
                peakPartialPayloadBytes=Math.max(peakPartialPayloadBytes,ingress.stats().payloadReservedBytes);
                if(progress.outcome!==null) {
                    records++;
                    if(records%16===0) {await yieldImmediate();signal.throwIfAborted();}
                }
            }
            if(chunks%64===0) {await yieldImmediate();signal.throwIfAborted();}
        }
        signal.throwIfAborted();
        ingress.finish();
        return Object.freeze({records,coalesced:ingress.stats().coalesced,chunks,bytes,peakChunkBytes,peakPartialPayloadBytes});
    } catch(error) {
        signal.throwIfAborted();
        throw error;
    } finally {
        clearTimeout(timer);ingress.close();source.destroy();
    }
}
