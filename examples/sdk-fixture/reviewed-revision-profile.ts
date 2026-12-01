import assert from "node:assert/strict";
import {generateKeyPairSync,sign} from "node:crypto";
import {mkdtempSync,mkdirSync,readFileSync,rmSync,writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {config,manifest,demo} from "./author.ts";
import {createAuthoredFixtureReviewEvidence,encodeSignedFixtureLock} from "../../sdk/fixture/bundle.ts";
import {LocalFixtureRevisions} from "../../sdk/fixture/bundle-revisions.ts";

const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:16}};
const id="synthetic-reviewed",evidence=createAuthoredFixtureReviewEvidence(before,after,{id,revision:2});
// Ephemeral original test key and explicit simulated approval, not production signing.
const {publicKey,privateKey}=generateKeyPairSync("ed25519"),root=mkdtempSync(join(tmpdir(),"flare-reviewed-revision-"));
try {
    const out=join(root,"out"),base=join(root,"base.fll"),next=join(root,"next.fll");mkdirSync(out);
    writeFileSync(base,evidence.beforeLock,{flag:"wx"});writeFileSync(next,evidence.afterLock,{flag:"wx"});
    const signed=(revision:number,path:string)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(path)),privateKey);
    const owner=new LocalFixtureRevisions(out,id,publicKey,2);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],base,signed(1,base),1));
    const ticket=owner.prepareReviewedAuthored(first,before,after,evidence.digest,next,signed(2,next),2);
    assert.equal(owner.selection(),first);owner.promote(ticket);assert.equal(owner.selection(),ticket);
    const checkpoint=join(root,"checkpoint.json"),digest=owner.saveCheckpoint(checkpoint);
    const restored=LocalFixtureRevisions.restoreCheckpoint(checkpoint,digest,out,id,publicKey);
    assert.deepEqual(restored.rollback(2),first);assert.equal(restored.stats().highestPromoted,2);
    assert.deepEqual(restored.reviewHistory(),[{prepareIndex:2,revision:2,baselineRevision:1,digest:evidence.digest,outcome:"promoted"}]);
    console.log(JSON.stringify({demo:true,reviewDigest:evidence.digest,selected:restored.stats().current,highestPromoted:restored.stats().highestPromoted,stages:restored.stats().staged,checkpointBytes:readFileSync(checkpoint).length,reviewAudit:restored.reviewHistory(),activated:false}));
} finally {rmSync(root,{recursive:true,force:true});}
