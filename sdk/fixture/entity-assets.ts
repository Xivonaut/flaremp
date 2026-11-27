/** Original local presentation bridge. No wire decoder, game access or authoritative state. */
import { AssetCatalog, MAX_TRANSFER_BYTES } from "./assets.ts";
import { MAX_ASSET_DEMANDS } from "./asset-demand.ts";
import { LocalAssetVisibility, MAX_VISIBILITY_STARTS, type DesiredAsset } from "./asset-visibility.ts";
import { captureResourceReport } from "./asset-readout.ts";
import { saturatingAdd } from "./asset-metrics.ts";

export const MAX_SYNTHETIC_VIEW_ENTITIES=512;
const MAX_U64=(1n<<64n)-1n, MAX_U32=0xffff_ffff, WORLD_LIMIT=20_000;
const KINDS=["player","vehicle","npc","object"] as const;
export type SyntheticEntityKind=typeof KINDS[number];
export interface SyntheticEntity {
    readonly id:bigint;
    readonly kind:SyntheticEntityKind;
    readonly dimension:number;
    readonly x:number;readonly y:number;readonly z:number;
}
export interface SyntheticAcceptedView {
    readonly epoch:bigint;
    readonly tick:bigint;
    readonly entities:readonly SyntheticEntity[];
}
export type EntityAssetBindings=Readonly<Record<SyntheticEntityKind,string>>;
interface Membership {readonly slot:number;readonly kind:SyntheticEntityKind;readonly dimension:number}

function u64(value:unknown,nonzero:boolean):value is bigint {
    return typeof value==="bigint"&&value>=(nonzero?1n:0n)&&value<=MAX_U64;
}
function validEntity(e:SyntheticEntity):boolean {
    return !!e&&u64(e.id,true)&&KINDS.includes(e.kind)&&Number.isSafeInteger(e.dimension)&&e.dimension>=0&&e.dimension<=MAX_U32&&
        [e.x,e.y,e.z].every(v=>typeof v==="number"&&Number.isFinite(v)&&Math.abs(v)<=WORLD_LIMIT);
}

/** One trusted local accepted-view owner per connection epoch; stable non-reused local slots. */
export class LocalEntityAssets {
    #visibility:LocalAssetVisibility;
    #bindings:EntityAssetBindings;
    #epoch:bigint;
    #own:bigint;
    #limit:number;
    #tick:bigint|null=null;
    #revision=0;
    #nextSlot=0;
    #selected=new Map<bigint,Membership>();
    #omitted=0;
    #closed=false;
    #pending: SyntheticAcceptedView|null=null;
    #offered=0;
    #coalesced=0;
    #applied=0;
    #discarded=0;

    constructor(root:string,catalog:AssetCatalog,sources:ReadonlyMap<string,string>,bindings:EntityAssetBindings,
        own:bigint,epoch:bigint,maxSelected=MAX_ASSET_DEMANDS,maxStarts=MAX_VISIBILITY_STARTS,maxResidentBytes=MAX_TRANSFER_BYTES,
        framingEpoch?:number,maxKnownCacheBytes?:number) {
        if(!u64(own,true)||!u64(epoch,true)) throw new Error("entity asset identity rejected");
        if(!Number.isSafeInteger(maxSelected)||maxSelected<1||maxSelected>MAX_ASSET_DEMANDS) throw new Error("entity asset selection limit rejected");
        if(!bindings||Object.keys(bindings).length!==KINDS.length||KINDS.some(kind=>!Object.hasOwn(bindings,kind))) throw new Error("entity asset bindings rejected");
        const copy={player:bindings.player,vehicle:bindings.vehicle,npc:bindings.npc,object:bindings.object};
        for(const kind of KINDS) catalog.spec(copy[kind]);
        this.#bindings=Object.freeze(copy);
        this.#own=own;this.#epoch=epoch;this.#limit=maxSelected;
        this.#visibility=new LocalAssetVisibility(root,catalog,sources,maxStarts,maxResidentBytes,framingEpoch,maxKnownCacheBytes);
    }

    #validateHeader(view:SyntheticAcceptedView):void {
        if(this.#closed) throw new Error("entity assets closed");
        if(!view||view.epoch!==this.#epoch||!u64(view.tick,false)||(this.#tick!==null&&view.tick<=this.#tick)) throw new Error("entity asset view epoch/tick rejected");
        if(!Array.isArray(view.entities)||view.entities.length<1||view.entities.length>MAX_SYNTHETIC_VIEW_ENTITIES) throw new Error("entity asset view limit rejected");
    }

    #validateView(view:SyntheticAcceptedView):SyntheticEntity {
        this.#validateHeader(view);
        const seen=new Set<bigint>();
        let own:SyntheticEntity|undefined;
        for(const e of view.entities) {
            if(!validEntity(e)||seen.has(e.id)) throw new Error("entity asset view record rejected");
            seen.add(e.id);if(e.id===this.#own) own=e;
        }
        if(!own||own.kind!=="player"||view.entities.some(e=>e.dimension!==own!.dimension)) throw new Error("entity asset own/dimension rejected");
        return own;
    }

    /** Retain only the newest fully validated local view. No membership mutation or I/O. */
    offer(view:SyntheticAcceptedView):"queued"|"replaced" {
        this.#validateHeader(view);
        if(this.#pending&&view.tick<=this.#pending.tick) throw new Error("entity asset pending tick rejected");
        const snapshot=Object.freeze({epoch:view.epoch,tick:view.tick,entities:Object.freeze(Array.from(view.entities,e=>{
            if(!e) throw new Error("entity asset view record rejected");
            return Object.freeze({id:e.id,kind:e.kind,dimension:e.dimension,x:e.x,y:e.y,z:e.z});
        }))});
        this.#validateView(snapshot);
        if(this.#pending&&snapshot.tick<=this.#pending.tick) throw new Error("entity asset pending tick rejected");
        const replaced=this.#pending!==null;
        this.#pending=snapshot;
        this.#offered=saturatingAdd(this.#offered,1);
        if(replaced) this.#coalesced=saturatingAdd(this.#coalesced,1);
        return replaced?"replaced":"queued";
    }

    /** Apply at most one retained view per caller scheduling turn. */
    applyLatest():ReturnType<LocalEntityAssets["sync"]>|null {
        if(this.#closed) throw new Error("entity assets closed");
        if(!this.#pending) return null;
        const projection=this.#project(this.#pending);
        this.#pending=null;
        this.#applied=saturatingAdd(this.#applied,1);
        return projection;
    }

    /** Validate an entire same-dimension view before atomically projecting the nearest bounded subset. */
    sync(view:SyntheticAcceptedView):{selected:number;omitted:number;retired:number} {
        if(this.#pending) throw new Error("entity asset pending view must be applied first");
        return this.#project(view);
    }

    #project(view:SyntheticAcceptedView):{selected:number;omitted:number;retired:number} {
        const observer=this.#validateView(view);
        const candidates=view.entities.filter(e=>e.id!==this.#own).map(e=>({e,distance:(e.x-observer.x)**2+(e.y-observer.y)**2+(e.z-observer.z)**2}));
        candidates.sort((a,b)=>a.distance-b.distance||(a.e.id<b.e.id?-1:a.e.id>b.e.id?1:0));
        const next=new Map<bigint,Membership>(),desired:DesiredAsset[]=[];
        let nextSlot=this.#nextSlot;
        for(const {e} of candidates.slice(0,this.#limit)) {
            const prior=this.#selected.get(e.id);
            let member=prior;
            if(!prior||prior.kind!==e.kind||prior.dimension!==e.dimension) {
                if(nextSlot===MAX_U32) throw new Error("entity asset slot identity exhausted");
                member={slot:++nextSlot,kind:e.kind,dimension:e.dimension};
            }
            next.set(e.id,member!);
            desired.push({slot:member!.slot,id:this.#bindings[e.kind],priority:255-desired.length});
        }
        const revision=this.#revision+1;
        if(!Number.isSafeInteger(revision)) throw new Error("entity asset revision exhausted");
        const retired=this.#visibility.setDesired(revision,desired);
        this.#selected=next;this.#nextSlot=nextSlot;this.#tick=view.tick;this.#revision=revision;
        this.#omitted=candidates.length-next.size;
        return Object.freeze({selected:next.size,omitted:this.#omitted,retired});
    }

    step():ReturnType<LocalAssetVisibility["step"]> {
        if(this.#pending) throw new Error("entity asset pending view must be applied first");
        return this.#visibility.step();
    }
    settlePhysical():Promise<void> {return this.#visibility.settlePhysical();}
    state(id:bigint):ReturnType<LocalAssetVisibility["state"]> {
        const member=this.#selected.get(id);
        return member?this.#visibility.state(member.slot):undefined;
    }
    read(id:bigint):Buffer {
        const member=this.#selected.get(id);
        if(!member) throw new Error("entity asset not selected");
        return this.#visibility.read(member.slot);
    }
    rearmFailed(tick:bigint,ids:readonly bigint[]):number {
        if(this.#pending) throw new Error("entity asset pending view must be applied first");
        if(this.#closed||this.#tick===null||tick!==this.#tick) throw new Error("entity asset retry tick rejected");
        if(!Array.isArray(ids)||ids.length<1||ids.length>MAX_VISIBILITY_STARTS) throw new Error("entity asset retry batch rejected");
        const slots=Array.from(ids,id=>{
            const member=this.#selected.get(id);
            if(!member) throw new Error("entity asset not selected");
            return member.slot;
        });
        return this.#visibility.rearmFailed(this.#revision,slots);
    }
    mailboxStats() {return Object.freeze({offered:this.#offered,coalesced:this.#coalesced,applied:this.#applied,discarded:this.#discarded,
        pending:this.#pending?1:0,pendingEntities:this.#pending?.entities.length??0});}
    stats() {return Object.freeze({selected:this.#selected.size,omitted:this.#omitted,mailbox:this.mailboxStats(),report:captureResourceReport(this.#visibility)});}
    async close():Promise<void> {
        this.#closed=true;this.#selected.clear();this.#omitted=0;
        if(this.#pending) {this.#discarded=saturatingAdd(this.#discarded,1);this.#pending=null;}
        await this.#visibility.close();
    }
}
