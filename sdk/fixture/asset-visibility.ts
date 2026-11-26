/** Latest desired synthetic presentation view, not a native visibility or game API. */
import { AssetCatalog, AssetBackpressureError, MAX_TRANSFER_BYTES } from "./assets.ts";
import { MAX_ASSET_DEMANDS } from "./asset-demand.ts";
import { LocalAssetScene, type ResidentRequest } from "./asset-scene.ts";
import { saturatingAdd } from "./asset-metrics.ts";

export const MAX_VISIBILITY_STARTS = 16;
export interface DesiredAsset { readonly slot: number; readonly id: string; readonly priority: number }
export type VisibilityState = "waiting" | "pending" | "ready" | "failed";
interface DesiredRecord extends DesiredAsset { age: number; retryUsed:boolean }
interface Current {
    readonly id: string;
    readonly request?: ResidentRequest;
    state: Exclude<VisibilityState,"waiting">;
}

/** Complete view replacement, immediate retirement, bounded explicit start steps and no automatic retry. */
export class LocalAssetVisibility {
    #catalog: AssetCatalog;
    #scene: LocalAssetScene;
    #desired = new Map<number,DesiredRecord>();
    #current = new Map<number,Current>();
    #revision = 0;
    #closed = false;
    #maxStarts: number;
    #rearmedSlots=0;
    constructor(root: string, catalog: AssetCatalog, sources: ReadonlyMap<string,string>,
        maxStarts = MAX_VISIBILITY_STARTS, maxResidentBytes = MAX_TRANSFER_BYTES, framingEpoch?:number,maxKnownCacheBytes?:number) {
        if (!Number.isSafeInteger(maxStarts) || maxStarts < 1 || maxStarts > MAX_VISIBILITY_STARTS) throw new Error("visibility start budget rejected");
        this.#catalog = catalog;
        this.#scene = new LocalAssetScene(root,catalog,sources,MAX_ASSET_DEMANDS,maxResidentBytes,framingEpoch,maxKnownCacheBytes);
        this.#maxStarts = maxStarts;
    }

    /** Invalid/stale complete views have no effect. A retained ID keeps its state and wait age. */
    setDesired(revision: number, view: readonly DesiredAsset[]): number {
        if (this.#closed) throw new Error("asset visibility closed");
        if (!Number.isSafeInteger(revision) || revision <= this.#revision) throw new Error("visibility revision rejected");
        if (!Array.isArray(view) || view.length > MAX_ASSET_DEMANDS) throw new Error("visibility view limit");
        const next = new Map<number,DesiredRecord>();
        for (const entry of view) {
            if (!entry || !Number.isSafeInteger(entry.slot) || entry.slot < 1 || entry.slot > 0xffff_ffff ||
                !Number.isSafeInteger(entry.priority) || entry.priority < 0 || entry.priority > 255 ||
                next.has(entry.slot)) throw new Error("visibility entry rejected");
            this.#catalog.spec(entry.id);
            const prior = this.#desired.get(entry.slot);
            next.set(entry.slot,{slot:entry.slot,id:entry.id,priority:entry.priority,age:prior?.id===entry.id?prior.age:0,
                retryUsed:prior?.id===entry.id?prior.retryUsed:false});
        }
        let retired = 0;
        for (const [slot,record] of this.#current) {
            if (next.get(slot)?.id === record.id) continue;
            if (record.request) this.#scene.release(record.request.ticket);
            this.#current.delete(slot);
            retired++;
        }
        this.#desired = next;
        this.#revision = revision;
        return retired;
    }

    /** Explicit trusted remediation: re-arm once per retained membership; no I/O until step(). */
    rearmFailed(revision:number,slots:readonly number[]):number {
        if(this.#closed) throw new Error("asset visibility closed");
        if(revision!==this.#revision||revision===0) throw new Error("visibility revision rejected");
        if(!Array.isArray(slots)||slots.length<1||slots.length>MAX_VISIBILITY_STARTS) throw new Error("visibility retry batch rejected");
        const selected=new Map<number,DesiredRecord>();
        for(const slot of slots) {
            const desired=this.#desired.get(slot),current=this.#current.get(slot);
            if(!Number.isSafeInteger(slot)||selected.has(slot)||!desired||desired.retryUsed||current?.state!=="failed"||current.id!==desired.id)
                throw new Error("visibility retry membership rejected");
            selected.set(slot,desired);
        }
        // Validate the complete batch first; failed scene requests have already settled and released reservations.
        for(const [slot,desired] of selected) {
            desired.retryUsed=true;
            this.#current.delete(slot);
        }
        this.#rearmedSlots=saturatingAdd(this.#rearmedSlots,selected.size);
        return selected.size;
    }

    /** Scan at most one bounded view; start at most maxStarts, age waiting demand by explicit steps. */
    step(): { started: number; deferred: number; failed: number; settled: Promise<void> } {
        if (this.#closed) throw new Error("asset visibility closed");
        const waiting = [...this.#desired.values()].filter(entry=>!this.#current.has(entry.slot));
        for (const entry of waiting) entry.age = Math.min(256,entry.age+1);
        waiting.sort((a,b)=>(b.priority+b.age)-(a.priority+a.age)||b.age-a.age||a.slot-b.slot);
        let started=0, deferred=0, failed=0;
        const completions: Promise<void>[] = [];
        for (const entry of waiting) {
            if (started >= this.#maxStarts) break;
            let request: ResidentRequest;
            try { request = this.#scene.request(entry.slot,entry.id); }
            catch (error) {
                if (error instanceof AssetBackpressureError) { deferred++; continue; }
                this.#current.set(entry.slot,{id:entry.id,state:"failed"});
                failed++;
                continue;
            }
            const record: Current = {id:entry.id,request,state:"pending"};
            this.#current.set(entry.slot,record);
            started++;
            completions.push(request.ready.then(
                ()=>{if (this.#current.get(entry.slot)===record) record.state="ready";},
                ()=>{if (this.#current.get(entry.slot)===record) record.state="failed";},
            ));
        }
        return {started,deferred,failed,settled:Promise.all(completions).then(()=>undefined)};
    }

    state(slot: number): VisibilityState | undefined {
        return this.#desired.has(slot) ? this.#current.get(slot)?.state??"waiting" : undefined;
    }

    read(slot: number): Buffer {
        const record = this.#current.get(slot);
        if (record?.state !== "ready" || !record.request) throw new Error("visibility slot not ready");
        return this.#scene.read(record.request.ticket);
    }

    stats(): { revision:number; desired:number; waiting:number; pending:number; ready:number; failed:number; retryEligible:number; rearmedSlots:number; scene:ReturnType<LocalAssetScene["stats"]> } {
        let pending=0,ready=0,failed=0,retryEligible=0;
        for (const [slot,record] of this.#current) {
            if (record.state==="pending") pending++;
            else if (record.state==="ready") ready++;
            else {failed++;if(!this.#desired.get(slot)!.retryUsed) retryEligible++;}
        }
        return {revision:this.#revision,desired:this.#desired.size,waiting:this.#desired.size-this.#current.size,pending,ready,failed,
            retryEligible,rearmedSlots:this.#rearmedSlots,scene:this.#scene.stats()};
    }
    diagnostics():ReturnType<LocalAssetScene["diagnostics"]> {return this.#scene.diagnostics();}
    settlePhysical():Promise<void> {return this.#scene.settlePhysical();}

    async close(): Promise<void> {
        this.#closed=true;
        this.#desired.clear();
        this.#current.clear();
        await this.#scene.close();
    }
}
