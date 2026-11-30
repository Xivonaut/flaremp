/** Original finite owned-process checkpoint profile, not production recovery. */
import { runCheckpointRestartFixture } from "../../sdk/fixture/checkpoint-restart.ts";
const binary = process.env.FLARE_CHECKPOINT_RESTART_BIN;
const [raw, ...extra] = process.argv.slice(2);
if (!binary || !raw || extra.length || !/^\d+$/.test(raw)) throw new Error("set FLARE_CHECKPOINT_RESTART_BIN and pass ENTITY_COUNT");
const report = await runCheckpointRestartFixture(binary, Number(raw));
console.log(JSON.stringify(report));
