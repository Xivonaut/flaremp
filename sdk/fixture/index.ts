/** Internal authoring SDK for original local data-only fixture programs (SDK 1). */
export const SDK_VERSION = 1 as const;
export const PROGRAM_FORMAT = 1 as const;
export const MAX_OPERATIONS = 64;
export const MAX_PROGRAM_BYTES = 8192;
export type Register = 0 | 1 | 2 | 3 | 4 | 5 | 6 | 7 | 8 | 9 | 10 | 11 | 12 | 13 | 14 | 15;

export type Operation =
    | { readonly op: "set" | "add"; readonly slot: Register; readonly value: bigint }
    | { readonly op: "read-count" | "emit" | "ui"; readonly slot: Register };

export interface FixtureProgram {
    readonly id: string;
    readonly version: string;
    readonly fuel: number;
    readonly start: readonly Operation[];
    readonly tick: readonly Operation[];
    readonly stop: readonly Operation[];
}

export function validateResourceId(id: string): void {
    if (typeof id !== "string" || !/^[a-z][a-z0-9-]{0,47}$/u.test(id) || /[^a-z0-9-]/u.test(id)
        || /^(con|prn|aux|nul|com[0-9]|lpt[0-9])$/u.test(id)) {
        throw new RangeError("invalid portable resource id");
    }
}

export function validatePackageVersion(version: string): void {
    if (typeof version !== "string") throw new RangeError("invalid version");
    const parts = version.split(".");
    if (parts.length !== 3 || parts.some((part) => !/^(0|[1-9][0-9]{0,9})$/u.test(part)
        || /[^0-9]/u.test(part) || Number(part) > 0xffff_ffff)) {
        throw new RangeError("invalid canonical package version");
    }
}

function encodeOperation(operation: Operation): string {
    if (typeof operation !== "object" || operation === null || !Number.isInteger(operation.slot)
        || operation.slot < 0 || operation.slot > 15) {
        throw new RangeError("invalid register");
    }
    switch (operation.op) {
        case "set":
        case "add":
            if (typeof operation.value !== "bigint" || operation.value < -(1n << 63n)
                || operation.value > (1n << 63n) - 1n) {
                throw new RangeError("expected signed 64-bit bigint");
            }
            return `${operation.op}:${operation.slot}:${operation.value}`;
        case "read-count":
        case "emit":
        case "ui":
            return `${operation.op}:${operation.slot}`;
        default:
            throw new RangeError("unsupported fixture operation");
    }
}

function encodePhase(phase: readonly Operation[]): string {
    if (!Array.isArray(phase) || phase.length > MAX_OPERATIONS) throw new RangeError("phase exceeds operation limit");
    // Array.from visits sparse slots too; missing operations are invalid.
    return Array.from(phase, encodeOperation).join(",");
}

/** Produces only ASCII data, never JavaScript, bytecode or an executable path. */
export function encodeFixtureProgram(program: FixtureProgram): string {
    validateResourceId(program.id);
    validatePackageVersion(program.version);
    if (!Number.isInteger(program.fuel) || program.fuel < 1 || program.fuel > MAX_OPERATIONS) {
        throw new RangeError("invalid phase fuel");
    }
    const encoded = [
        `format=${PROGRAM_FORMAT}`,
        `sdk=${SDK_VERSION}`,
        `id=${program.id}`,
        `version=${program.version}`,
        `fuel=${program.fuel}`,
        `start=${encodePhase(program.start)}`,
        `tick=${encodePhase(program.tick)}`,
        `stop=${encodePhase(program.stop)}`,
        "",
    ].join("\n");
    if (encoded.length > MAX_PROGRAM_BYTES) throw new RangeError("program exceeds byte limit");
    return encoded;
}
