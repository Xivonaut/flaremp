import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { test } from "node:test";
import { encodeFixtureProgram, type FixtureProgram, type Operation } from "./index.ts";
import { demo, programText,manifest,config,metadataPlan } from "../../examples/sdk-fixture/author.ts";
import { encodeFixtureConfig,encodeFixtureManifest,planFixtureMetadata,MAX_FIXTURE_CONFIG_BYTES,MAX_FIXTURE_MANIFEST_BYTES,type FixtureManifest,type FixtureConfig,type FixturePermission } from "./metadata.ts";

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
    for(const maxPlayers of [0,129,1.5]) assert.throws(()=>encodeFixtureConfig({...config,maxPlayers}),/players/);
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
