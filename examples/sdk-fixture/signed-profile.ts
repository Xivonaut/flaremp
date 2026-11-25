/** Local original fixture signature profile. Ephemeral key only; no installation or execution. */
import { readFileSync } from "node:fs";
import { generateKeyPairSync, sign } from "node:crypto";
import { fileURLToPath } from "node:url";
import { join } from "node:path";
import assert from "node:assert/strict";
import { encodeSignedFixtureLock, verifySignedFixture, verifyFixture } from "../../sdk/fixture/bundle.ts";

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
