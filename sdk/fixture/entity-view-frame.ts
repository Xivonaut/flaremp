/** Original local full-view fixture interchange. Not a transport or acceptance authority. */
import { MAX_SYNTHETIC_VIEW_ENTITIES, type SyntheticAcceptedView, type SyntheticEntity, type SyntheticEntityKind, type LocalEntityAssets } from "./entity-assets.ts";

const MAGIC=Buffer.from("FLMP","ascii"), VERSION=1, SNAPSHOT_KIND=4;
const PREFIX_BYTES=37, ENTITY_BYTES=25, WORLD_LIMIT=20_000, MAX_U64=(1n<<64n)-1n;
const KINDS=["player","vehicle","npc","object"] as const;
export const MAX_LOCAL_FULL_VIEW_BYTES=PREFIX_BYTES+MAX_SYNTHETIC_VIEW_ENTITIES*ENTITY_BYTES;
export const MIN_LOCAL_FULL_VIEW_BYTES=PREFIX_BYTES+ENTITY_BYTES;

/** Exact lengths permitted by the local full-view subset, before payload allocation. */
export function isLocalFullViewLength(length:number):boolean {
    return Number.isSafeInteger(length)&&length>=MIN_LOCAL_FULL_VIEW_BYTES&&length<=MAX_LOCAL_FULL_VIEW_BYTES&&
        (length-PREFIX_BYTES)%ENTITY_BYTES===0;
}

function validU64(value:unknown,nonzero=false):value is bigint {
    return typeof value==="bigint"&&value>=(nonzero?1n:0n)&&value<=MAX_U64;
}
function validCoordinate(value:unknown):value is number {
    return typeof value==="number"&&Number.isFinite(value)&&Math.abs(value)<=WORLD_LIMIT;
}

/** Decode only an exact canonical full v1 snapshot from an already trusted local producer.
 * Epoch is supplied separately by that caller, never inferred from bytes. Delta/baseline handling belongs to the native replica. */
export function decodeLocalFullView(frame:Uint8Array,epoch:bigint):SyntheticAcceptedView {
    if(!validU64(epoch,true)) throw new Error("local full view epoch rejected");
    if(!(frame instanceof Uint8Array)||!isLocalFullViewLength(frame.byteLength))
        throw new Error("local full view length rejected");
    const bytes=Buffer.from(frame); // bounded owned snapshot
    if(!bytes.subarray(0,4).equals(MAGIC)||bytes.readUInt16LE(4)!==VERSION||bytes[6]!==SNAPSHOT_KIND||bytes[7]!==0)
        throw new Error("local full view header rejected");
    if(bytes[16]!==0||bytes.readBigUInt64LE(17)!==0n||bytes.readUInt16LE(35)!==0)
        throw new Error("local full view baseline/removal rejected");
    const count=bytes.readUInt16LE(33);
    if(count<1||count>MAX_SYNTHETIC_VIEW_ENTITIES||bytes.length!==PREFIX_BYTES+count*ENTITY_BYTES)
        throw new Error("local full view count/length rejected");
    const entities:SyntheticEntity[]=[];
    let prior=0n;
    for(let offset=PREFIX_BYTES;offset<bytes.length;offset+=ENTITY_BYTES) {
        const id=bytes.readBigUInt64LE(offset),kind=KINDS[bytes[offset+8]-1];
        const x=bytes.readFloatLE(offset+13),y=bytes.readFloatLE(offset+17),z=bytes.readFloatLE(offset+21);
        if(id<=prior||kind===undefined||![x,y,z].every(validCoordinate)) throw new Error("local full view entity rejected");
        prior=id;
        entities.push(Object.freeze({id,kind,dimension:bytes.readUInt32LE(offset+9),x,y,z}));
    }
    // The native last-applied-input u64 is deliberately ignored: the bridge cannot ACK or drive prediction.
    return Object.freeze({epoch,tick:bytes.readBigUInt64LE(8),entities:Object.freeze(entities)});
}

/** Canonical fixture-only producer for deterministic Node tests/profiles; no external or live source. */
export function encodeLocalFullView(view:SyntheticAcceptedView,lastInput=0n):Buffer {
    if(!view||!validU64(view.epoch,true)||!validU64(view.tick)||!validU64(lastInput)||!Array.isArray(view.entities)||
        view.entities.length<1||view.entities.length>MAX_SYNTHETIC_VIEW_ENTITIES) throw new Error("local full view values rejected");
    const records=Array.from(view.entities,e=>{
        if(!e||!validU64(e.id,true)||!KINDS.includes(e.kind)||!Number.isSafeInteger(e.dimension)||e.dimension<0||e.dimension>0xffff_ffff||
            ![e.x,e.y,e.z].every(validCoordinate)) throw new Error("local full view entity rejected");
        return {id:e.id,kind:e.kind,dimension:e.dimension,x:e.x,y:e.y,z:e.z};
    });
    records.sort((a,b)=>a.id<b.id?-1:a.id>b.id?1:0);
    if(records.some((e,i)=>i>0&&records[i-1].id===e.id)) throw new Error("local full view duplicate entity rejected");
    const bytes=Buffer.alloc(PREFIX_BYTES+records.length*ENTITY_BYTES); // reserved and baseline fields are zero
    MAGIC.copy(bytes);bytes.writeUInt16LE(VERSION,4);bytes[6]=SNAPSHOT_KIND;
    bytes.writeBigUInt64LE(view.tick,8);bytes.writeBigUInt64LE(lastInput,25);bytes.writeUInt16LE(records.length,33);
    records.forEach((e,i)=>{
        const offset=PREFIX_BYTES+i*ENTITY_BYTES;
        bytes.writeBigUInt64LE(e.id,offset);bytes[offset+8]=KINDS.indexOf(e.kind as SyntheticEntityKind)+1;
        bytes.writeUInt32LE(e.dimension,offset+9);bytes.writeFloatLE(e.x,offset+13);bytes.writeFloatLE(e.y,offset+17);bytes.writeFloatLE(e.z,offset+21);
    });
    return bytes;
}

/** Project the full-view record through the existing epoch/tick/own/dimension checks atomically. */
export function syncLocalFullView(owner:LocalEntityAssets,frame:Uint8Array,epoch:bigint):ReturnType<LocalEntityAssets["sync"]> {
    return owner.sync(decodeLocalFullView(frame,epoch));
}

/** Retain at most one validated latest full view for explicit subsequent projection. */
export function offerLocalFullView(owner:LocalEntityAssets,frame:Uint8Array,epoch:bigint):ReturnType<LocalEntityAssets["offer"]> {
    return owner.offer(decodeLocalFullView(frame,epoch));
}
