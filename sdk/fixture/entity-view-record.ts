/** Original local full-view record ingress. No socket, stream listener or background loop. */
import type { LocalEntityAssets } from "./entity-assets.ts";
import { isLocalFullViewLength, MAX_LOCAL_FULL_VIEW_BYTES, offerLocalFullView } from "./entity-view-frame.ts";
import { saturatingAdd } from "./asset-metrics.ts";

export const LOCAL_VIEW_RECORD_PREFIX_BYTES=4;
export const MAX_LOCAL_VIEW_RECORD_BYTES=LOCAL_VIEW_RECORD_PREFIX_BYTES+MAX_LOCAL_FULL_VIEW_BYTES;

/** Trusted fixture framing; semantic acceptance remains the receiver's job. */
export function encodeLocalFullViewRecord(frame:Uint8Array):Buffer {
    if(!(frame instanceof Uint8Array)||!isLocalFullViewLength(frame.byteLength)) throw new Error("local view record length rejected");
    const record=Buffer.alloc(LOCAL_VIEW_RECORD_PREFIX_BYTES+frame.byteLength);
    record.writeUInt32LE(frame.byteLength,0);record.set(frame,LOCAL_VIEW_RECORD_PREFIX_BYTES);
    return record;
}

export interface LocalViewRecordProgress {
    readonly consumed:number;
    readonly outcome:"queued"|"replaced"|null;
}

/** One trusted local producer and epoch; at most one partial record and one pending view in its owner. */
export class LocalFullViewRecordIngress {
    #owner:LocalEntityAssets;
    #epoch:bigint;
    #prefix=Buffer.alloc(LOCAL_VIEW_RECORD_PREFIX_BYTES);
    #prefixUsed=0;
    #payload:Buffer|null=null;
    #payloadUsed=0;
    #closed=false;
    #accepted=0;
    #coalesced=0;
    constructor(owner:LocalEntityAssets,epoch:bigint) {
        if(typeof epoch!=="bigint"||epoch<1n||epoch>(1n<<64n)-1n) throw new Error("local view record epoch rejected");
        this.#owner=owner;this.#epoch=epoch;
    }

    /** Consume at most one record; any trailing records remain with the caller. */
    push(chunk:Uint8Array):LocalViewRecordProgress {
        if(this.#closed) throw new Error("local view record ingress closed");
        if(!(chunk instanceof Uint8Array)) {this.close();throw new Error("local view record chunk rejected");}
        let consumed=0;
        if(!this.#payload) {
            const take=Math.min(LOCAL_VIEW_RECORD_PREFIX_BYTES-this.#prefixUsed,chunk.byteLength);
            this.#prefix.set(chunk.subarray(0,take),this.#prefixUsed);
            this.#prefixUsed+=take;consumed+=take;
            if(this.#prefixUsed<LOCAL_VIEW_RECORD_PREFIX_BYTES) return {consumed,outcome:null};
            const length=this.#prefix.readUInt32LE(0);
            if(!isLocalFullViewLength(length)) {this.close();throw new Error("local view record length rejected");}
            this.#payload=Buffer.alloc(length); // allocate only after exact bounded shape validation
        }
        const take=Math.min(this.#payload.length-this.#payloadUsed,chunk.byteLength-consumed);
        this.#payload.set(chunk.subarray(consumed,consumed+take),this.#payloadUsed);
        this.#payloadUsed+=take;consumed+=take;
        if(this.#payloadUsed<this.#payload.length) return {consumed,outcome:null};
        const frame=this.#payload;
        this.#clearPartial();
        try {
            const outcome=offerLocalFullView(this.#owner,frame,this.#epoch);
            this.#accepted=saturatingAdd(this.#accepted,1);
            if(outcome==="replaced") this.#coalesced=saturatingAdd(this.#coalesced,1);
            return {consumed,outcome};
        } catch(error) {
            this.close(); // a malformed/stale complete record terminates this ingress; prior valid owner state survives
            throw error;
        }
    }

    #clearPartial():void {this.#prefixUsed=0;this.#payload=null;this.#payloadUsed=0;}

    /** EOF is terminal, and partial prefix/payload is an error; never closes the separate resource owner. */
    finish():void {
        if(this.#closed) throw new Error("local view record ingress closed");
        const partial=this.#prefixUsed!==0||this.#payload!==null;
        this.close();
        if(partial) throw new Error("local view record truncated");
    }
    close():void {this.#closed=true;this.#clearPartial();}
    stats() {return Object.freeze({closed:this.#closed,bufferedBytes:this.#prefixUsed+this.#payloadUsed,
        payloadReservedBytes:this.#payload?.length??0,accepted:this.#accepted,coalesced:this.#coalesced});}
}
