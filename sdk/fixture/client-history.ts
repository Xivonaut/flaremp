/** Bounded aggregate history of one pair of owned synthetic local report sources. */
import type { LocalAssetVisibility } from "./asset-visibility.ts";
import type { LocalVoiceRouter } from "./voice-routing.ts";
import { captureLocalClientReport,type LocalClientReport } from "./client-readout.ts";

export const LOCAL_CLIENT_HISTORY_LIMIT=32;
export interface LocalClientHistorySample {
    readonly sequence:number;readonly elapsedMs:number;readonly report:LocalClientReport;
}
function delta(a:number,b:number):number|null {return b===Number.MAX_SAFE_INTEGER||b<a?null:b-a;}

/** Owner-bound explicit sampling; no timer, arbitrary report import, network or persistence. */
export class LocalClientReportHistory {
    #resources:LocalAssetVisibility;
    #voice:LocalVoiceRouter;
    #ring:Array<LocalClientHistorySample|undefined>;
    #next=0;#length=0;#sequence=0;#lastMs=-1;
    constructor(resources:LocalAssetVisibility,voice:LocalVoiceRouter,capacity=LOCAL_CLIENT_HISTORY_LIMIT) {
        if(!Number.isSafeInteger(capacity)||capacity<1||capacity>LOCAL_CLIENT_HISTORY_LIMIT) throw new Error("local client history capacity rejected");
        this.#resources=resources;this.#voice=voice;this.#ring=new Array(capacity);
    }
    sample(elapsedMs:number):LocalClientHistorySample {
        if(!Number.isFinite(elapsedMs)||elapsedMs<0||elapsedMs>Number.MAX_SAFE_INTEGER||elapsedMs<=this.#lastMs) throw new Error("local client history time rejected");
        if(this.#sequence===Number.MAX_SAFE_INTEGER) throw new Error("local client history sequence exhausted");
        const sample=Object.freeze({sequence:this.#sequence+1,elapsedMs,report:captureLocalClientReport(this.#resources,this.#voice)});
        this.#sequence++;this.#lastMs=elapsedMs;this.#ring[this.#next]=sample;
        this.#next=(this.#next+1)%this.#ring.length;this.#length=Math.min(this.#length+1,this.#ring.length);
        return sample;
    }
    samples():readonly LocalClientHistorySample[] {
        const first=(this.#next-this.#length+this.#ring.length)%this.#ring.length;
        return Object.freeze(Array.from({length:this.#length},(_,i)=>this.#ring[(first+i)%this.#ring.length]!));
    }
    summary() {
        const samples=this.samples(),first=samples[0],last=samples[samples.length-1];
        const a=first?.report,b=last?.report,va=a?.voice.batch?.lifetime,vb=b?.voice.batch?.lifetime;
        const range=a&&b&&first!==last?Object.freeze({elapsedMs:last.elapsedMs-first.elapsedMs,
            resourceJobs:delta(a.resources.jobs.admitted,b.resources.jobs.admitted),
            resourceDeliveredBytes:delta(a.resources.jobs.deliveredBytes,b.resources.jobs.deliveredBytes),
            resourceEncodedBytes:a.resources.jobs.frames&&b.resources.jobs.frames?delta(a.resources.jobs.frames.encodedBytes,b.resources.jobs.frames.encodedBytes):null,
            voiceBatches:va&&vb?delta(va.batches,vb.batches):null,
            voiceAdmitted:va&&vb?delta(va.admitted,vb.admitted):null,
            voiceBudgetDenied:va&&vb?delta(va.budgetDenied,vb.budgetDenied):null,
            voiceAccountedBytes:va&&vb?delta(va.accountedBytes,vb.accountedBytes):null,
        }):null;
        return Object.freeze({retained:this.#length,dropped:this.#sequence-this.#length,firstSequence:first?.sequence??null,lastSequence:last?.sequence??null,range});
    }
    encode():string {return JSON.stringify({schemaVersion:1,scope:"local-synthetic",summary:this.summary(),samples:this.samples()});}
}
