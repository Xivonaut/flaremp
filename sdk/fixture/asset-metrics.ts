/** Bounded local diagnostic primitives; wall-clock milliseconds, not CPU or wire measurements. */
export const ASSET_TIMING_WINDOW=128;
export function saturatingAdd(value:number,increment:number):number {
    return Math.min(Number.MAX_SAFE_INTEGER,value+increment);
}
export interface TimingSummary {
    readonly samples:number;
    readonly p50Ms:number|null;
    readonly p95Ms:number|null;
    readonly p99Ms:number|null;
    readonly maxMs:number|null;
}
export class AssetTimingWindow {
    #samples=new Float64Array(ASSET_TIMING_WINDOW);
    #next=0;
    #length=0;
    record(ms:number):void {
        if(!Number.isFinite(ms)||ms<0) throw new Error("asset timing sample rejected");
        this.#samples[this.#next]=ms;
        this.#next=(this.#next+1)%ASSET_TIMING_WINDOW;
        this.#length=Math.min(ASSET_TIMING_WINDOW,this.#length+1);
    }
    summary():TimingSummary {
        const values=Array.from(this.#samples.subarray(0,this.#length)).sort((a,b)=>a-b);
        const percentile=(p:number)=>values.length?values[Math.ceil(values.length*p)-1]:null;
        return Object.freeze({samples:values.length,p50Ms:percentile(.5),p95Ms:percentile(.95),p99Ms:percentile(.99),maxMs:percentile(1)});
    }
}
