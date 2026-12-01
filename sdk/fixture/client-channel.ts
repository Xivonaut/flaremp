/** One-slot typed synthetic local diagnostics channel; no worker, socket, timer or external bridge. */
import type { LocalAssetVisibility } from "./asset-visibility.ts";
import type { LocalVoiceRouter } from "./voice-routing.ts";
import { captureLocalClientReport,type LocalClientReport } from "./client-readout.ts";
import { saturatingAdd } from "./asset-metrics.ts";

const MAX_EPOCH=(1n<<64n)-1n;
export interface LocalClientUpdate {
    readonly schemaVersion:1;readonly scope:"local-synthetic";
    readonly epoch:string;readonly sequence:number;readonly elapsedMs:number;readonly report:LocalClientReport;
}
export interface LocalClientPublisher {publish(elapsedMs:number):"queued"|"replaced"}
export interface LocalClientConsumer {
    take():LocalClientUpdate|null;
    /** Recheck immediately before deferred display; false after a newer publish or disconnect. */
    isCurrent(update:LocalClientUpdate):boolean;
}
export interface LocalClientDiagnosticConnection {
    readonly epoch:string;readonly publisher:LocalClientPublisher;readonly consumer:LocalClientConsumer;
    disconnect():void;
}
interface ActiveChannel {
    readonly token:symbol;readonly epoch:string;
    sequence:number;lastMs:number;lastTaken:number;pending:LocalClientUpdate|null;
}

/** Separate owner-bound publishing and read-only consumer handles, fenced on reconnect. */
export class LocalClientDiagnosticChannel {
    #resources:LocalAssetVisibility;#voice:LocalVoiceRouter;
    #epoch=0n;#active:ActiveChannel|null=null;
    #totals={connections:0,offered:0,replaced:0,taken:0,discarded:0};
    constructor(resources:LocalAssetVisibility,voice:LocalVoiceRouter) {this.#resources=resources;this.#voice=voice;}
    connect(epoch:bigint):LocalClientDiagnosticConnection {
        if(this.#active) throw new Error("local diagnostic channel already connected");
        if(typeof epoch!=="bigint"||epoch<=this.#epoch||epoch>MAX_EPOCH) throw new Error("local diagnostic epoch rejected");
        const token=Symbol("local diagnostic connection"),epochText=epoch.toString();
        this.#epoch=epoch;this.#active={token,epoch:epochText,sequence:0,lastMs:-1,lastTaken:0,pending:null};
        this.#totals.connections=saturatingAdd(this.#totals.connections,1);
        return Object.freeze({epoch:epochText,
            publisher:Object.freeze({publish:(elapsedMs:number)=>this.#publish(token,elapsedMs)}),
            consumer:Object.freeze({take:()=>this.#take(token),isCurrent:(update:LocalClientUpdate)=>this.#isCurrent(token,update)}),
            disconnect:()=>{if(this.#active?.token===token) this.disconnect();},
        });
    }
    #current(token:symbol):ActiveChannel {
        if(!this.#active||this.#active.token!==token) throw new Error("local diagnostic obsolete connection");
        return this.#active;
    }
    #publish(token:symbol,elapsedMs:number):"queued"|"replaced" {
        const state=this.#current(token);
        if(!Number.isFinite(elapsedMs)||elapsedMs<0||elapsedMs>Number.MAX_SAFE_INTEGER||elapsedMs<=state.lastMs) throw new Error("local diagnostic time rejected");
        if(state.sequence===Number.MAX_SAFE_INTEGER) throw new Error("local diagnostic sequence exhausted");
        const update=Object.freeze({schemaVersion:1 as const,scope:"local-synthetic" as const,epoch:state.epoch,
            sequence:state.sequence+1,elapsedMs,report:captureLocalClientReport(this.#resources,this.#voice)});
        const replaced=state.pending!==null;
        state.sequence=update.sequence;state.lastMs=elapsedMs;state.pending=update;
        this.#totals.offered=saturatingAdd(this.#totals.offered,1);
        if(replaced) this.#totals.replaced=saturatingAdd(this.#totals.replaced,1);
        return replaced?"replaced":"queued";
    }
    #take(token:symbol):LocalClientUpdate|null {
        const state=this.#current(token),update=state.pending;
        if(!update) return null;
        state.pending=null;state.lastTaken=update.sequence;this.#totals.taken=saturatingAdd(this.#totals.taken,1);
        return update;
    }
    #isCurrent(token:symbol,update:LocalClientUpdate):boolean {
        const state=this.#active;
        return !!state&&state.token===token&&!!update&&update.schemaVersion===1&&update.scope==="local-synthetic"&&update.epoch===state.epoch&&
            Number.isSafeInteger(update.sequence)&&update.sequence>0&&state.lastTaken===update.sequence&&state.sequence===update.sequence;
    }
    disconnect():void {
        if(!this.#active) return;
        if(this.#active.pending) this.#totals.discarded=saturatingAdd(this.#totals.discarded,1);
        this.#active=null;
    }
    stats() {return Object.freeze({...this.#totals,connected:this.#active!==null,pending:this.#active?.pending?1:0,lastEpoch:this.#epoch.toString()});}
}
