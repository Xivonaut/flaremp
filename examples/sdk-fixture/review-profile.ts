import assert from "node:assert/strict";
import {config,manifest,demo} from "./author.ts";
import {reviewFixtureChanges} from "../../sdk/fixture/program-review.ts";

const before={config,manifests:[manifest],programs:[demo]};
const next={...manifest,version:"0.1.1",permissions:[...manifest.permissions,"storage.read"] as const};
const review=reviewFixtureChanges(before,{config:{...config,maxPlayers:16,gamemode:{id:next.id,version:next.version,grants:next.permissions}},
    manifests:[next],programs:[{...demo,version:next.version}]});
assert.equal(review.packages[0].status,"changed");
assert.deepEqual(review.packages[0].permissions.added,["storage.read"]);
assert.equal(review.after.maxPlayers,16);
console.log(JSON.stringify(review,null,2));
