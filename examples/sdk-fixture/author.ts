import { encodeFixtureProgram, type FixtureProgram } from "../../sdk/fixture/index.ts";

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
