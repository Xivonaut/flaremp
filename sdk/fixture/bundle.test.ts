import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { test, type TestContext } from "node:test";
import { createFixtureLock, stageVerifiedFixture, verifyFixture, encodeSignedFixtureLock, verifySignedFixture, stageSignedFixture,
    createAuthoredFixtureLock,verifyAuthoredFixture,stageVerifiedAuthoredFixture,stageSignedAuthoredFixture,
    createAuthoredFixtureReviewEvidence,verifySignedAuthoredFixtureReview } from "./bundle.ts";
import { LocalFixtureRevisions, MAX_STAGED_REVISIONS, MAX_REVISION_CHECKPOINT_BYTES } from "./bundle-revisions.ts";
import { config,manifest,demo,programPlan } from "../../examples/sdk-fixture/author.ts";
import type { FixtureConfig,FixtureManifest } from "./metadata.ts";
import type { FixtureProgram } from "./index.ts";

const example = fileURLToPath(new URL("../../examples/sdk-fixture/", import.meta.url));
const inputs = ["server.flare", "resources/sdk-demo.flare", "programs/sdk-demo.flp", "fixture.fll"] as const;
function setup(t: TestContext) {
    const root = mkdtempSync(join(tmpdir(), "flare-bundle-test-"));
    t.after(() => rmSync(root, { recursive: true, force: true }));
    const source = join(root, "source");
    const out = join(root, "out");
    mkdirSync(join(source, "resources"), { recursive: true });
    mkdirSync(join(source, "programs"));
    mkdirSync(out);
    for (const path of inputs) copyFileSync(join(example, path), join(source, path));
    return { root, source, out, lock: join(source, "fixture.fll") };
}

test("checked-in SHA-256 lock matches the exact original fixture bytes", () => {
    const lock = join(example, "fixture.fll");
    assert.equal(createFixtureLock(example), readFileSync(lock, "utf8"));
    const expectedBytes = inputs.slice(0, 3).reduce((sum, path) => sum + readFileSync(join(example, path)).length, 0);
    assert.deepEqual(verifyFixture(example, lock), { files: 3, bytes: expectedBytes });
});

test("authored fixture stages canonical bytes only against an independently retained reviewed lock",t=>{
    const {root,out,source,lock}=setup(t);const candidate=createAuthoredFixtureLock(config,[manifest],[demo]);
    const approved=join(root,"authored.fll");writeFileSync(approved,candidate,{flag:"wx"});
    assert.notEqual(candidate,readFileSync(lock,"utf8")); // Canonical config intentionally omits original comment.
    assert.throws(()=>stageVerifiedAuthoredFixture(config,[manifest],[demo],lock,out),/lock mismatch/);
    assert.deepEqual(readdirSync(out),[]);
    const summary=verifyAuthoredFixture(config,[manifest],[demo],approved);assert.equal(summary.files,3);
    const first=stageVerifiedAuthoredFixture(config,[manifest],[demo],approved,out),second=stageVerifiedAuthoredFixture(config,[manifest],[demo],approved,out);
    assert.notEqual(first,second);assert.equal(readFileSync(join(first,"server.flare"),"utf8"),programPlan.configText);
    assert.equal(readFileSync(join(first,"resources/sdk-demo.flare"),"utf8"),programPlan.ordered[0].manifestText);
    assert.equal(readFileSync(join(first,"programs/sdk-demo.flp"),"utf8"),programPlan.ordered[0].programText);
    assert.equal(createFixtureLock(first),candidate);assert.deepEqual(verifyFixture(first,join(first,"fixture.fll")),summary);
    assert.deepEqual(verifyFixture(second,join(second,"fixture.fll")),summary);assert.equal(createFixtureLock(source),readFileSync(lock,"utf8"));
    assert.throws(()=>stageVerifiedAuthoredFixture({...config,maxPlayers:9},[manifest],[demo],approved,out),/lock mismatch/);
    assert.throws(()=>stageVerifiedAuthoredFixture(config,[manifest],[{...demo,fuel:1}],approved,out),/fuel/);
    assert.throws(()=>stageVerifiedAuthoredFixture(config,[manifest],[],approved,out),/set/);
    assert.equal(readdirSync(out).length,2);assert.deepEqual(verifyFixture(first,join(first,"fixture.fll")),summary);
});

test("authored signed stage verifies independent key/signature/pin and exact canonical bytes before publication",t=>{
    const {root,out}=setup(t);const approved=join(root,"authored.fll");
    writeFileSync(approved,createAuthoredFixtureLock(config,[manifest],[demo]),{flag:"wx"});
    const pin={id:"authored-demo",revision:1},{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(approved)),privateKey);
    assert.throws(()=>stageSignedAuthoredFixture(config,[manifest],[demo],approved,out,signature,publicKey,{...pin,revision:2}),/signature/);
    assert.throws(()=>stageSignedAuthoredFixture(config,[manifest],[demo],approved,out,Buffer.alloc(63),publicKey,pin),/bounds/);
    assert.throws(()=>stageSignedAuthoredFixture(config,[manifest],[demo],approved,out,signature,generateKeyPairSync("ed25519").publicKey,pin),/signature/);
    assert.throws(()=>stageSignedAuthoredFixture({...config,maxPlayers:9},[manifest],[demo],approved,out,signature,publicKey,pin),/lock mismatch/);
    assert.deepEqual(readdirSync(out),[]);
    const stage=stageSignedAuthoredFixture(config,[manifest],[demo],approved,out,signature,publicKey,pin);
    assert.deepEqual(verifySignedFixture(stage,join(stage,"fixture.fll"),signature,publicKey,pin),verifyAuthoredFixture(config,[manifest],[demo],approved));
    writeFileSync(approved,createAuthoredFixtureLock({...config,maxPlayers:9},[manifest],[demo]));
    assert.throws(()=>stageSignedAuthoredFixture({...config,maxPlayers:9},[manifest],[demo],approved,out,signature,publicKey,pin),/signature/);
    assert.equal(readdirSync(out).length,1);assert.equal(verifySignedFixture(stage,join(stage,"fixture.fll"),signature,publicKey,pin).files,3);
});

test("authored lock order is lexicographic independent of dependency order and matches staged disk verifier",t=>{
    const {root,out}=setup(t);
    const b={cpuUsPerTick:1,memoryKiB:4,eventsPerTick:0};
    const z:FixtureManifest={id:"z-world",version:"1.0.0",kind:"resource",dependencies:[],permissions:[],budget:b};
    const a:FixtureManifest={...z,id:"a-ui",dependencies:[{id:z.id,version:z.version}]};
    const gm:FixtureManifest={...z,id:"game",kind:"gamemode",dependencies:[{id:a.id,version:a.version}]};
    const sel=(m:FixtureManifest)=>({id:m.id,version:m.version,grants:[]});
    const c:FixtureConfig={name:"Original multi",maxPlayers:8,gamemode:sel(gm),resources:[sel(z),sel(a)],budget:{cpuUsPerTick:3,memoryKiB:12,eventsPerTick:0}};
    const p=(m:FixtureManifest):FixtureProgram=>({id:m.id,version:m.version,fuel:1,start:[],tick:[],stop:[]});
    const lock=createAuthoredFixtureLock(c,[gm,z,a],[p(gm),p(a),p(z)]);
    assert.equal(lock,createAuthoredFixtureLock({...c,resources:[...c.resources].reverse()},[a,z,gm],[p(z),p(gm),p(a)]));
    assert.deepEqual(lock.trimEnd().split("\n").slice(2).map(l=>l.split("=")[0]),["config","resource.a-ui","program.a-ui","resource.game","program.game","resource.z-world","program.z-world"]);
    const approved=join(root,"multi.fll");writeFileSync(approved,lock,{flag:"wx"});
    const stage=stageVerifiedAuthoredFixture(c,[gm,z,a],[p(gm),p(a),p(z)],approved,out);
    assert.equal(createFixtureLock(stage),lock);assert.equal(verifyFixture(stage,join(stage,"fixture.fll")).files,7);
    const before={config:c,manifests:[gm,z,a],programs:[p(gm),p(a),p(z)]};
    const reordered={config:{...c,resources:[...c.resources].reverse()},manifests:[a,z,gm],programs:[p(z),p(gm),p(a)]};
    const pin={id:"ordered",revision:2},evidence=createAuthoredFixtureReviewEvidence(before,reordered,pin);
    assert.equal(evidence.beforeLock,lock);assert.equal(evidence.afterLock,lock);
    assert.deepEqual(evidence,createAuthoredFixtureReviewEvidence(reordered,before,pin));
});

test("review evidence commits both exact authored locks, target pin and semantic report deterministically",()=>{
    const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:9}};
    const pin={id:"review-demo",revision:2},evidence=createAuthoredFixtureReviewEvidence(before,after,pin);
    assert.equal(evidence.beforeLock,createAuthoredFixtureLock(config,[manifest],[demo]));
    assert.equal(evidence.afterLock,createAuthoredFixtureLock(after.config,[manifest],[demo]));
    assert.notEqual(evidence.beforeLock,evidence.afterLock);assert.equal(evidence.report.configChanged,true);
    const {digest,...body}=evidence;
    assert.equal(digest,createHash("sha256").update("FLARE-FIXTURE-REVIEW/1\n").update(JSON.stringify(body)).digest("hex"));
    assert.deepEqual(createAuthoredFixtureReviewEvidence(before,after,pin),evidence);
    assert.notEqual(createAuthoredFixtureReviewEvidence(after,before,pin).digest,digest);
    assert.notEqual(createAuthoredFixtureReviewEvidence(before,after,{...pin,revision:3}).digest,digest);
    assert.notEqual(createAuthoredFixtureReviewEvidence(before,after,{...pin,id:"another"}).digest,digest);
    const sameCounts={...after,programs:[{...demo,start:[{op:"set",slot:1,value:1n}] as const}]};
    const changed=createAuthoredFixtureReviewEvidence(before,sameCounts,pin);
    assert.deepEqual(changed.report.after.phaseTotals,evidence.report.after.phaseTotals);assert.notEqual(changed.afterLock,evidence.afterLock);assert.notEqual(changed.digest,digest);
    assert.ok(Object.isFrozen(evidence)&&Object.isFrozen(evidence.target)&&Object.isFrozen(evidence.report.packages));
    assert.throws(()=>createAuthoredFixtureReviewEvidence(before,after,{...pin,revision:0}),/revision/);
    assert.throws(()=>createAuthoredFixtureReviewEvidence(before,{...after,programs:[]},pin),/set/);
});

test("signed review verification needs independent digest, correct baseline and exact candidate signature without staging",t=>{
    const {root,out}=setup(t),before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:9}};
    const pin={id:"review-demo",revision:2},evidence=createAuthoredFixtureReviewEvidence(before,after,pin);
    const approved=join(root,"reviewed.fll"),{publicKey,privateKey}=generateKeyPairSync("ed25519");
    writeFileSync(approved,evidence.afterLock,{flag:"wx"});
    const signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(approved)),privateKey);
    const verifyReview=(digest:string=evidence.digest)=>verifySignedAuthoredFixtureReview(before,after,pin,digest,approved,signature,publicKey);
    const result=verifyReview();assert.deepEqual(result.evidence,evidence);assert.deepEqual(result.verification,verifyAuthoredFixture(after.config,after.manifests,after.programs,approved));
    assert.ok(Object.isFrozen(result)&&Object.isFrozen(result.verification));assert.deepEqual(readdirSync(out),[]);
    for(const bad of ["",evidence.digest.toUpperCase(),"f".repeat(65),evidence.digest+"\n"]) assert.throws(()=>verifyReview(bad),/digest rejected/);
    assert.throws(()=>verifyReview("0".repeat(64)),/digest mismatch/);
    assert.throws(()=>verifySignedAuthoredFixtureReview({...before,config:{...config,maxPlayers:7}},after,pin,evidence.digest,approved,signature,publicKey),/digest mismatch/);
    assert.throws(()=>verifySignedAuthoredFixtureReview(before,{...after,config:{...config,maxPlayers:10}},pin,evidence.digest,approved,signature,publicKey),/digest mismatch/);
    assert.throws(()=>verifySignedAuthoredFixtureReview(before,after,{...pin,revision:3},evidence.digest,approved,signature,publicKey),/signature/);
    const wrongSignature=Buffer.from(signature);wrongSignature[0]^=1;
    assert.throws(()=>verifySignedAuthoredFixtureReview(before,after,pin,evidence.digest,approved,wrongSignature,publicKey),/signature/);
    assert.throws(()=>verifySignedAuthoredFixtureReview(before,after,pin,evidence.digest,approved,signature,generateKeyPairSync("ed25519").publicKey),/signature/);
    // Even a correctly signed different lock is not the reviewed candidate.
    writeFileSync(approved,evidence.beforeLock);const different=sign(null,encodeSignedFixtureLock(pin,readFileSync(approved)),privateKey);
    assert.throws(()=>verifySignedAuthoredFixtureReview(before,after,pin,evidence.digest,approved,different,publicKey),/lock mismatch/);
    assert.deepEqual(readdirSync(out),[]);assert.equal(readFileSync(approved,"utf8"),evidence.beforeLock);
});

test("review evidence remains bounded at two disjoint full authored selections",()=>{
    const make=(prefix:string)=>{
        const budget={cpuUsPerTick:1,memoryKiB:4,eventsPerTick:0};
        const manifests:FixtureManifest[]=Array.from({length:64},(_,i)=>({id:`${prefix}-${String(i).padStart(2,"0")}${"x".repeat(42)}`,version:"4294967295.4294967295.4294967295",kind:i===0?"gamemode":"resource",dependencies:[],permissions:[],budget}));
        const pick=(m:FixtureManifest)=>({id:m.id,version:m.version,grants:[]});
        const config:FixtureConfig={name:"Synthetic maximum",maxPlayers:128,gamemode:pick(manifests[0]),resources:manifests.slice(1).map(pick),budget:{cpuUsPerTick:64,memoryKiB:256,eventsPerTick:0}};
        const programs:FixtureProgram[]=manifests.map(m=>({id:m.id,version:m.version,fuel:1,start:[],tick:[],stop:[]}));
        return {config,manifests,programs};
    };
    const old=make("a"),next=make("b"),pin={id:"full",revision:2};
    const e=createAuthoredFixtureReviewEvidence(old,next,pin);
    assert.equal(e.report.packages.length,128);
    assert.equal(e.beforeLock.split("\n").length,132);assert.equal(e.afterLock.split("\n").length,132);
    assert.ok(Buffer.byteLength(e.beforeLock)<=24576&&Buffer.byteLength(e.afterLock)<=24576);
    assert.equal(e.beforeLock,createAuthoredFixtureLock(old.config,old.manifests,old.programs));
    assert.equal(e.afterLock,createAuthoredFixtureLock(next.config,next.manifests,next.programs));
});

test("reviewed authored upgrade binds exact current ticket and signed baseline, then promotes and rolls back explicitly",t=>{
    const {root,out}=setup(t),id="review-owner",{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:9}};
    const evidence=createAuthoredFixtureReviewEvidence(before,after,{id,revision:2});
    const basePath=join(root,"base.fll"),nextPath=join(root,"next.fll");
    writeFileSync(basePath,evidence.beforeLock,{flag:"wx"});writeFileSync(nextPath,evidence.afterLock,{flag:"wx"});
    const signed=(revision:number,path:string)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(path)),privateKey);
    const owner=new LocalFixtureRevisions(out,id,publicKey,3);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],basePath,signed(1,basePath),1));
    assert.throws(()=>owner.prepareReviewedAuthored({...first},before,after,evidence.digest,nextPath,signed(2,nextPath),2),/current ticket/);
    const candidate=owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(2,nextPath),2);
    assert.equal(owner.selection(),first);assert.equal(owner.stats().pending,2);
    const pendingReceipt={prepareIndex:2,revision:2,baselineRevision:1,digest:evidence.digest,outcome:"pending"};
    assert.deepEqual(owner.reviewHistory(),[pendingReceipt]);
    assert.ok(Object.isFrozen(owner.reviewHistory())&&Object.isFrozen(owner.reviewHistory()[0])&&Object.isFrozen(owner.history()[2].review));
    assert.throws(()=>owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(2,nextPath),2),/pending/);
    assert.throws(()=>owner.rollback(1),/pending/);assert.throws(()=>owner.promote({...candidate}),/ticket/);
    assert.equal(owner.promote(candidate),candidate);assert.equal(owner.selection(),candidate);
    assert.deepEqual(owner.reviewHistory(),[{...pendingReceipt,outcome:"promoted"}]);
    assert.throws(()=>owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(3,nextPath),3),/current ticket/);
    const checkpoint=join(root,"reviewed-checkpoint.json"),digest=owner.saveCheckpoint(checkpoint);
    const restored=LocalFixtureRevisions.restoreCheckpoint(checkpoint,digest,out,id,publicKey);
    assert.deepEqual(restored.reviewHistory(),owner.reviewHistory());
    assert.deepEqual(restored.rollback(2),first);assert.deepEqual(restored.stats(),{current:1,previous:null,pending:null,highestPromoted:2,staged:2});
    assert.deepEqual(restored.reviewHistory(),owner.reviewHistory()); // rollback does not erase promotion history
    assert.throws(()=>restored.prepareReviewedAuthored(restored.selection()!,before,after,evidence.digest,nextPath,signed(2,nextPath),2),/newer/);
});

test("reviewed upgrade rejects unrelated baseline, invalid review and signature without consuming stage budget",t=>{
    const {root,out}=setup(t),id="review-owner",{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:9}};
    const unrelated={...before,config:{...config,maxPlayers:7}};
    const evidence=createAuthoredFixtureReviewEvidence(before,after,{id,revision:2});
    const basePath=join(root,"base.fll"),nextPath=join(root,"next.fll");
    writeFileSync(basePath,evidence.beforeLock,{flag:"wx"});writeFileSync(nextPath,evidence.afterLock,{flag:"wx"});
    const signed=(revision:number,path:string)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(path)),privateKey);
    const owner=new LocalFixtureRevisions(out,id,publicKey,2);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],basePath,signed(1,basePath),1));
    const stats=owner.stats(),history=owner.history(),dirs=readdirSync(out);
    const otherEvidence=createAuthoredFixtureReviewEvidence(unrelated,after,{id,revision:2});
    assert.throws(()=>owner.prepareReviewedAuthored(first,unrelated,after,otherEvidence.digest,nextPath,signed(2,nextPath),2),/baseline lock mismatch/);
    assert.throws(()=>owner.prepareReviewedAuthored(first,before,after,"0".repeat(64),nextPath,signed(2,nextPath),2),/digest mismatch/);
    assert.throws(()=>owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(3,nextPath),2),/signature/);
    assert.deepEqual(owner.stats(),stats);assert.deepEqual(owner.history(),history);assert.deepEqual(readdirSync(out),dirs);
    assert.deepEqual(owner.reviewHistory(),[]);
    const candidate=owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(2,nextPath),2);
    assert.ok(owner.abort(candidate));assert.equal(owner.selection(),first);
    assert.deepEqual(owner.reviewHistory(),[{prepareIndex:2,revision:2,baselineRevision:1,digest:evidence.digest,outcome:"aborted"}]);
    assert.throws(()=>owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(2,nextPath),2),/budget/);
});

test("review receipts distinguish repeat revision attempts and survive bounded checkpoint restore",t=>{
    const {root,out}=setup(t),id="review-audit",{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const before={config,manifests:[manifest],programs:[demo]};
    const base=join(root,"base.fll");writeFileSync(base,createAuthoredFixtureLock(config,[manifest],[demo]),{flag:"wx"});
    const signed=(r:number,path:string)=>sign(null,encodeSignedFixtureLock({id,revision:r},readFileSync(path)),privateKey);
    const owner=new LocalFixtureRevisions(out,id,publicKey,MAX_STAGED_REVISIONS);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],base,signed(1,base),1));
    for(let i=0;i<MAX_STAGED_REVISIONS-1;i++) {
        const after={...before,config:{...config,maxPlayers:16+i}},e=createAuthoredFixtureReviewEvidence(before,after,{id,revision:2});
        const path=join(root,`candidate-${i}.fll`);writeFileSync(path,e.afterLock,{flag:"wx"});
        const ticket=owner.prepareReviewedAuthored(first,before,after,e.digest,path,signed(2,path),2);
        if(i===MAX_STAGED_REVISIONS-2) owner.promote(ticket); else assert.ok(owner.abort(ticket));
    }
    const audit=owner.reviewHistory();assert.equal(audit.length,MAX_STAGED_REVISIONS-1);
    assert.equal(new Set(audit.map(e=>e.digest)).size,audit.length);assert.ok(audit.every((e,i)=>e.prepareIndex===2+2*i&&e.revision===2&&e.baselineRevision===1));
    assert.equal(audit.filter(e=>e.outcome==="aborted").length,MAX_STAGED_REVISIONS-2);assert.equal(audit.at(-1)?.outcome,"promoted");
    const path=join(root,"audit.json"),digest=owner.saveCheckpoint(path);assert.ok(readFileSync(path).length<=MAX_REVISION_CHECKPOINT_BYTES);
    const restored=LocalFixtureRevisions.restoreCheckpoint(path,digest,out,id,publicKey);
    assert.deepEqual(restored.reviewHistory(),audit);assert.deepEqual(restored.history(),owner.history());assert.deepEqual(restored.stats(),owner.stats());
});

test("checkpoint validates review receipt structure and replayed baseline without granting authority",t=>{
    const {root,out}=setup(t),id="review-audit",{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:16}};
    const evidence=createAuthoredFixtureReviewEvidence(before,after,{id,revision:2}),base=join(root,"base.fll"),next=join(root,"next.fll");
    writeFileSync(base,evidence.beforeLock,{flag:"wx"});writeFileSync(next,evidence.afterLock,{flag:"wx"});
    const signed=(r:number,path:string)=>sign(null,encodeSignedFixtureLock({id,revision:r},readFileSync(path)),privateKey);
    const owner=new LocalFixtureRevisions(out,id,publicKey);const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],base,signed(1,base),1));
    owner.promote(owner.prepareReviewedAuthored(first,before,after,evidence.digest,next,signed(2,next),2));
    const path=join(root,"audit.json"),pinned=owner.saveCheckpoint(path),original=readFileSync(path,"utf8");
    const mutations=[(c:any)=>{c.events[2].review.baselineRevision=2;},(c:any)=>{c.events[2].review.digest="x".repeat(64);},
        (c:any)=>{c.events[2].review.digest+="\n";},(c:any)=>{c.events[3].review=c.events[2].review;},
        (c:any)=>{c.events[0].review=c.events[2].review;},(c:any)=>{c.events[2].review.extra=true;},(c:any)=>{c.events[2].review=null;}];
    for(const mutate of mutations) {
        const c=JSON.parse(original);mutate(c);const bytes=JSON.stringify(c)+"\n",hash=createHash("sha256").update(bytes).digest("hex");
        writeFileSync(path,bytes);assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,hash,out,id,publicKey),/reviewed baseline|noncanonical/);
        assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pinned,out,id,publicKey),/digest mismatch/);
    }
    writeFileSync(path,original);assert.deepEqual(LocalFixtureRevisions.restoreCheckpoint(path,pinned,out,id,publicKey).reviewHistory(),owner.reviewHistory());
    // Receipt is an operator audit, never a new signature or a substitute for retained original evidence.
    const candidate=owner.selection()!;writeFileSync(join(candidate.directory,"fixture.fll"),"corrupt");
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pinned,out,id,publicKey),/signature/);
});

test("reviewed preparation and promotion reverify baseline and candidate bytes before any selection change",t=>{
    const {root,out}=setup(t),id="review-owner",{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const before={config,manifests:[manifest],programs:[demo]},after={...before,config:{...config,maxPlayers:9}};
    const evidence=createAuthoredFixtureReviewEvidence(before,after,{id,revision:2});
    const basePath=join(root,"base.fll"),nextPath=join(root,"next.fll");
    writeFileSync(basePath,evidence.beforeLock,{flag:"wx"});writeFileSync(nextPath,evidence.afterLock,{flag:"wx"});
    const signed=(revision:number,path:string)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(path)),privateKey);
    const owner=new LocalFixtureRevisions(out,id,publicKey,3);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],basePath,signed(1,basePath),1));
    const baselineFile=join(first.directory,"server.flare"),baselineBytes=readFileSync(baselineFile);
    const prepare=()=>owner.prepareReviewedAuthored(first,before,after,evidence.digest,nextPath,signed(2,nextPath),2);
    writeFileSync(baselineFile,Buffer.concat([baselineBytes,Buffer.from("# changed\n")]));
    assert.throws(prepare,/lock mismatch/);assert.equal(owner.stats().staged,1);assert.equal(owner.stats().pending,null);
    writeFileSync(baselineFile,baselineBytes);
    const candidate=prepare(),candidateFile=join(candidate.directory,"server.flare"),candidateBytes=readFileSync(candidateFile);
    const stats=owner.stats(),history=owner.history();
    writeFileSync(baselineFile,Buffer.concat([baselineBytes,Buffer.from("# changed\n")]));
    assert.throws(()=>owner.promote(candidate),/lock mismatch/);assert.deepEqual(owner.stats(),stats);assert.deepEqual(owner.history(),history);
    writeFileSync(baselineFile,baselineBytes);writeFileSync(candidateFile,Buffer.concat([candidateBytes,Buffer.from("# changed\n")]));
    assert.throws(()=>owner.promote(candidate),/lock mismatch/);assert.equal(owner.selection(),first);assert.deepEqual(owner.stats(),stats);
    writeFileSync(candidateFile,candidateBytes);assert.equal(owner.promote(candidate),candidate);
});

test("authored candidates share file-based revision selection, checkpoint and guarded rollback",t=>{
    const {root,source,lock,out}=setup(t),id="mixed-authored",{publicKey,privateKey}=generateKeyPairSync("ed25519");
    const owner=new LocalFixtureRevisions(out,id,publicKey,3);
    const signature1=sign(null,encodeSignedFixtureLock({id,revision:1},readFileSync(lock)),privateKey);
    const first=owner.promote(owner.prepare(source,lock,signature1,1));
    const changed={...config,maxPlayers:9},approved=join(root,"authored-v2.fll");
    writeFileSync(approved,createAuthoredFixtureLock(changed,[manifest],[demo]),{flag:"wx"});
    const signature2=sign(null,encodeSignedFixtureLock({id,revision:2},readFileSync(approved)),privateKey);
    const candidate=owner.prepareAuthored(changed,[manifest],[demo],approved,signature2,2);
    assert.equal(owner.selection(),first);assert.equal(owner.stats().pending,2);
    assert.throws(()=>owner.prepare(source,lock,signature1,3),/pending/);assert.throws(()=>owner.promote({...candidate}),/ticket/);
    signature2.fill(0); // owner must hold its own exact detached signature copy
    assert.equal(owner.promote(candidate),candidate);assert.match(readFileSync(join(candidate.directory,"server.flare"),"utf8"),/max_players=9/);
    const checkpoint=join(root,"mixed-checkpoint.json"),digest=owner.saveCheckpoint(checkpoint);
    const restored=LocalFixtureRevisions.restoreCheckpoint(checkpoint,digest,out,id,publicKey);
    assert.deepEqual(restored.stats(),{current:2,previous:1,pending:null,highestPromoted:2,staged:2});
    assert.deepEqual(restored.selection(),candidate);assert.deepEqual(restored.rollback(2),first);
    assert.equal(restored.stats().highestPromoted,2);assert.throws(()=>restored.prepareAuthored(changed,[manifest],[demo],approved,signature2,2),/newer/);
    assert.deepEqual(restored.history().map(e=>e.action),["prepare","promote","prepare","promote","rollback"]);
    assert.equal(createFixtureLock(source),readFileSync(lock,"utf8"));assert.equal(readdirSync(out).length,2);
});

test("authored revision rejects invalid plan, signature and lock without consuming the shared stage budget",t=>{
    const {root,out}=setup(t),id="authored-owner",{publicKey,privateKey}=generateKeyPairSync("ed25519"),owner=new LocalFixtureRevisions(out,id,publicKey,2);
    const approved=join(root,"authored.fll");writeFileSync(approved,createAuthoredFixtureLock(config,[manifest],[demo]),{flag:"wx"});
    const signed=(revision:number)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(approved)),privateKey);
    const initial=owner.stats();
    assert.throws(()=>owner.prepareAuthored(config,[manifest],[demo],approved,signed(2),1),/signature/);
    assert.throws(()=>owner.prepareAuthored({...config,maxPlayers:9},[manifest],[demo],approved,signed(1),1),/lock mismatch/);
    assert.throws(()=>owner.prepareAuthored(config,[manifest],[{...demo,fuel:1}],approved,signed(1),1),/fuel/);
    assert.deepEqual(owner.stats(),initial);assert.deepEqual(owner.history(),[]);assert.deepEqual(readdirSync(out),[]);
    const first=owner.promote(owner.prepareAuthored(config,[manifest],[demo],approved,signed(1),1));
    const next=owner.prepareAuthored(config,[manifest],[demo],approved,signed(2),2);
    writeFileSync(join(next.directory,"programs/sdk-demo.flp"),"changed");
    assert.throws(()=>owner.promote(next),/lock mismatch/);assert.equal(owner.selection(),first);assert.equal(owner.stats().pending,2);
    assert.equal(owner.abort(next),true);assert.equal(owner.abort({...next}),false);assert.equal(owner.stats().staged,2);
    assert.throws(()=>owner.prepareAuthored(config,[manifest],[demo],approved,signed(3),3),/budget/);
    assert.equal(owner.stats().highestPromoted,1);assert.equal(readdirSync(out).length,2);
});

test("config, manifest and program mutations each fail verification before staging", (t) => {
    const { source, lock, out } = setup(t);
    for (const path of inputs.slice(0, 3)) {
        const full = join(source, path);
        const original = readFileSync(full);
        writeFileSync(full, Buffer.concat([original, Buffer.from("# changed\n")]));
        assert.throws(() => verifyFixture(source, lock), /lock mismatch/);
        assert.throws(() => stageVerifiedFixture(source, lock, out), /lock mismatch/);
        assert.deepEqual(readdirSync(out), []);
        writeFileSync(full, original);
    }
    assert.equal(verifyFixture(source, lock).files, 3);
});

test("strict lock equality rejects missing, extra, duplicate, malformed and reordered entries", (t) => {
    const { source, lock } = setup(t);
    const original = readFileSync(lock, "utf8");
    const lines = original.trimEnd().split("\n");
    for (const changed of [lines.slice(0, -1).join("\n") + "\n", original + lines[3] + "\n", original + "extra=0\n", original.replace("sha256", "md5"), [lines[0], lines[1], lines[2], lines[4], lines[3], ""].join("\n"), original.replace(/config=[0-9a-f]{64}/, "config=bad")]) {
        writeFileSync(lock, changed);
        assert.throws(() => verifyFixture(source, lock), /lock mismatch/);
    }
});

test("only selected portable IDs are read, with deterministic order and bounded sizes", (t) => {
    const { source, lock } = setup(t);
    writeFileSync(join(source, "resources", "unused.flare"), "unselected data");
    writeFileSync(join(source, "programs", "unused.flp"), "unselected data");
    assert.equal(verifyFixture(source, lock).files, 3);
    const config = join(source, "server.flare");
    const original = readFileSync(config, "utf8");
    for (const invalid of ["sdk-demo", "../outside", "com1", "a/b", Array.from({length: 64}, (_, i) => `r${i}`).join(",")]) {
        writeFileSync(config, original.replace("resources=\n", `resources=${invalid}\n`));
        assert.throws(() => createFixtureLock(source));
    }
    writeFileSync(config, original.replace("resources=\n", "resources=unused\n"));
    const expanded = createFixtureLock(source);
    assert.match(expanded, /resource\.sdk-demo=[a-f0-9]{64}\nprogram\.sdk-demo=[a-f0-9]{64}\nresource\.unused=[a-f0-9]{64}\nprogram\.unused=[a-f0-9]{64}\n$/);
    writeFileSync(config, original);
    writeFileSync(join(source, "programs", "sdk-demo.flp"), Buffer.alloc(8193));
    assert.throws(() => createFixtureLock(source), /byte limit/);
});

test("maximum selected set and canonical lock fit fixed bounds", (t) => {
    const { source, lock } = setup(t);
    const ids = Array.from({ length: 63 }, (_, i) => `r${String(i).padStart(2, "0")}${"a".repeat(45)}`);
    const config = join(source, "server.flare");
    const original = readFileSync(config, "utf8");
    writeFileSync(config, original.replace("resources=\n", `resources=${ids.slice().reverse().join(",")}\n`));
    for (const id of ids) {
        writeFileSync(join(source, "resources", `${id}.flare`), Buffer.alloc(8192, 1));
        writeFileSync(join(source, "programs", `${id}.flp`), Buffer.alloc(8192, 2));
    }
    const generated = createFixtureLock(source);
    assert.ok(Buffer.byteLength(generated) < 24576);
    assert.equal(generated.trimEnd().split("\n").length, 131); // 2 headers + 1 config + 128 inputs
    writeFileSync(lock, generated);
    assert.equal(verifyFixture(source, lock).files, 129);
    writeFileSync(lock, Buffer.alloc(24577));
    assert.throws(() => verifyFixture(source, lock), /byte limit/);
    writeFileSync(config, Buffer.alloc(24577));
    assert.throws(() => createFixtureLock(source), /byte limit/);
});

test("missing, nonregular and symbolic selected files fail closed", (t) => {
    const { source, lock } = setup(t);
    const file = join(source, "programs", "sdk-demo.flp");
    rmSync(file);
    assert.throws(() => verifyFixture(source, lock));
    mkdirSync(file);
    assert.throws(() => verifyFixture(source, lock), /regular nonsymlink/);
    rmSync(file, { recursive: true });
    if (process.platform !== "win32") {
        symlinkSync(join(example, "programs", "sdk-demo.flp"), file);
        assert.throws(() => verifyFixture(source, lock), /regular nonsymlink/);
    }
});

test("staging uses only captured verified bytes, preserves source and never replaces an earlier stage", (t) => {
    const { source, lock, out } = setup(t);
    const first = stageVerifiedFixture(source, lock, out);
    const second = stageVerifiedFixture(source, lock, out);
    assert.notEqual(first, second);
    for (const path of inputs) assert.deepEqual(readFileSync(join(first, path)), readFileSync(join(source, path)));
    writeFileSync(join(source, "programs", "sdk-demo.flp"), "changed");
    assert.equal(verifyFixture(first, join(first, "fixture.fll")).files, 3);
    assert.equal(verifyFixture(second, join(second, "fixture.fll")).files, 3);
    assert.throws(() => stageVerifiedFixture(source, lock, out), /lock mismatch/);
    assert.equal(readdirSync(out).length, 2);
});

test("signed fixture stages exact reviewed bytes and preserves previous stages", (t) => {
    const {source,lock,out}=setup(t);
    const pin={id:"sdk-fixture",revision:1};
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(lock)),privateKey);
    assert.deepEqual(verifySignedFixture(source,lock,signature,publicKey,pin),verifyFixture(source,lock));
    const stage=stageSignedFixture(source,lock,out,signature,publicKey,pin);
    for(const path of inputs) assert.deepEqual(readFileSync(join(stage,path)),readFileSync(join(source,path)));
    const second=stageSignedFixture(source,lock,out,signature,publicKey,pin);
    assert.notEqual(stage,second);
    writeFileSync(join(source,"programs/sdk-demo.flp"),"changed");
    assert.equal(verifySignedFixture(stage,join(stage,"fixture.fll"),signature,publicKey,pin).files,3);
    assert.throws(()=>stageSignedFixture(source,lock,out,signature,publicKey,pin),/lock mismatch/);
    assert.equal(readdirSync(out).length,2);
});

test("signed fixture rejects altered content even with regenerated unsigned lock", (t) => {
    const {source,lock,out}=setup(t);
    const pin={id:"sdk-fixture",revision:1};
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(lock)),privateKey);
    const program=join(source,"programs/sdk-demo.flp");
    writeFileSync(program,Buffer.concat([readFileSync(program),Buffer.from("# changed\n")]));
    assert.throws(()=>verifySignedFixture(source,lock,signature,publicKey,pin),/lock mismatch/);
    writeFileSync(lock,createFixtureLock(source));
    assert.equal(verifyFixture(source,lock).files,3); // digest equality is not publisher authenticity
    assert.throws(()=>stageSignedFixture(source,lock,out,signature,publicKey,pin),/signature/);
    assert.deepEqual(readdirSync(out),[]);
});

test("signed fixture requires exact pin, trusted public key and detached signature bounds", (t) => {
    const {source,lock,out}=setup(t);
    const pin={id:"sdk-fixture",revision:2};
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=sign(null,encodeSignedFixtureLock(pin,readFileSync(lock)),privateKey);
    const damaged=Buffer.from(signature); damaged[0]^=1;
    for(const invalid of [
        ()=>stageSignedFixture(source,lock,out,signature,publicKey,{...pin,revision:1}),
        ()=>stageSignedFixture(source,lock,out,signature,publicKey,{...pin,id:"other"}),
        ()=>stageSignedFixture(source,lock,out,signature,generateKeyPairSync("ed25519").publicKey,pin),
        ()=>stageSignedFixture(source,lock,out,damaged,publicKey,pin),
    ]) assert.throws(invalid,/signature/);
    assert.throws(()=>verifySignedFixture(source,lock,signature,privateKey,pin),/public key/);
    assert.throws(()=>verifySignedFixture(source,lock,signature,generateKeyPairSync("x25519").publicKey,pin),/public key/);
    assert.throws(()=>verifySignedFixture(source,lock,signature.subarray(1),publicKey,pin),/bounds/);
    assert.throws(()=>encodeSignedFixtureLock({...pin,revision:0},readFileSync(lock)),/revision/);
    assert.throws(()=>encodeSignedFixtureLock(pin,Buffer.alloc(24577)),/byte limit/);
    assert.deepEqual(readdirSync(out),[]);
});

test("correctly signed noncanonical lock cannot stage; exact revision updates require new approval", (t) => {
    const {source,lock,out}=setup(t);
    const pin={id:"sdk-fixture",revision:1};
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const original=readFileSync(lock);
    const oldSignature=sign(null,encodeSignedFixtureLock(pin,original),privateKey);
    const oldStage=stageSignedFixture(source,lock,out,oldSignature,publicKey,pin);
    const noncanonical=Buffer.concat([original,Buffer.from("\n")]);
    writeFileSync(lock,noncanonical);
    assert.throws(()=>stageSignedFixture(source,lock,out,sign(null,encodeSignedFixtureLock(pin,noncanonical),privateKey),publicKey,pin),/lock mismatch/);
    const program=join(source,"programs/sdk-demo.flp");
    writeFileSync(program,Buffer.concat([readFileSync(program),Buffer.from("# reviewed revision\n")]));
    writeFileSync(lock,createFixtureLock(source));
    const next={...pin,revision:2};
    const nextSignature=sign(null,encodeSignedFixtureLock(next,readFileSync(lock)),privateKey);
    assert.throws(()=>stageSignedFixture(source,lock,out,nextSignature,publicKey,pin),/signature/);
    const nextStage=stageSignedFixture(source,lock,out,nextSignature,publicKey,next);
    assert.throws(()=>verifySignedFixture(oldStage,join(oldStage,"fixture.fll"),oldSignature,publicKey,next),/signature/);
    assert.equal(verifySignedFixture(oldStage,join(oldStage,"fixture.fll"),oldSignature,publicKey,pin).files,3);
    assert.equal(verifySignedFixture(nextStage,join(nextStage,"fixture.fll"),nextSignature,publicKey,next).files,3);
    assert.equal(readdirSync(out).length,2);
});

test("signed revision selection prepares, promotes, and explicitly rolls back with monotonic high-water", (t) => {
    const {source,lock,out}=setup(t);
    const id="sdk-fixture";
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=(revision:number)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(lock)),privateKey);
    const revisions=new LocalFixtureRevisions(out,id,publicKey);
    const one=revisions.prepare(source,lock,signature(1),1);
    assert.equal(revisions.selection(),undefined);
    assert.throws(()=>revisions.promote({...one}),/ticket/);
    assert.equal(revisions.promote(one),one);
    assert.equal(revisions.selection(),one);
    const program=join(source,"programs/sdk-demo.flp");
    writeFileSync(program,Buffer.concat([readFileSync(program),Buffer.from("# reviewed revision\n")]));
    writeFileSync(lock,createFixtureLock(source));
    const signedTwo=signature(2);
    const two=revisions.prepare(source,lock,signedTwo,2);
    signedTwo.fill(0); // the manager retained a captured detached signature
    assert.equal(revisions.selection(),one);
    assert.throws(()=>revisions.rollback(1),/pending/);
    assert.equal(revisions.promote(two),two);
    assert.throws(()=>revisions.rollback(1),/mismatch/);
    assert.equal(revisions.rollback(2),one);
    assert.equal(revisions.selection(),one);
    assert.deepEqual(revisions.stats(),{current:1,previous:null,pending:null,highestPromoted:2,staged:2});
    assert.throws(()=>revisions.prepare(source,lock,signature(2),2),/newer/);
    assert.throws(()=>revisions.rollback(1),/no previous/);
    assert.deepEqual(revisions.history(),[
        {action:"prepare",revision:1},{action:"promote",revision:1},{action:"prepare",revision:2},
        {action:"promote",revision:2},{action:"rollback",revision:1},
    ]);
    const three=revisions.prepare(source,lock,signature(3),3);
    assert.equal(revisions.promote(three),three);
    assert.equal(revisions.stats().highestPromoted,3);
    assert.equal(readdirSync(out).length,3);
});

test("signed revision promotion and rollback reverify stage bytes without changing selection on failure", (t) => {
    const {source,lock,out}=setup(t);
    const id="sdk-fixture";
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=(revision:number)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(lock)),privateKey);
    const revisions=new LocalFixtureRevisions(out,id,publicKey);
    const one=revisions.prepare(source,lock,signature(1),1);
    revisions.promote(one);
    const damaged=revisions.prepare(source,lock,signature(2),2);
    writeFileSync(join(damaged.directory,"programs/sdk-demo.flp"),"changed");
    assert.throws(()=>revisions.promote(damaged),/lock mismatch/);
    assert.equal(revisions.selection(),one);
    assert.equal(revisions.stats().highestPromoted,1);
    assert.equal(revisions.abort(damaged),true);
    const two=revisions.prepare(source,lock,signature(2),2);
    assert.equal(revisions.abort(damaged),false);
    revisions.promote(two);
    writeFileSync(join(one.directory,"programs/sdk-demo.flp"),"damaged previous");
    assert.throws(()=>revisions.rollback(2),/lock mismatch/);
    assert.equal(revisions.selection(),two);
    assert.equal(revisions.stats().previous,1);
    writeFileSync(join(two.directory,"programs/sdk-demo.flp"),"damaged current");
    assert.throws(()=>revisions.selection(),/lock mismatch/);
    assert.equal(revisions.stats().current,2);
});

test("failed prepare leaves selection unchanged and bounded aborts never overwrite or discard stages", (t) => {
    const {source,lock,out}=setup(t);
    const id="sdk-fixture";
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=(revision:number)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(lock)),privateKey);
    assert.throws(()=>new LocalFixtureRevisions(out,id,publicKey,MAX_STAGED_REVISIONS+1),/budget/);
    assert.throws(()=>new LocalFixtureRevisions(out,id,privateKey),/public key/);
    const revisions=new LocalFixtureRevisions(out,id,publicKey,2);
    assert.throws(()=>revisions.prepare(source,lock,signature(2),1),/signature/);
    assert.equal(revisions.stats().staged,0);
    assert.deepEqual(readdirSync(out),[]);
    const one=revisions.prepare(source,lock,signature(1),1);
    assert.throws(()=>revisions.prepare(source,lock,signature(2),2),/pending/);
    assert.equal(revisions.abort(one),true);
    assert.equal(revisions.abort(one),false);
    const retry=revisions.prepare(source,lock,signature(1),1);
    assert.notEqual(retry.directory,one.directory);
    assert.throws(()=>revisions.promote(one),/ticket/);
    revisions.promote(retry);
    assert.throws(()=>revisions.prepare(source,lock,signature(2),2),/budget exhausted/);
    assert.equal(revisions.selection(),retry);
    assert.equal(revisions.history().length,4);
    assert.ok(Object.isFrozen(revisions.history()) && Object.isFrozen(revisions.history()[0]));
    assert.equal(readdirSync(out).length,2);
});

test("revision checkpoint restores current, previous, high-water, budget and audit without overwriting", (t) => {
    const {root,source,lock,out}=setup(t);
    const id="sdk-fixture";
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=(revision:number)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(lock)),privateKey);
    const revisions=new LocalFixtureRevisions(out,id,publicKey,3);
    const one=revisions.prepare(source,lock,signature(1),1); revisions.promote(one);
    const two=revisions.prepare(source,lock,signature(2),2); revisions.promote(two);
    const path=join(root,"revision-checkpoint.json");
    const pin=revisions.saveCheckpoint(path);
    const bytes=readFileSync(path);
    assert.equal(pin,createHash("sha256").update(bytes).digest("hex"));
    assert.throws(()=>revisions.saveCheckpoint(path),{code:"EEXIST"});
    assert.deepEqual(readFileSync(path),bytes);
    const restored=LocalFixtureRevisions.restoreCheckpoint(path,pin,out,id,publicKey);
    assert.deepEqual(restored.stats(),revisions.stats());
    assert.deepEqual(restored.history(),revisions.history());
    assert.deepEqual(restored.selection(),two);
    assert.deepEqual(restored.rollback(2),one);
    assert.equal(restored.stats().highestPromoted,2);
    assert.throws(()=>restored.prepare(source,lock,signature(2),2),/newer/);
    const three=restored.prepare(source,lock,signature(3),3); restored.promote(three);
    assert.throws(()=>restored.prepare(source,lock,signature(4),4),/budget exhausted/);
    const nextPath=join(root,"revision-next.json");
    const nextPin=restored.saveCheckpoint(nextPath);
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,nextPin,out,id,publicKey),/digest mismatch/);
    assert.equal(LocalFixtureRevisions.restoreCheckpoint(nextPath,nextPin,out,id,publicKey).stats().highestPromoted,3);
});

test("revision checkpoint rejects pending capture and modified or oversized journal bytes", (t) => {
    const {root,source,lock,out}=setup(t);
    const id="sdk-fixture";
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=sign(null,encodeSignedFixtureLock({id,revision:1},readFileSync(lock)),privateKey);
    const revisions=new LocalFixtureRevisions(out,id,publicKey);
    const one=revisions.prepare(source,lock,signature,1);
    const path=join(root,"revision.json");
    assert.throws(()=>revisions.saveCheckpoint(path),/settle pending/);
    revisions.promote(one);
    const pin=revisions.saveCheckpoint(path);
    const original=readFileSync(path);
    writeFileSync(path,Buffer.concat([original,Buffer.from(" ")]));
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pin,out,id,publicKey),/digest mismatch/);
    writeFileSync(path,Buffer.alloc(MAX_REVISION_CHECKPOINT_BYTES+1));
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pin,out,id,publicKey),/byte limit/);
    writeFileSync(path,original);
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pin,out,"other",publicKey),/metadata/);
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pin,out,id,generateKeyPairSync("ed25519").publicKey),/signature/);
});

test("revision checkpoint validates canonical audit, stage names and signed contents even when digest pinned", (t) => {
    const {root,source,lock,out}=setup(t);
    const id="sdk-fixture";
    const {publicKey,privateKey}=generateKeyPairSync("ed25519");
    const signature=(revision:number)=>sign(null,encodeSignedFixtureLock({id,revision},readFileSync(lock)),privateKey);
    const revisions=new LocalFixtureRevisions(out,id,publicKey);
    const one=revisions.prepare(source,lock,signature(1),1); revisions.promote(one);
    const two=revisions.prepare(source,lock,signature(2),2); revisions.promote(two);
    const path=join(root,"revision.json");
    const pin=revisions.saveCheckpoint(path);
    const original=readFileSync(path);
    const check=(transform:(obj:Record<string,any>)=>void,pattern:RegExp)=>{
        const obj=JSON.parse(original.toString("utf8"));
        transform(obj);
        const changed=Buffer.from(JSON.stringify(obj)+"\n");
        writeFileSync(path,changed);
        assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,createHash("sha256").update(changed).digest("hex"),out,id,publicKey),pattern);
    };
    check(obj=>{obj.current.stage="../outside";},/stage rejected/);
    check(obj=>{obj.events[1].revision=2;},/promotion rejected/);
    check(obj=>{obj.events.push({action:"prepare",revision:3});},/pending candidate/);
    check(obj=>{obj.extra=true;},/noncanonical/);
    writeFileSync(path,original);
    writeFileSync(join(one.directory,"programs/sdk-demo.flp"),"damaged previous");
    assert.throws(()=>LocalFixtureRevisions.restoreCheckpoint(path,pin,out,id,publicKey),/lock mismatch/);
    assert.equal(revisions.selection(),two);
});

const nativeFixtureBin = process.env.FLARE_SERVER_FIXTURE_BIN;
const requireNativeFixture = process.env.FLARE_REQUIRE_NATIVE === "1";
test("verified stage starts the original local Rust fixture", { skip: !nativeFixtureBin && !requireNativeFixture }, (t) => {
    assert.ok(nativeFixtureBin, "FLARE_SERVER_FIXTURE_BIN is required in native verification");
    const { source, lock, out } = setup(t);
    const pin = {id:"sdk-fixture",revision:1};
    const {publicKey,privateKey} = generateKeyPairSync("ed25519");
    const signature = sign(null,encodeSignedFixtureLock(pin,readFileSync(lock)),privateKey);
    const stage = stageSignedFixture(source, lock, out, signature, publicKey, pin);
    // Test-only explicit path to the repo's own built release binary; no shell.
    const result = spawnSync(resolve(nativeFixtureBin), ["--fixture-config", join(stage, "server.flare"), "--resource-dir", join(stage, "resources"), "--program-dir", join(stage, "programs"), "--ticks", "3"], { encoding: "utf8", timeout: 10000, maxBuffer: 65536 });
    assert.equal(result.status, 0, result.error?.message ?? result.stderr);
    assert.match(result.stdout, /local data-only fixture gamemode=sdk-demo/);
    assert.match(result.stdout, /work_units=12 resource_outputs=6 resource_faults=0 stop_faults=0/);
    assert.match(result.stdout, /shutdown=complete/);
});
