/** Internal typed authoring and preflight for original format-2 fixture metadata, never a runtime. */
import { SDK_VERSION,validateResourceId,validatePackageVersion } from "./index.ts";

export const METADATA_FORMAT=2 as const;
export const MAX_FIXTURE_RESOURCES=64;
export const MAX_FIXTURE_DEPENDENCIES=16;
export const MAX_FIXTURE_CONFIG_BYTES=24576;
export const MAX_FIXTURE_MANIFEST_BYTES=8192;
const PERMISSIONS=["world.read","world.command","events.publish","storage.read","storage.write","ui.publish"] as const;
export type FixturePermission=typeof PERMISSIONS[number];
export interface FixtureBudget {readonly cpuUsPerTick:number;readonly memoryKiB:number;readonly eventsPerTick:number}
export interface FixtureDependency {readonly id:string;readonly version:string}
export interface FixtureManifest extends FixtureDependency {
    readonly kind:"gamemode"|"resource";readonly dependencies:readonly FixtureDependency[];
    readonly permissions:readonly FixturePermission[];readonly budget:FixtureBudget;
}
export interface FixtureSelection extends FixtureDependency {readonly grants:readonly FixturePermission[]}
export interface FixtureConfig {
    readonly name:string;readonly maxPlayers:number;readonly gamemode:FixtureSelection;
    readonly resources:readonly FixtureSelection[];readonly budget:FixtureBudget;
}
const MAX_TOTAL={cpuUsPerTick:10000,memoryKiB:262144,eventsPerTick:4096};
const MAX_RESOURCE={cpuUsPerTick:5000,memoryKiB:65536,eventsPerTick:1024};
const cmp=(a:FixtureDependency,b:FixtureDependency)=>a.id<b.id?-1:a.id>b.id?1:0;
function checkBudget(b:FixtureBudget,max:FixtureBudget):void {
    if(!b||!Number.isInteger(b.cpuUsPerTick)||b.cpuUsPerTick<1||b.cpuUsPerTick>max.cpuUsPerTick||
        !Number.isInteger(b.memoryKiB)||b.memoryKiB<1||b.memoryKiB>max.memoryKiB||
        !Number.isInteger(b.eventsPerTick)||b.eventsPerTick<0||b.eventsPerTick>max.eventsPerTick) throw new RangeError("fixture budget rejected");
}
function budgetLines(b:FixtureBudget):string[] {return [`cpu_us_per_tick=${b.cpuUsPerTick}`,`memory_kib=${b.memoryKiB}`,`events_per_tick=${b.eventsPerTick}`];}
function permissionList(values:readonly FixturePermission[]):FixturePermission[] {
    if(!Array.isArray(values)||values.length>PERMISSIONS.length) throw new RangeError("fixture permissions rejected");
    const seen=new Set<FixturePermission>();
    for(const p of values) {if(!PERMISSIONS.includes(p)||seen.has(p)) throw new RangeError("fixture permissions rejected");seen.add(p);}
    return PERMISSIONS.filter(p=>seen.has(p));
}
function pinned<T extends FixtureDependency>(values:readonly T[],limit:number):T[] {
    if(!Array.isArray(values)||values.length>limit) throw new RangeError("fixture selection capacity rejected");
    const seen=new Set<string>();
    for(const value of values) {
        if(!value) throw new RangeError("fixture dependency rejected");
        validateResourceId(value.id);validatePackageVersion(value.version);
        if(seen.has(value.id)) throw new RangeError("duplicate fixture id");seen.add(value.id);
    }
    return [...values].sort(cmp);
}
function encode(lines:string[],limit:number):string {
    const text=[...lines,""].join("\n");
    if(new TextEncoder().encode(text).byteLength>limit) throw new RangeError("fixture metadata byte limit rejected");
    return text;
}
export function encodeFixtureManifest(m:FixtureManifest):string {
    if(!m) throw new RangeError("fixture manifest rejected");
    validateResourceId(m.id);validatePackageVersion(m.version);
    if(m.kind!=="gamemode"&&m.kind!=="resource") throw new RangeError("fixture kind rejected");
    const dependencies=pinned(m.dependencies,MAX_FIXTURE_DEPENDENCIES),permissions=permissionList(m.permissions);
    checkBudget(m.budget,MAX_RESOURCE);
    return encode([`format=${METADATA_FORMAT}`,`sdk=${SDK_VERSION}`,`id=${m.id}`,`version=${m.version}`,`kind=${m.kind}`,
        `dependencies=${dependencies.map(d=>`${d.id}@${d.version}`).join(",")}`,`permissions=${permissions.join(",")}`,...budgetLines(m.budget)],MAX_FIXTURE_MANIFEST_BYTES);
}
function selected(config:FixtureConfig):FixtureSelection[] {
    if(!config||!Array.isArray(config.resources)||config.resources.length>=MAX_FIXTURE_RESOURCES) throw new RangeError("fixture selection capacity rejected");
    return pinned([config.gamemode,...config.resources],MAX_FIXTURE_RESOURCES);
}
export function encodeFixtureConfig(config:FixtureConfig):string {
    const selection=selected(config);
    if(typeof config.name!=="string"||config.name.length===0||config.name.length>80||config.name!==config.name.trim()||
        /[\x00-\x1f\x7f-\x9f\u2028\u2029\uD800-\uDFFF]/u.test(config.name)||new TextEncoder().encode(config.name).byteLength>80)
        throw new RangeError("fixture name rejected");
    if(!Number.isInteger(config.maxPlayers)||config.maxPlayers<1||config.maxPlayers>256) throw new RangeError("fixture players rejected");
    checkBudget(config.budget,MAX_TOTAL);
    const grants=selection.map(s=>`grant.${s.id}=${permissionList(s.grants).join(",")}`);
    const pins=selection.map(s=>`pin.${s.id}=${s.version}`);
    return encode([`format=${METADATA_FORMAT}`,`name=${config.name}`,`max_players=${config.maxPlayers}`,"tick_hz=30",`gamemode=${config.gamemode.id}`,
        `resources=${selection.filter(s=>s.id!==config.gamemode.id).map(s=>s.id).join(",")}`,...budgetLines(config.budget),...grants,...pins],MAX_FIXTURE_CONFIG_BYTES);
}

/** Authoring-time typed preflight. The native parser/planner independently validates generated files. */
export function planFixtureMetadata(config:FixtureConfig,manifests:readonly FixtureManifest[]) {
    const configText=encodeFixtureConfig(config),selection=selected(config);
    if(!Array.isArray(manifests)||manifests.length!==selection.length) throw new RangeError("fixture manifest set rejected");
    const pins=new Map(selection.map(s=>[s.id,s]));
    const pending=new Map<string,FixtureManifest>();
    const texts=new Map<string,string>();
    const total={cpuUsPerTick:0,memoryKiB:0,eventsPerTick:0};
    for(const manifest of pinned(manifests,MAX_FIXTURE_RESOURCES)) {
        const text=encodeFixtureManifest(manifest),pin=pins.get(manifest.id);
        if(!pin||manifest.version!==pin.version) throw new RangeError("fixture manifest pin mismatch");
        if((manifest.id===config.gamemode.id)!==(manifest.kind==="gamemode")) throw new RangeError("fixture manifest kind mismatch");
        if(manifest.permissions.some(p=>!pin.grants.includes(p))) throw new RangeError("fixture grant denied");
        for(const d of manifest.dependencies) {
            if(pins.get(d.id)?.version!==d.version) throw new RangeError("fixture dependency pin mismatch");
            if(manifest.kind==="resource"&&d.id===config.gamemode.id) throw new RangeError("fixture dependency on gamemode");
        }
        total.cpuUsPerTick+=manifest.budget.cpuUsPerTick;total.memoryKiB+=manifest.budget.memoryKiB;total.eventsPerTick+=manifest.budget.eventsPerTick;
        if(total.cpuUsPerTick>config.budget.cpuUsPerTick||total.memoryKiB>config.budget.memoryKiB||total.eventsPerTick>config.budget.eventsPerTick)
            throw new RangeError("fixture aggregate budget exceeded");
        pending.set(manifest.id,manifest);texts.set(manifest.id,text);
    }
    const emitted=new Set<string>(),ordered:Array<Readonly<{id:string;version:string;manifestText:string}>>=[];
    while(pending.size) {
        const ready=[...pending.values()].find(m=>(m.kind==="resource"||pending.size===1)&&m.dependencies.every(d=>emitted.has(d.id)));
        if(!ready) throw new RangeError("fixture dependency cycle");
        pending.delete(ready.id);emitted.add(ready.id);ordered.push(Object.freeze({id:ready.id,version:ready.version,manifestText:texts.get(ready.id)!}));
    }
    return Object.freeze({configText,ordered:Object.freeze(ordered),totalBudget:Object.freeze(total)});
}
