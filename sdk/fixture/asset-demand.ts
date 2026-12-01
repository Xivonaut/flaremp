/** Local presentation demand fan-out. Synthetic slot IDs only; no native entity or world access. */
import { AssetCatalog, MAX_TRANSFER_BYTES, AssetBackpressureError } from "./assets.ts";
import { LocalAssetJobs, MAX_ASSET_JOBS, type AssetJob, type AssetJobResult } from "./asset-jobs.ts";

export const MAX_ASSET_DEMANDS = 64;
export interface AssetDemandTicket { readonly slot: number; readonly id: string; readonly generation: number }
export interface AssetDemand { readonly ticket: AssetDemandTicket; readonly result: Promise<AssetJobResult> }
interface Subscriber {
    readonly ticket: AssetDemandTicket;
    readonly length: number;
    readonly digest: string;
    readonly resolve: (value: AssetJobResult) => void;
    readonly reject: (error: unknown) => void;
}
interface Group {
    readonly job: AssetJob;
    readonly subscribers: Map<number, Subscriber>;
    draining: boolean;
    settled: Promise<void>;
}

/** At most one pending demand per synthetic presentation slot, one physical job per digest. */
export class LocalAssetDemand {
    #catalog: AssetCatalog;
    #jobs: LocalAssetJobs;
    #groups = new Map<string, Group>();
    #subscribers = new Map<number, Subscriber>();
    #generation = 0;
    #reserved = 0;
    #closed = false;
    #maxSubscribers: number;
    #maxBytes: number;

    constructor(root: string, catalog: AssetCatalog, sources: ReadonlyMap<string,string>,
        maxSubscribers = MAX_ASSET_DEMANDS, maxBytes = MAX_TRANSFER_BYTES, framingEpoch?:number,maxKnownCacheBytes?:number) {
        if (!Number.isSafeInteger(maxSubscribers) || maxSubscribers < 1 || maxSubscribers > MAX_ASSET_DEMANDS ||
            !Number.isSafeInteger(maxBytes) || maxBytes < 1 || maxBytes > MAX_TRANSFER_BYTES) throw new Error("asset demand policy rejected");
        this.#catalog = catalog;
        this.#jobs = new LocalAssetJobs(root,catalog,sources,MAX_ASSET_JOBS,MAX_TRANSFER_BYTES,framingEpoch,maxKnownCacheBytes);
        this.#maxSubscribers = maxSubscribers;
        this.#maxBytes = maxBytes;
    }

    stats(): { subscribers: number; groups: number; reservedDeliveryBytes: number; closed: boolean; jobs: ReturnType<LocalAssetJobs["stats"]> } {
        return { subscribers:this.#subscribers.size, groups:this.#groups.size, reservedDeliveryBytes:this.#reserved,
            closed:this.#closed, jobs:this.#jobs.stats() };
    }
    diagnostics():ReturnType<LocalAssetJobs["diagnostics"]> {return this.#jobs.diagnostics();}

    /** Await only the bounded groups present at call time, including cancelled groups still draining. */
    async settlePhysical():Promise<void> {
        await Promise.all([...this.#groups.values()].map(group=>group.settled));
    }

    request(slot: number, id: string): AssetDemand {
        if (this.#closed) throw new Error("asset demand closed");
        if (!Number.isSafeInteger(slot) || slot < 1 || slot > 0xffff_ffff) throw new Error("presentation slot rejected");
        const spec = this.#catalog.spec(id);
        if (this.#subscribers.has(slot)) throw new Error("presentation slot already pending");
        if (this.#subscribers.size >= this.#maxSubscribers || this.#reserved + spec.length > this.#maxBytes) throw new AssetBackpressureError("asset demand backpressure");
        if (this.#generation === Number.MAX_SAFE_INTEGER) throw new Error("asset demand generation exhausted");
        let group = this.#groups.get(spec.sha256);
        if (group?.draining) throw new AssetBackpressureError("asset demand draining");
        if (!group) {
            if (this.#groups.size >= MAX_ASSET_JOBS) throw new AssetBackpressureError("asset demand group backpressure");
            // The first admitted ID selects the trusted source; no alias fallback/retry.
            const job = this.#jobs.request(id);
            const created: Group = { job, subscribers:new Map(), draining:false, settled:Promise.resolve() };
            this.#groups.set(spec.sha256,created);
            created.settled = job.result.then(
                value => this.#finish(spec.sha256,created,{ok:true,value}),
                error => this.#finish(spec.sha256,created,{ok:false,error}),
            );
            group = created;
        }
        const ticket = Object.freeze({slot,id,generation:++this.#generation});
        const {promise,resolve,reject} = Promise.withResolvers<AssetJobResult>();
        const subscriber: Subscriber = { ticket,length:spec.length,digest:spec.sha256,resolve,reject };
        group.subscribers.set(slot,subscriber);
        this.#subscribers.set(slot,subscriber);
        this.#reserved += spec.length;
        return Object.freeze({ticket,result:promise});
    }

    cancel(ticket: AssetDemandTicket): boolean {
        const subscriber = this.#subscribers.get(ticket.slot);
        if (!subscriber || subscriber.ticket !== ticket) return false;
        const group = this.#groups.get(subscriber.digest)!;
        this.#release(group,subscriber);
        subscriber.reject(new DOMException("Asset demand cancelled","AbortError"));
        if (group.subscribers.size === 0) {
            group.draining = true;
            this.#jobs.cancel(group.job.ticket);
        }
        return true;
    }

    async close(): Promise<void> {
        this.#closed = true;
        for (const subscriber of [...this.#subscribers.values()]) this.cancel(subscriber.ticket);
        const settlements = [...this.#groups.values()].map(group=>group.settled);
        await this.#jobs.close();
        await Promise.all(settlements);
    }

    #release(group: Group, subscriber: Subscriber): void {
        group.subscribers.delete(subscriber.ticket.slot);
        this.#subscribers.delete(subscriber.ticket.slot);
        this.#reserved -= subscriber.length;
    }

    #finish(digest: string, group: Group, result: {ok:true;value:AssetJobResult}|{ok:false;error:unknown}): void {
        this.#groups.delete(digest);
        for (const subscriber of group.subscribers.values()) {
            this.#release(group,subscriber);
            if (result.ok) {
                // Each consumer receives its own verified copy; no shared mutable Buffer.
                try { subscriber.resolve({source:result.value.source,bytes:Buffer.from(result.value.bytes)}); }
                catch (error) { subscriber.reject(error); }
            } else subscriber.reject(result.error);
        }
    }
}
