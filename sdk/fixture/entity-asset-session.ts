/** Trusted local synthetic presentation lifecycle; no network or game interface. */
import type { Readable } from "node:stream";
import { AssetCatalog, MAX_ASSETS, MAX_CATALOG_BYTES, MAX_TRANSFER_BYTES } from "./assets.ts";
import { MAX_ASSET_DEMANDS } from "./asset-demand.ts";
import { MAX_VISIBILITY_STARTS } from "./asset-visibility.ts";
import { LocalEntityAssets, type EntityAssetBindings } from "./entity-assets.ts";
import { readLocalFullViewStream, type LocalViewStreamPolicy } from "./entity-view-stream.ts";
import { AssetTimingWindow, saturatingAdd } from "./asset-metrics.ts";

type SessionState="disconnected"|"connected"|"faulted"|"draining";
type ReadReport=Awaited<ReturnType<typeof readLocalFullViewStream>>;
export interface LocalPresentationPolicy {
    readonly backend?:"direct"|"framed";
    readonly maxSelected?:number;
    readonly maxStarts?:number;
    readonly maxResidentBytes?:number;
    readonly maxKnownCacheBytes?:number;
}
function normalizePolicy(policy:LocalPresentationPolicy) {
    const {backend="direct",maxSelected=MAX_ASSET_DEMANDS,maxStarts=MAX_VISIBILITY_STARTS,
        maxResidentBytes=MAX_TRANSFER_BYTES,maxKnownCacheBytes}=policy;
    const inRange=(value:number,min:number,max:number)=>Number.isSafeInteger(value)&&value>=min&&value<=max;
    if((backend!=="direct"&&backend!=="framed")||!inRange(maxSelected,1,MAX_ASSET_DEMANDS)||
        !inRange(maxStarts,1,MAX_VISIBILITY_STARTS)||!inRange(maxResidentBytes,1,MAX_TRANSFER_BYTES)||
        (maxKnownCacheBytes!==undefined&&!inRange(maxKnownCacheBytes,0,MAX_CATALOG_BYTES))) throw new Error("local presentation policy rejected");
    return Object.freeze({backend,maxSelected,maxStarts,maxResidentBytes,maxKnownCacheBytes});
}
export interface LocalEntityAssetConnection {
    readonly epoch:bigint;
    ingest(source:Readable,policy?:LocalViewStreamPolicy):Promise<ReadReport>;
    applyLatest():ReturnType<LocalEntityAssets["applyLatest"]>;
    step():ReturnType<LocalEntityAssets["step"]>;
    state(id:bigint):ReturnType<LocalEntityAssets["state"]>;
    read(id:bigint):Buffer;
    rearmFailed(tick:bigint,ids:readonly bigint[]):number;
    disconnect():Promise<void>;
}

/** One locally trusted connection at a time; disconnect drains before a higher epoch opens. */
export class LocalEntityAssetSession {
    #root:string;
    #catalog:AssetCatalog;
    #sources:ReadonlyMap<string,string>;
    #bindings:EntityAssetBindings;
    #policy:ReturnType<typeof normalizePolicy>;
    #owner:LocalEntityAssets|null=null;
    #connection:symbol|null=null;
    #epoch=0n;
    #state:SessionState="disconnected";
    #reader:Promise<ReadReport>|null=null;
    #cancel:AbortController|null=null;
    #drain:Promise<void>|null=null;
    #totals={connections:0,drained:0,readCompleted:0,readFailed:0,readFailedWhileDraining:0,
        acceptedRecords:0,acceptedBytes:0,discardedPending:0,physicalJobs:0,cacheHits:0,failedJobs:0,cancelledJobs:0,deliveredBytes:0};
    #readTime=new AssetTimingWindow();
    #drainTime=new AssetTimingWindow();

    constructor(root:string,catalog:AssetCatalog,sources:ReadonlyMap<string,string>,bindings:EntityAssetBindings,policy:LocalPresentationPolicy={}) {
        if(sources.size>MAX_ASSETS) throw new Error("local presentation source limit rejected");
        this.#policy=normalizePolicy(policy);
        this.#root=root;this.#catalog=catalog;this.#sources=new Map(sources);this.#bindings=Object.freeze({...bindings});
    }

    connect(own:bigint,epoch:bigint):LocalEntityAssetConnection {
        if(this.#state!=="disconnected") throw new Error("local presentation must drain before connect");
        if(typeof epoch!=="bigint"||epoch<=this.#epoch) throw new Error("local presentation epoch rejected");
        const p=this.#policy;
        if(p.backend==="framed"&&epoch>0xffff_ffffn) throw new Error("local presentation framed epoch exhausted");
        const owner=new LocalEntityAssets(this.#root,this.#catalog,this.#sources,this.#bindings,own,epoch,
            p.maxSelected,p.maxStarts,p.maxResidentBytes,p.backend==="framed"?Number(epoch):undefined,p.maxKnownCacheBytes);
        const connection=Symbol("local presentation connection");
        this.#owner=owner;this.#connection=connection;this.#epoch=epoch;this.#state="connected";
        this.#totals.connections=saturatingAdd(this.#totals.connections,1);
        // Bind every consumer operation to this exact owner, never to the latest epoch.
        return Object.freeze({epoch,
            ingest:(source:Readable,policy?:LocalViewStreamPolicy)=>this.#ingest(connection,source,policy),
            applyLatest:()=>this.#idleOwner(connection).applyLatest(),
            step:()=>this.#idleOwner(connection).step(),
            state:(id:bigint)=>this.#idleOwner(connection).state(id),
            read:(id:bigint)=>this.#idleOwner(connection).read(id),
            rearmFailed:(tick:bigint,ids:readonly bigint[])=>this.#idleOwner(connection).rearmFailed(tick,ids),
            disconnect:()=>{
                // A late disconnect from an obsolete connection cannot close its replacement.
                if(this.#connection!==connection) return Promise.resolve();
                return this.disconnect();
            },
        });
    }

    #idleOwner(expected:symbol):LocalEntityAssets {
        if(this.#connection!==expected) throw new Error("local presentation obsolete connection");
        if(this.#state!=="connected"||!this.#owner) throw new Error("local presentation not connected");
        if(this.#reader) throw new Error("local presentation reader active");
        return this.#owner;
    }

    /** One finite read at a time. Any failed batch fences the connection until explicit disconnect. */
    async #ingest(expected:symbol,source:Readable,policy:LocalViewStreamPolicy={}):Promise<ReadReport> {
        const owner=this.#idleOwner(expected);
        const cancel=new AbortController();
        const signal=policy.signal?AbortSignal.any([policy.signal,cancel.signal]):cancel.signal;
        this.#cancel=cancel;
        const started=performance.now();
        const task=readLocalFullViewStream(source,owner,this.#epoch,{...policy,signal}).then(report=>{
            if(report.records===0) throw new Error("local presentation empty batch");
            return report;
        });
        this.#reader=task;
        try {
            const report=await task;
            this.#totals.readCompleted=saturatingAdd(this.#totals.readCompleted,1);
            this.#totals.acceptedRecords=saturatingAdd(this.#totals.acceptedRecords,report.records);
            this.#totals.acceptedBytes=saturatingAdd(this.#totals.acceptedBytes,report.bytes);
            return report;
        }
        catch(error) {
            if(this.#state==="connected") {
                this.#state="faulted";this.#totals.readFailed=saturatingAdd(this.#totals.readFailed,1);
            } else this.#totals.readFailedWhileDraining=saturatingAdd(this.#totals.readFailedWhileDraining,1);
            throw error;
        }
        finally {this.#readTime.record(performance.now()-started);this.#reader=null;this.#cancel=null;}
    }

    stats() {return Object.freeze({state:this.#state,epoch:this.#epoch,reading:this.#reader!==null,owner:this.#owner?.stats()??null});}
    /** Aggregate local diagnostics only; no retained owner, epoch, identities, errors or payloads. */
    lifecycleReport() {
        return Object.freeze({schemaVersion:1 as const,scope:"local-synthetic" as const,state:this.#state,reading:this.#reader!==null,
            totals:Object.freeze({...this.#totals}),readTime:this.#readTime.summary(),drainTime:this.#drainTime.summary()});
    }

    /** Reject new work immediately, abort/destroy any acquired source, then drain old asset work. */
    disconnect():Promise<void> {
        if(this.#drain) return this.#drain;
        if(!this.#owner) return Promise.resolve();
        const owner=this.#owner,reader=this.#reader;
        this.#state="draining";
        const started=performance.now();
        this.#cancel?.abort(new Error("local presentation disconnected"));
        this.#drain=(async()=>{
            await reader?.catch(()=>{});
            await owner.close();
            const final=owner.stats(),jobs=final.report.jobs;
            this.#totals.drained=saturatingAdd(this.#totals.drained,1);
            this.#totals.discardedPending=saturatingAdd(this.#totals.discardedPending,final.mailbox.discarded);
            this.#totals.physicalJobs=saturatingAdd(this.#totals.physicalJobs,jobs.admitted);
            this.#totals.cacheHits=saturatingAdd(this.#totals.cacheHits,jobs.cacheHits);
            this.#totals.failedJobs=saturatingAdd(this.#totals.failedJobs,jobs.failed);
            this.#totals.cancelledJobs=saturatingAdd(this.#totals.cancelledJobs,saturatingAdd(jobs.cancelledActive,jobs.cancelledQueued));
            this.#totals.deliveredBytes=saturatingAdd(this.#totals.deliveredBytes,jobs.deliveredBytes);
            this.#drainTime.record(performance.now()-started);
            this.#owner=null;this.#connection=null;this.#state="disconnected";this.#drain=null;
        })();
        return this.#drain;
    }
}
