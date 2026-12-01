/** Original signed authored staging smoke; ephemeral local test key and reviewed candidate only. */
import assert from "node:assert/strict";
import { generateKeyPairSync,sign } from "node:crypto";
import { mkdtempSync,mkdirSync,rmSync,writeFileSync,readFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { config,manifest,demo } from "./author.ts";
import { createAuthoredFixtureLock,verifyAuthoredFixture,stageSignedAuthoredFixture,encodeSignedFixtureLock,verifySignedFixture } from "../../sdk/fixture/bundle.ts";
import { LocalFixtureRevisions } from "../../sdk/fixture/bundle-revisions.ts";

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
    const revisionRoot=join(root,"revisions");mkdirSync(revisionRoot);
    const owner=new LocalFixtureRevisions(revisionRoot,pin.id,publicKey,2);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],lockPath,signature,1));
    const newer={...config,maxPlayers:9},nextLock=join(root,"reviewed-v2.fll");writeFileSync(nextLock,createAuthoredFixtureLock(newer,[manifest],[demo]),{flag:"wx"});
    const nextSignature=sign(null,encodeSignedFixtureLock({...pin,revision:2},readFileSync(nextLock)),privateKey);
    owner.promote(owner.prepareAuthored(newer,[manifest],[demo],nextLock,nextSignature,2));
    const checkpoint=join(root,"checkpoint.json"),digest=owner.saveCheckpoint(checkpoint);
    const restored=LocalFixtureRevisions.restoreCheckpoint(checkpoint,digest,revisionRoot,pin.id,publicKey);
    assert.deepEqual(restored.rollback(2),first);assert.deepEqual(restored.stats(),{current:1,previous:null,pending:null,highestPromoted:2,staged:2});
    console.log(`authored_fixture_revision current=${restored.stats().current} high_water=${restored.stats().highestPromoted} stages=${restored.stats().staged} checkpoint_bytes=${readFileSync(checkpoint).length}; local selection only`);
} finally {rmSync(root,{recursive:true,force:true});}
