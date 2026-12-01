/** Local original fixture signature profile. Ephemeral key only; no installation or execution. */
import { readFileSync, mkdtempSync, rmSync } from "node:fs";
import { generateKeyPairSync, sign } from "node:crypto";
import { fileURLToPath } from "node:url";
import { join } from "node:path";
import { tmpdir } from "node:os";
import assert from "node:assert/strict";
import { encodeSignedFixtureLock, verifySignedFixture, verifyFixture } from "../../sdk/fixture/bundle.ts";
import { LocalFixtureRevisions } from "../../sdk/fixture/bundle-revisions.ts";

const root = fileURLToPath(new URL("./",import.meta.url));
const lock = join(root,"fixture.fll");
const pin = {id:"sdk-fixture",revision:1};
const {publicKey,privateKey} = generateKeyPairSync("ed25519");
const payload = encodeSignedFixtureLock(pin,readFileSync(lock));
const signature = sign(null,payload,privateKey);
const expected = verifyFixture(root,lock);
const samples: number[] = [];
for(let i=0;i<100;i++) {
    const start = performance.now();
    const result = verifySignedFixture(root,lock,signature,publicKey,pin);
    samples.push(performance.now()-start);
    assert.deepEqual(result,expected);
}
samples.sort((a,b)=>a-b);
console.log(JSON.stringify({
    samples:samples.length, signedPayloadBytes:payload.length, ...expected,
    p50Ms:Number(samples[49].toFixed(3)),p95Ms:Number(samples[94].toFixed(3)),p99Ms:Number(samples[98].toFixed(3)),
}));

const stageRoot=mkdtempSync(join(tmpdir(),"flare-signed-revision-profile-"));
try {
    const revisions=new LocalFixtureRevisions(stageRoot,pin.id,publicKey,2);
    const first=revisions.prepare(root,lock,signature,1);
    revisions.promote(first);
    const secondSignature=sign(null,encodeSignedFixtureLock({...pin,revision:2},readFileSync(lock)),privateKey);
    const second=revisions.prepare(root,lock,secondSignature,2);
    revisions.promote(second);
    assert.equal(revisions.selection(),second);
    const checkpoint=join(stageRoot,"revision-checkpoint.json");
    const checkpointStart=performance.now();
    const checkpointPin=revisions.saveCheckpoint(checkpoint);
    const saveMs=performance.now()-checkpointStart;
    const restoreStart=performance.now();
    const restored=LocalFixtureRevisions.restoreCheckpoint(checkpoint,checkpointPin,stageRoot,pin.id,publicKey);
    const restoreMs=performance.now()-restoreStart;
    assert.deepEqual(restored.selection(),second);
    const start=performance.now();
    assert.deepEqual(restored.rollback(2),first);
    const rollbackMs=performance.now()-start;
    assert.deepEqual(restored.selection(),first);
    assert.deepEqual(restored.stats(),{current:1,previous:null,pending:null,highestPromoted:2,staged:2});
    console.log(JSON.stringify({localRevisionSelection:restored.stats(),events:restored.history().length,
        checkpointBytes:readFileSync(checkpoint).length,saveMs:Number(saveMs.toFixed(3)),restoreMs:Number(restoreMs.toFixed(3)),rollbackMs:Number(rollbackMs.toFixed(3))}));
} finally { rmSync(stageRoot,{recursive:true,force:true}); }
