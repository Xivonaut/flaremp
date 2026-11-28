import { encodeFixtureProgram, type FixtureProgram } from "../../sdk/fixture/index.ts";
import { planFixtureMetadata,type FixtureManifest,type FixtureConfig } from "../../sdk/fixture/metadata.ts";
import { planFixturePrograms } from "../../sdk/fixture/program-plan.ts";

// Completely original, synthetic demo. This authoring module runs locally only.
export const demo = {
    id: "sdk-demo",
    version: "0.1.0",
    fuel: 4,
    start: [{ op: "set", slot: 1, value: 0n }],
    tick: [
        { op: "read-count", slot: 0 },
        { op: "emit", slot: 0 },
        { op: "add", slot: 1, value: 1n },
        { op: "ui", slot: 1 },
    ],
    stop: [],
} as const satisfies FixtureProgram;

export const programText = encodeFixtureProgram(demo);

export const manifest={id:demo.id,version:demo.version,kind:"gamemode",dependencies:[],permissions:["world.read","events.publish","ui.publish"],
    budget:{cpuUsPerTick:500,memoryKiB:1024,eventsPerTick:8}} as const satisfies FixtureManifest;
export const config={name:"FLAREMP SDK fixture",maxPlayers:8,gamemode:{id:demo.id,version:demo.version,grants:manifest.permissions},resources:[],
    budget:{cpuUsPerTick:1000,memoryKiB:4096,eventsPerTick:16}} as const satisfies FixtureConfig;
export const metadataPlan=planFixtureMetadata(config,[manifest]);
export const programPlan=planFixturePrograms(config,[manifest],[demo]);
