/** Original finite process/pipe fixture, not a network benchmark. */
import { runPipeFixture, runPipeReconnectFixture, runPipeCrashFixture, runPipeInputCutFixture } from "../../sdk/fixture/pipe-transport.ts";

const [rawTicks, rawSecond, mode, ...extra] = process.argv.slice(2);
const server = process.env.FLARE_SERVER_FIXTURE_BIN;
const client = process.env.FLARE_CLIENT_FIXTURE_BIN;
if (!server || !client || !rawTicks || extra.length || !/^\d+$/.test(rawTicks) || (rawSecond !== undefined && !/^\d+$/.test(rawSecond)) || (mode !== undefined && mode !== "--hard-stop" && mode !== "--input-cut")) {
    throw new Error("set exact built FLARE_SERVER_FIXTURE_BIN and FLARE_CLIENT_FIXTURE_BIN; pass TICKS or FIRST SECOND [--hard-stop | --input-cut]");
}
const result = rawSecond === undefined
    ? await runPipeFixture(server, client, Number(rawTicks))
    : mode === "--hard-stop" ? await runPipeCrashFixture(server, client, Number(rawTicks), Number(rawSecond))
        : mode === "--input-cut" ? await runPipeInputCutFixture(server, client, Number(rawTicks), Number(rawSecond))
        : await runPipeReconnectFixture(server, client, Number(rawTicks), Number(rawSecond));
console.log(`local process pipe fixture ticks=${result.ticks} clients=${result.clientProcesses} forced_stops=${result.forcedStops} full=${result.full} delta=${result.delta} client_views=${result.clientViewsApplied} withheld_bytes=${result.withheldSnapshotBytes} client_bytes=${result.clientBytes} server_bytes=${result.serverBytes} elapsed_ms=${result.elapsedMs.toFixed(3)} (unpaced, not network latency)`);
