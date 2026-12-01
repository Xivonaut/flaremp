import assert from "node:assert/strict";
import {generateKeyPairSync,sign} from "node:crypto";
import {mkdtempSync,readFileSync,rmSync,writeFileSync} from "node:fs";
import {tmpdir} from "node:os";
import {join} from "node:path";
import {config,manifest,demo} from "./author.ts";
import {createAuthoredFixtureReviewEvidence,encodeSignedFixtureLock,verifySignedAuthoredFixtureReview} from "../../sdk/fixture/bundle.ts";

const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:16}};
const pin={id:"synthetic-review",revision:2};
const evidence=createAuthoredFixtureReviewEvidence(before,after,pin);
// Original fixture only: simulate independent operator review and signing with an ephemeral test key.
const retainedDigest=evidence.digest,{publicKey,privateKey}=generateKeyPairSync("ed25519");
const root=mkdtempSync(join(tmpdir(),"flare-review-evidence-"));
try {
    const approved=join(root,"approved.fll");writeFileSync(approved,evidence.afterLock,{flag:"wx"});
    const signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(approved)),privateKey);
    const verified=verifySignedAuthoredFixtureReview(before,after,pin,retainedDigest,approved,signature,publicKey);
    assert.equal(verified.evidence.report.after.maxPlayers,16);assert.equal(verified.verification.files,3);
    assert.equal(verified.evidence.digest,retainedDigest);
    console.log(JSON.stringify({demo:true,digest:retainedDigest,reviewBytes:Buffer.byteLength(JSON.stringify(evidence)),target:pin,verification:verified.verification,staged:false}));
} finally {rmSync(root,{recursive:true,force:true});}
