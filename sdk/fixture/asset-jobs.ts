/** Bounded local development asset-job queue; no network or native engine access. */
import { AssetCatalog, AssetReceiver, LocalAssetCache, MAX_TRANSFER_BYTES, loadLocalAsset, AssetBackpressureError, AssetCacheCapacityError } from "./assets.ts";
import { LocalFramedAssetCache, loadLocalFramedAsset } from "./framed-asset-cache.ts";
import { AssetTimingWindow, saturatingAdd } from "./asset-metrics.ts";

export const MAX_ASSET_JOBS = 16;
export interface AssetJobTicket { readonly id: string; readonly generation: number }
export type AssetJobResult = Awaited<ReturnType<typeof loadLocalAsset>>;
export interface AssetJob { readonly ticket: AssetJobTicket; readonly result: Promise<AssetJobResult> }
type AssetJobCounts = Record<"admitted"|"backpressure"|"cacheHits"|"localLoads"|"failed"|"cacheCapacityDenied"|"cancelledQueued"|"cancelledActive"|"deliveredBytes",number>;
interface Pending {
    readonly ticket: AssetJobTicket;
    readonly length: number;
    readonly controller: AbortController;
    readonly result: Promise<AssetJobResult>;
    readonly resolve: (value: AssetJobResult) => void;
    readonly reject: (error: unknown) => void;
    readonly admittedAt:number;
}

/** Owns one private cache/receiver. A cancelled active job retains its reservation until settlement. */
export class LocalAssetJobs {
    #catalog: AssetCatalog;
    #load: (id:string,path:string,signal:AbortSignal)=>Promise<AssetJobResult>;
    #framed:LocalFramedAssetCache|undefined;
    #counts:AssetJobCounts={admitted:0,backpressure:0,cacheHits:0,localLoads:0,failed:0,cacheCapacityDenied:0,cancelledQueued:0,cancelledActive:0,deliveredBytes:0};
    #peakJobs=0;
    #peakReservedBytes=0;
    #wait=new AssetTimingWindow();
    #service=new AssetTimingWindow();
    #sources = new Map<string, string>();
    #jobs = new Map<string, Pending>();
    #queue: Pending[] = [];
    #active: Pending | undefined;
    #generation = 0;
    #reserved = 0;
    #closed = false;
    #maxJobs: number;
    #maxBytes: number;

    constructor(root: string, catalog: AssetCatalog, sources: ReadonlyMap<string, string>, maxJobs = MAX_ASSET_JOBS, maxBytes = MAX_TRANSFER_BYTES,
        framingEpoch?:number,maxKnownCacheBytes?:number) {
        if (!Number.isSafeInteger(maxJobs) || maxJobs < 1 || maxJobs > MAX_ASSET_JOBS ||
            !Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_TRANSFER_BYTES) throw new Error("asset job policy rejected");
        const specs = catalog.entries();
        if (sources.size !== specs.length) throw new Error("asset source map must match catalog");
        for (const { id } of specs) {
            const path = sources.get(id);
            if (typeof path !== "string" || path.length < 1 || path.length > 4096 || path.includes("\0")) throw new Error("asset source path rejected");
            this.#sources.set(id, path);
        }
        this.#catalog = catalog;
        if(framingEpoch===undefined) {
            const cache=new LocalAssetCache(root,catalog,maxKnownCacheBytes),receiver=new AssetReceiver(catalog);
            this.#load=(id,path,signal)=>loadLocalAsset(catalog,cache,receiver,id,path,signal);
        } else {
            const owner=new LocalFramedAssetCache(root,catalog,framingEpoch,maxKnownCacheBytes);
            this.#framed=owner;
            this.#load=(id,path,signal)=>loadLocalFramedAsset(catalog,owner,id,path,signal);
        }
        this.#maxJobs = maxJobs;
        this.#maxBytes = maxBytes;
    }

    stats(): { active: number; queued: number; reservedBytes: number; closed: boolean } {
        return { active: this.#active ? 1 : 0, queued: this.#queue.length, reservedBytes: this.#reserved, closed: this.#closed };
    }

    /** Read-only aggregate snapshot, no asset IDs, source paths or retained per-job history. */
    diagnostics() {
        return Object.freeze({backend:this.#framed?"framed" as const:"direct" as const,
            ...this.#counts,peakJobs:this.#peakJobs,peakReservedBytes:this.#peakReservedBytes,
            current:Object.freeze(this.stats()),
            queueWait:this.#wait.summary(),service:this.#service.summary(),
            frames:this.#framed?.diagnostics()??null});
    }
    #count(key:keyof AssetJobCounts,increment=1):void {
        this.#counts[key]=saturatingAdd(this.#counts[key],increment);
    }

    request(id: string): AssetJob {
        if (this.#closed) throw new Error("asset jobs closed");
        const spec = this.#catalog.spec(id);
        if (this.#jobs.has(id)) throw new Error("asset job already pending");
        if (this.#jobs.size >= this.#maxJobs || this.#reserved + spec.length > this.#maxBytes) {
            this.#count("backpressure");
            throw new AssetBackpressureError("asset job backpressure");
        }
        if (this.#generation === Number.MAX_SAFE_INTEGER) throw new Error("asset job generation exhausted");
        const ticket = Object.freeze({ id, generation: ++this.#generation });
        const controller = new AbortController();
        const { promise, resolve, reject } = Promise.withResolvers<AssetJobResult>();
        const job: Pending = { ticket, controller, length: spec.length, result: promise, resolve, reject,admittedAt:performance.now() };
        this.#jobs.set(id, job);
        this.#queue.push(job);
        this.#reserved += spec.length;
        this.#count("admitted");
        this.#peakJobs=Math.max(this.#peakJobs,this.#jobs.size);
        this.#peakReservedBytes=Math.max(this.#peakReservedBytes,this.#reserved);
        this.#dispatch();
        return Object.freeze({ ticket, result: promise });
    }

    cancel(ticket: AssetJobTicket): boolean {
        const job = this.#jobs.get(ticket.id);
        if (!job || job.ticket !== ticket || job.controller.signal.aborted) return false;
        job.controller.abort();
        if (this.#active !== job) {
            this.#queue.splice(this.#queue.indexOf(job), 1);
            this.#release(job);
            this.#count("cancelledQueued");
            job.reject(job.controller.signal.reason);
        }
        return true;
    }

    /** Stop admission immediately, cancel queued/active work and wait for active cleanup. */
    async close(): Promise<void> {
        this.#closed = true;
        const active = this.#active;
        for (const job of [...this.#queue]) this.cancel(job.ticket);
        if (active) {
            this.cancel(active.ticket);
            await active.result.then(() => undefined, () => undefined);
        }
    }

    #release(job: Pending): void {
        this.#jobs.delete(job.ticket.id);
        this.#reserved -= job.length;
    }

    #dispatch(): void {
        if (this.#closed || this.#active || this.#queue.length === 0) return;
        const job = this.#queue.shift()!;
        this.#active = job;
        void this.#run(job);
    }

    async #run(job: Pending): Promise<void> {
        const startedAt=performance.now();
        this.#wait.record(startedAt-job.admittedAt);
        try {
            const result = await this.#load(job.ticket.id, this.#sources.get(job.ticket.id)!, job.controller.signal);
            job.controller.signal.throwIfAborted();
            this.#count(result.source==="cache"?"cacheHits":"localLoads");
            this.#count("deliveredBytes",result.bytes.length);
            job.resolve(result);
        } catch (error) {
            if(job.controller.signal.aborted) this.#count("cancelledActive");
            else {
                this.#count("failed");
                // Subset of failures, not an additional terminal outcome or queue rejection.
                if(error instanceof AssetCacheCapacityError) this.#count("cacheCapacityDenied");
            }
            job.reject(error);
        }
        finally {
            this.#service.record(performance.now()-startedAt);
            this.#release(job);
            this.#active = undefined;
            this.#dispatch();
        }
    }
}
