import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { encodeFixtureProgram, type FixtureProgram, type Operation } from "./index.ts";
import { demo, programText,manifest,config,metadataPlan,programPlan } from "../../examples/sdk-fixture/author.ts";
import { encodeFixtureConfig,encodeFixtureManifest,planFixtureMetadata,MAX_FIXTURE_CONFIG_BYTES,MAX_FIXTURE_MANIFEST_BYTES,type FixtureManifest,type FixtureConfig,type FixturePermission } from "./metadata.ts";
import { planFixturePrograms } from "./program-plan.ts";
import { reviewFixtureChanges } from "./program-review.ts";

test("SDK creates canonical LF fixture consumed by Rust", () => {
    assert.equal(programText, readFileSync(new URL("../../examples/sdk-fixture/programs/sdk-demo.flp", import.meta.url), "utf8").replaceAll("\r\n", "\n"));
    assert.equal(encodeFixtureProgram(demo), programText);
});

test("signed 64-bit bounds and exact version components are preserved", () => {
    const output = encodeFixtureProgram({ ...demo, version: "4294967295.0.0", tick: [
        { op: "set", slot: 15, value: -(1n << 63n) }, { op: "add", slot: 0, value: (1n << 63n) - 1n },
    ] });
    assert.match(output, /tick=set:15:-9223372036854775808,add:0:9223372036854775807/);
});

test("reject ambiguous ids, versions and fuel", () => {
    for (const id of ["../outside", "a/b", "con", "com0", "Abc", "valid\n", "x".repeat(49)]) {
        assert.throws(() => encodeFixtureProgram({ ...demo, id }), RangeError);
    }
    for (const version of ["^0.1.0", "0.01.0", "0.1.0\n", "0.1.4294967296", "0.1.0+build"]) {
        assert.throws(() => encodeFixtureProgram({ ...demo, version }), RangeError);
    }
    for (const fuel of [0, 65, 1.5, NaN]) assert.throws(() => encodeFixtureProgram({ ...demo, fuel }), RangeError);
});

test("reject invalid dynamic input even if types are bypassed", () => {
    for (const operation of [
        { op: "set", slot: 16, value: 0n }, { op: "set", slot: 0, value: 1 },
        { op: "add", slot: 0, value: 1n << 63n }, { op: "unknown", slot: 0 }, null,
    ]) {
        assert.throws(() => encodeFixtureProgram({ ...demo, tick: [operation as Operation] }), RangeError);
    }
    assert.throws(() => encodeFixtureProgram({ ...demo, tick: Array(65).fill({ op: "emit", slot: 0 }) }), RangeError);
    assert.throws(() => encodeFixtureProgram({ ...demo, tick: Array(2) }), RangeError);
    assert.throws(() => encodeFixtureProgram({ ...demo, tick: null } as unknown as FixtureProgram), RangeError);
});

test("typed SDK metadata emits the checked-in original manifest/config semantics and exact pins",()=>{
    const read=(path:string)=>readFileSync(new URL(path,import.meta.url),"utf8").replaceAll("\r\n","\n").split("\n").filter(line=>!line.startsWith("#")).join("\n");
    assert.equal(encodeFixtureManifest(manifest),read("../../examples/sdk-fixture/resources/sdk-demo.flare"));
    assert.equal(encodeFixtureConfig(config),read("../../examples/sdk-fixture/server.flare"));
    assert.deepEqual(metadataPlan.totalBudget,manifest.budget);assert.equal(metadataPlan.ordered[0].manifestText,encodeFixtureManifest(manifest));
    assert.ok(Object.isFrozen(metadataPlan)&&Object.isFrozen(metadataPlan.ordered)&&Object.isFrozen(metadataPlan.ordered[0]));
});

const budget={cpuUsPerTick:100,memoryKiB:256,eventsPerTick:2};
const mkResource=(id:string,dependencies:FixtureManifest["dependencies"]=[]):FixtureManifest=>({id,version:"1.2.3",kind:"resource",dependencies,permissions:["world.read"],budget});
const dep=(id:string)=>({id,version:"1.2.3"});
const world=mkResource("world"),ui=mkResource("ui",[dep("world")]),extra=mkResource("extra");
const mode:FixtureManifest={...mkResource("game",[dep("ui"),dep("world")]),kind:"gamemode"};
const pick=(m:FixtureManifest)=>({id:m.id,version:m.version,grants:m.permissions});
const multi:FixtureConfig={name:"Original setup",maxPlayers:128,gamemode:pick(mode),resources:[pick(world),pick(ui),pick(extra)],budget:{cpuUsPerTick:400,memoryKiB:1024,eventsPerTick:8}};

test("typed SDK preflight produces lexicographically stable dependency order with gamemode last",()=>{
    const p=planFixtureMetadata(multi,[mode,world,ui,extra]);
    assert.deepEqual(p.ordered.map(m=>m.id),["extra","world","ui","game"]);assert.deepEqual(p.totalBudget,multi.budget);
    assert.match(p.configText,/resources=extra,ui,world/);assert.match(p.configText,/grant\.game=world\.read/);assert.match(p.ordered[3].manifestText,/dependencies=ui@1\.2\.3,world@1\.2\.3/);
    assert.deepEqual(planFixtureMetadata({...multi,resources:[...multi.resources].reverse()},[extra,ui,world,mode]),p);
});

test("typed SDK preflight rejects invalid selection, dependency, grant, kind and aggregate budget",()=>{
    const all=[mode,world,ui,extra];
    assert.throws(()=>planFixtureMetadata(multi,all.slice(1)),/set/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,ui,ui]),/duplicate/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,ui,{...extra,id:"not-selected"}]),/pin/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,ui,{...extra,version:"1.2.4"}]),/pin/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,{...ui,dependencies:[{...dep("world"),version:"1.2.4"}]},extra]),/dependency pin/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,{...ui,dependencies:[dep("missing")]},extra]),/dependency pin/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,{...world,dependencies:[dep("ui")]},ui,extra]),/cycle/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,{...world,dependencies:[dep("game")]},ui,extra]),/gamemode/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,ui,{...extra,kind:"gamemode"}]),/kind/);
    assert.throws(()=>planFixtureMetadata(multi,[mode,world,ui,{...extra,permissions:["world.command"]}]),/grant/);
    assert.throws(()=>planFixtureMetadata({...multi,budget:{...multi.budget,eventsPerTick:7}},all),/aggregate budget/);
    assert.throws(()=>encodeFixtureConfig({...multi,resources:[...multi.resources,pick(mode)]}),/duplicate/);
    assert.deepEqual(planFixtureMetadata(multi,all).ordered.map(m=>m.id),["extra","world","ui","game"]);
});

test("typed SDK metadata validates portable limits including Unicode display names and maximum exact selection",()=>{
    for(const name of [""," a","a\nmax_players=128","é".repeat(41),"\ud800"]) assert.throws(()=>encodeFixtureConfig({...config,name}),/name/);
    assert.match(encodeFixtureConfig({...config,name:"é".repeat(40)}),/name=é+/);
    for(const maxPlayers of [0,257,1.5]) assert.throws(()=>encodeFixtureConfig({...config,maxPlayers}),/players/);
    assert.match(encodeFixtureConfig({...config,maxPlayers:256}),/max_players=256/);
    assert.throws(()=>encodeFixtureManifest({...manifest,dependencies:[dep("world"),dep("world")]}),/duplicate/);
    assert.throws(()=>encodeFixtureManifest({...manifest,dependencies:Array.from({length:17},(_,i)=>dep(`r-${i}`))}),/capacity/);
    assert.throws(()=>encodeFixtureManifest({...manifest,permissions:["unknown" as FixturePermission]}),/permissions/);
    assert.throws(()=>encodeFixtureManifest({...manifest,permissions:["world.read","world.read"]}),/permissions/);
    assert.throws(()=>encodeFixtureManifest({...manifest,budget:{...budget,memoryKiB:0}}),/budget/);
    assert.throws(()=>encodeFixtureManifest({...manifest,budget:{...budget,eventsPerTick:1025}}),/budget/);
    const big=Array.from({length:63},(_,i)=>({...mkResource(`r-${String(i).padStart(2,"0")}${"a".repeat(44)}`),version:"4294967295.4294967295.4294967295",budget:{cpuUsPerTick:1,memoryKiB:1,eventsPerTick:0}}));
    const full={...multi,resources:big.map(pick),budget:{cpuUsPerTick:10000,memoryKiB:262144,eventsPerTick:4096}};
    const fullMode={...mode,dependencies:[]};const p=planFixtureMetadata(full,[fullMode,...big]);
    assert.equal(p.ordered.length,64);assert.equal(p.ordered.at(-1)?.id,"game");assert.ok(new TextEncoder().encode(p.configText).byteLength<=MAX_FIXTURE_CONFIG_BYTES);
    assert.ok(p.ordered.every(m=>new TextEncoder().encode(m.manifestText).byteLength<=MAX_FIXTURE_MANIFEST_BYTES));
    assert.throws(()=>encodeFixtureConfig({...full,resources:[...full.resources,pick(extra)]}),/capacity/);
});

test("complete SDK authoring plan joins original config, manifest and program with static phase bounds",()=>{
    const p=planFixturePrograms(config,[manifest],[demo]),entry=p.ordered[0];
    assert.deepEqual(p,programPlan);assert.equal(p.configText,metadataPlan.configText);assert.equal(entry.manifestText,metadataPlan.ordered[0].manifestText);
    assert.equal(entry.programText,programText);assert.deepEqual(entry.analysis,{fuel:4,phases:{start:{operations:1,outputs:0},tick:{operations:4,outputs:2},stop:{operations:0,outputs:0}},
        requiredPermissions:["events.publish","ui.publish","world.read"],instructionCount:5,registerBytes:128,declaredMemoryBytes:1048576,nativeResidentCheck:"required"});
    assert.deepEqual(p.phaseTotals,entry.analysis.phases);assert.ok(Object.isFrozen(p)&&Object.isFrozen(p.phaseTotals.tick)&&Object.isFrozen(entry.analysis.requiredPermissions));
});

const dataProgram=(m:FixtureManifest,tick:readonly Operation[]=[]):FixtureProgram=>({id:m.id,version:m.version,fuel:64,start:[],tick,stop:[]});
test("fixture review describes changed pins, permissions, grants, budgets and membership deterministically",()=>{
    const original=[mode,world,ui,extra],before={config:multi,manifests:original,programs:original.map(m=>dataProgram(m))};
    const newWorld={...world,version:"1.2.4",permissions:["world.read","events.publish"] as const,budget:{...budget,eventsPerTick:3}};
    const newUi={...ui,dependencies:[{id:world.id,version:newWorld.version}]};
    const newMode={...mode,dependencies:[dep("ui"),{id:world.id,version:newWorld.version}]};
    const replacement=mkResource("replacement"),manifests=[newMode,newWorld,newUi,replacement];
    const after={config:{...multi,maxPlayers:64,gamemode:pick(newMode),resources:[pick(newWorld),pick(newUi),pick(replacement)],budget:{...multi.budget,eventsPerTick:9}},manifests,programs:manifests.map(m=>dataProgram(m))};
    const r=reviewFixtureChanges(before,after);
    assert.equal(r.configChanged,true);assert.equal(r.before.maxPlayers,128);assert.equal(r.after.maxPlayers,64);
    assert.deepEqual(r.packages.map(p=>[p.id,p.status]),[["extra","removed"],["game","changed"],["replacement","added"],["ui","changed"],["world","changed"]]);
    const w=r.packages[4];assert.equal(w.after?.version,"1.2.4");assert.equal(w.after?.budget.eventsPerTick,3);assert.deepEqual(w.permissions.added,["events.publish"]);assert.deepEqual(w.grants.added,["events.publish"]);assert.equal(w.programChanged,true);
    assert.deepEqual(r.packages[3].dependencies,{added:["world@1.2.4"],removed:["world@1.2.3"]});
    assert.equal(r.packages[3].programChanged,false);assert.equal(r.packages[0].after,null);assert.equal(r.packages[2].before,null);
    assert.deepEqual(reviewFixtureChanges(before,{...after,config:{...after.config,resources:[...after.config.resources].reverse()},manifests:[...manifests].reverse(),programs:[...after.programs].reverse()}),r);
});
test("fixture review distinguishes program-only, grant-only and unchanged data without approval",()=>{
    const before={config,manifests:[manifest],programs:[demo]};
    const same=reviewFixtureChanges(before,before);assert.equal(same.configChanged,false);assert.equal(same.packages[0].status,"unchanged");
    const changed=reviewFixtureChanges(before,{...before,programs:[{...demo,start:[{op:"set",slot:1,value:1n}]}]});
    assert.equal(changed.packages[0].status,"changed");assert.equal(changed.packages[0].manifestChanged,false);assert.equal(changed.packages[0].programChanged,true);assert.equal(changed.configChanged,false);
    const grants=reviewFixtureChanges(before,{...before,config:{...config,gamemode:{...config.gamemode,grants:[...config.gamemode.grants,"storage.read"]}}});
    assert.equal(grants.packages[0].status,"changed");assert.equal(grants.packages[0].programChanged,false);assert.deepEqual(grants.packages[0].grants.added,["storage.read"]);
    assert.ok(Object.isFrozen(grants)&&Object.isFrozen(grants.packages)&&Object.isFrozen(grants.packages[0].grants.added)&&Object.isFrozen(grants.packages[0].after?.budget));
    assert.doesNotThrow(()=>JSON.stringify(grants));
    assert.throws(()=>reviewFixtureChanges(before,{...before,programs:[]}),/set/);
    assert.throws(()=>reviewFixtureChanges({...before,manifests:[]},before),/set/);
});
test("fixture review bounds union of disjoint full selections",()=>{
    const make=(prefix:string)=>{
        const tiny={cpuUsPerTick:1,memoryKiB:1,eventsPerTick:0};
        const game={...mode,id:`${prefix}-game`,dependencies:[],budget:tiny};
        const resources=Array.from({length:63},(_,i)=>({...mkResource(`${prefix}-${i}`),budget:tiny}));
        const manifests=[game,...resources];
        return {config:{...multi,gamemode:pick(game),resources:resources.map(pick),budget:{cpuUsPerTick:64,memoryKiB:64,eventsPerTick:0}},manifests,programs:manifests.map(m=>dataProgram(m))};
    };
    const r=reviewFixtureChanges(make("old"),make("new"));assert.equal(r.packages.length,128);
    assert.equal(r.packages.filter(p=>p.status==="removed").length,64);assert.equal(r.packages.filter(p=>p.status==="added").length,64);
});
test("complete SDK plan is deterministic across package order and sums static phase work only",()=>{
    const manifests=[mode,world,ui,extra],programs=manifests.map(m=>dataProgram(m,[{op:"read-count",slot:0}]));
    const p=planFixturePrograms(multi,manifests,programs);
    assert.deepEqual(p.ordered.map(m=>m.id),["extra","world","ui","game"]);assert.deepEqual(p.phaseTotals.tick,{operations:4,outputs:0});
    assert.deepEqual(planFixturePrograms({...multi,resources:[...multi.resources].reverse()},[...manifests].reverse(),[...programs].reverse()),p);
    for(const e of p.ordered) {assert.equal(e.analysis.instructionCount,1);assert.deepEqual(e.analysis.requiredPermissions,["world.read"]);}
    assert.throws(()=>planFixturePrograms(multi,manifests,programs.slice(1)),/set/);
    assert.throws(()=>planFixturePrograms(multi,manifests,[programs[0],programs[1],programs[2],programs[2]]),/duplicate/);
    assert.throws(()=>planFixturePrograms(multi,manifests,[...programs.slice(0,3),{...programs[3],id:"unknown"}]),/pin/);
    assert.throws(()=>planFixturePrograms(multi,manifests,[...programs.slice(0,3),{...programs[3],version:"1.2.4"}]),/pin/);
});

test("complete SDK preflight rejects deterministic fuel/output quota faults in every phase and missing manifest permissions",()=>{
    for(const phase of ["start","tick","stop"] as const) {
        const empty={...demo,start:[],tick:[],stop:[],fuel:1};
        assert.throws(()=>planFixturePrograms(config,[manifest],[{...empty,[phase]:[{op:"set",slot:0,value:1n},{op:"add",slot:0,value:1n}]}]),/fuel/);
        const small={...manifest,budget:{...manifest.budget,eventsPerTick:1}};
        assert.throws(()=>planFixturePrograms(config,[small],[{...empty,fuel:2,[phase]:[{op:"emit",slot:0},{op:"ui",slot:1}]}]),/output budget/);
        const noUi={...manifest,permissions:["world.read","events.publish"] as const};
        assert.throws(()=>planFixturePrograms(config,[noUi],[{...empty,[phase]:[{op:"ui",slot:0}]}]),/permission not declared/);
    }
    // Extra operator grants do not substitute for requested manifest permissions.
    const readOnly={...manifest,permissions:["world.read"] as const};
    assert.throws(()=>planFixturePrograms(config,[readOnly],[demo]),/permission/);
    assert.throws(()=>planFixturePrograms(config,[manifest],[{...demo,stop:[{op:"set",slot:0,value:1n<<63n}]}]),/64-bit/);
    assert.throws(()=>planFixturePrograms(config,[manifest],[{...demo,tick:Array(2)}]),/register/);
});

test("complete SDK preflight honors exact boundaries and leaves native memory/arithmetic checks explicit",()=>{
    const noOutput={...manifest,budget:{...manifest.budget,eventsPerTick:0,memoryKiB:1}};
    const many:FixtureProgram={...demo,fuel:64,start:Array(64).fill({op:"set",slot:0,value:0n}),tick:Array(64).fill({op:"add",slot:0,value:1n}),stop:Array(64).fill({op:"read-count",slot:0})};
    const p=planFixturePrograms(config,[noOutput],[many]),a=p.ordered[0].analysis;
    assert.equal(a.instructionCount,192);assert.equal(a.declaredMemoryBytes,1024);assert.equal(a.nativeResidentCheck,"required");
    assert.deepEqual(p.phaseTotals.tick,{operations:64,outputs:0});
    const exact={...manifest,budget:{...manifest.budget,eventsPerTick:2}};
    assert.equal(planFixturePrograms(config,[exact],[demo]).phaseTotals.tick.outputs,2);
    assert.throws(()=>planFixturePrograms(config,[noOutput],[{...demo,start:[],tick:[{op:"emit",slot:0}]}]),/output budget/);
    // Arithmetic depends on evolving state; raw bounded program is not simulated or certified.
    assert.equal(planFixturePrograms(config,[manifest],[{...demo,start:[{op:"set",slot:1,value:(1n<<63n)-1n}]}]).ordered[0].analysis.nativeResidentCheck,"required");
    const tiny={cpuUsPerTick:1,memoryKiB:4,eventsPerTick:0},game={...mode,dependencies:[],budget:tiny};
    const resources=Array.from({length:63},(_,i)=>({...mkResource(`r-${i}`),budget:tiny}));
    const full={...multi,gamemode:pick(game),resources:resources.map(pick),budget:{cpuUsPerTick:64,memoryKiB:256,eventsPerTick:0}};
    const all=[game,...resources];const fullPlan=planFixturePrograms(full,all,all.map(m=>dataProgram(m,Array(64).fill({op:"read-count",slot:0}))));
    assert.equal(fullPlan.ordered.length,64);assert.equal(fullPlan.phaseTotals.tick.operations,4096);assert.equal(fullPlan.phaseTotals.tick.outputs,0);
});
