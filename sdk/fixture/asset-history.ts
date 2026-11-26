/** Explicit bounded aggregate history of one owned local synthetic resource inspector. */
import type { LocalAssetVisibility } from "./asset-visibility.ts";
import { captureResourceReport,type ResourceReport } from "./asset-readout.ts";

export const RESOURCE_HISTORY_LIMIT=64;
export interface ResourceHistorySample {
    readonly sequence:number;
    readonly elapsedMs:number;
    readonly report:ResourceReport;
}

/** No timer, file, remote source or arbitrary report import; caller samples one live local owner. */
export class ResourceReportHistory {
    #owner:LocalAssetVisibility;
    #ring:Array<ResourceHistorySample|undefined>;
    #next=0;
    #length=0;
    #sequence=0;
    #lastMs=-1;
    constructor(owner:LocalAssetVisibility,capacity=RESOURCE_HISTORY_LIMIT) {
        if(!Number.isSafeInteger(capacity)||capacity<1||capacity>RESOURCE_HISTORY_LIMIT) throw new Error("resource history capacity rejected");
        this.#owner=owner;
        this.#ring=new Array(capacity);
    }
    sample(elapsedMs:number):ResourceHistorySample {
        if(!Number.isFinite(elapsedMs)||elapsedMs<0||elapsedMs<=this.#lastMs) throw new Error("resource history time rejected");
        if(this.#sequence===Number.MAX_SAFE_INTEGER) throw new Error("resource history sequence exhausted");
        const sample=Object.freeze({sequence:this.#sequence+1,elapsedMs,report:captureResourceReport(this.#owner)});
        this.#sequence++;
        this.#lastMs=elapsedMs;
        this.#ring[this.#next]=sample;
        this.#next=(this.#next+1)%this.#ring.length;
        this.#length=Math.min(this.#length+1,this.#ring.length);
        return sample;
    }
    samples():readonly ResourceHistorySample[] {
        const first=(this.#next-this.#length+this.#ring.length)%this.#ring.length;
        return Object.freeze(Array.from({length:this.#length},(_,i)=>this.#ring[(first+i)%this.#ring.length]!));
    }
    /** Deltas are only between retained endpoints; saturated counters become unavailable. */
    summary() {
        const samples=this.samples(),first=samples[0],last=samples[samples.length-1];
        const delta=(a:number,b:number)=>b===Number.MAX_SAFE_INTEGER||b<a?null:b-a;
        const range=first&&last&&first!==last?{
            elapsedMs:last.elapsedMs-first.elapsedMs,
            admitted:delta(first.report.jobs.admitted,last.report.jobs.admitted),
            cacheHits:delta(first.report.jobs.cacheHits,last.report.jobs.cacheHits),
            localLoads:delta(first.report.jobs.localLoads,last.report.jobs.localLoads),
            failed:delta(first.report.jobs.failed,last.report.jobs.failed),
            cacheCapacityDenied:delta(first.report.jobs.cacheCapacityDenied,last.report.jobs.cacheCapacityDenied),
            cancelledQueued:delta(first.report.jobs.cancelledQueued,last.report.jobs.cancelledQueued),
            cancelledActive:delta(first.report.jobs.cancelledActive,last.report.jobs.cancelledActive),
            backpressure:delta(first.report.jobs.backpressure,last.report.jobs.backpressure),
            deliveredBytes:delta(first.report.jobs.deliveredBytes,last.report.jobs.deliveredBytes),
            encodedBytes:first.report.jobs.frames&&last.report.jobs.frames?
                delta(first.report.jobs.frames.encodedBytes,last.report.jobs.frames.encodedBytes):null,
        }:null;
        return Object.freeze({retained:this.#length,dropped:this.#sequence-this.#length,
            firstSequence:first?.sequence??null,lastSequence:last?.sequence??null,range:range?Object.freeze(range):null});
    }
    /** Fixed version / local scope, at most 64 immutable reports. */
    encode():string {
        return JSON.stringify({schemaVersion:1,scope:"local-synthetic",summary:this.summary(),samples:this.samples()});
    }
}
