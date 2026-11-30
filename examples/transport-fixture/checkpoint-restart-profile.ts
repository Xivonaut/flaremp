/** Original finite owned-process checkpoint profile, not production recovery. */
import { runCheckpointRestartFixture, runPopulationRestartFixture } from "../../sdk/fixture/checkpoint-restart.ts";
const binary = process.env.FLARE_CHECKPOINT_RESTART_BIN;
const [raw, ...extra] = process.argv.slice(2);
const population = extra.length === 1 && extra[0] === "--population";
if (!binary || !raw || (extra.length && !population) || !/^\d+$/.test(raw)) throw new Error("set FLARE_CHECKPOINT_RESTART_BIN and pass ENTITY_COUNT or PLAYER_COUNT --population");
const report = await (population ? runPopulationRestartFixture : runCheckpointRestartFixture)(binary, Number(raw));
console.log(JSON.stringify(report));
