/** Original signed authored staging smoke; ephemeral local test key and reviewed candidate only. */
import assert from "node:assert/strict";
import { generateKeyPairSync,sign } from "node:crypto";
import { mkdtempSync,mkdirSync,rmSync,writeFileSync,readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { config,manifest,demo } from "./author.ts";
import { createAuthoredFixtureLock,verifyAuthoredFixture,stageSignedAuthoredFixture,encodeSignedFixtureLock,verifySignedFixture } from "../../sdk/fixture/bundle.ts";

const root=mkdtempSync(join(tmpdir(),"flare-authored-stage-"));
try {
    const lockPath=join(root,"reviewed.fll"),out=join(root,"out");mkdirSync(out);
    // Synthetic profile explicitly uses the generated candidate as its test approval; not production trust.
    const lock=createAuthoredFixtureLock(config,[manifest],[demo]);writeFileSync(lockPath,lock,{flag:"wx"});
    const summary=verifyAuthoredFixture(config,[manifest],[demo],lockPath),pin={id:"authored-demo",revision:1};
    const {publicKey,privateKey}=generateKeyPairSync("ed25519"),signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(lockPath)),privateKey);
    const stage=stageSignedAuthoredFixture(config,[manifest],[demo],lockPath,out,signature,publicKey,pin);
    const verified=verifySignedFixture(stage,join(stage,"fixture.fll"),signature,publicKey,pin);assert.deepEqual(verified,summary);
    console.log(`authored_fixture signed_local_stage files=${verified.files} source_bytes=${verified.bytes} lock_bytes=${Buffer.byteLength(lock)} signature_bytes=${signature.length}; synthetic only, no activation`);
} finally {rmSync(root,{recursive:true,force:true});}
