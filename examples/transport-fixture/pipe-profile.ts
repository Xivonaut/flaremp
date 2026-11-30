/** Original finite process/pipe fixture, not a network benchmark. */
import { runPipeFixture } from "../../sdk/fixture/pipe-transport.ts";

const [rawTicks, ...extra] = process.argv.slice(2);
const server = process.env.FLARE_SERVER_FIXTURE_BIN;
const client = process.env.FLARE_CLIENT_FIXTURE_BIN;
if (!server || !client || !rawTicks || extra.length || !/^\d+$/.test(rawTicks)) {
    throw new Error("set exact built FLARE_SERVER_FIXTURE_BIN and FLARE_CLIENT_FIXTURE_BIN; pass TICKS");
}
const result = await runPipeFixture(server, client, Number(rawTicks));
console.log(`local process pipe fixture ticks=${result.ticks} full=${result.full} delta=${result.delta} client_bytes=${result.clientBytes} server_bytes=${result.serverBytes} elapsed_ms=${result.elapsedMs.toFixed(3)} (unpaced, not network latency)`);
