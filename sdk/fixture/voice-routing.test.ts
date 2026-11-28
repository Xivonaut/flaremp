import assert from "node:assert/strict";
import { test } from "node:test";
import { LocalVoiceRouter, MAX_VOICE_PARTICIPANTS, MAX_VOICE_BLOCKED_SENDERS, type VoiceParticipant, type LocalVoiceFrameRequest } from "./voice-routing.ts";

const participant=(id:bigint,options:Partial<VoiceParticipant>={}):VoiceParticipant=>({id,generation:1n,dimension:0,x:0,y:0,z:0,canSpeak:true,canListen:true,...options});
const sender={id:1n,generation:1n};
const ids=(values:readonly {id:bigint}[])=>values.map(v=>v.id);

test("proximity is same-dimension, inclusive radius, nearest then exact identity, and capped",()=>{
    const router=new LocalVoiceRouter(30,3);
    router.replace(1n,[participant(1n),participant(5n,{x:30}),participant(3n,{x:5}),participant(2n,{x:-5}),
        participant(4n,{x:30,z:1}),participant(6n,{dimension:1}),participant(7n,{canListen:false})]);
    assert.deepEqual(ids(router.route(sender,"proximity")),[2n,3n,5n]);
    assert.deepEqual(router.route({id:1n,generation:2n},"proximity"),[]);
    const result=router.route(sender,"proximity");assert.ok(Object.isFrozen(result)&&Object.isFrozen(result[0]));
});

test("radio requires trusted channel membership and speech/listen grants",()=>{
    const router=new LocalVoiceRouter(30,2);
    const members=[participant(1n,{radioChannel:8}),participant(4n,{radioChannel:8,dimension:2}),participant(3n,{radioChannel:8,x:500}),
        participant(2n,{radioChannel:7}),participant(5n,{radioChannel:8,canListen:false}),participant(6n,{radioChannel:8})];
    router.replace(1n,members);assert.deepEqual(ids(router.route(sender,"radio")),[3n,4n]);
    router.replace(2n,[{...members[0],canSpeak:false},...members.slice(1)]);
    assert.deepEqual(router.route(sender,"radio"),[]);
    router.replace(3n,[participant(1n),...members.slice(1)]);assert.deepEqual(router.route(sender,"radio"),[]);
});

test("phone requires reciprocal exact-generation peer and refuses removed or stale peers",()=>{
    const router=new LocalVoiceRouter();
    const a=participant(1n,{phonePeer:{id:2n,generation:7n}}), b=participant(2n,{generation:7n,dimension:2,phonePeer:sender});
    router.replace(1n,[a,b,participant(3n,{phonePeer:sender})]);
    assert.deepEqual(router.route(sender,"phone"),[{id:2n,generation:7n}]);
    router.replace(2n,[a,{...b,generation:8n}]);assert.deepEqual(router.route(sender,"phone"),[]);
    router.replace(3n,[a]);assert.deepEqual(router.route(sender,"phone"),[]);
    router.replace(4n,[a,{...b,phonePeer:undefined}]);assert.deepEqual(router.route(sender,"phone"),[]);
});

test("invalid snapshots are atomic and caller mutations do not alter trusted state",()=>{
    const router=new LocalVoiceRouter();
    const peer={id:2n,generation:1n}, a={...participant(1n),phonePeer:peer},b=participant(2n,{phonePeer:sender});
    router.replace(1n,[a,b]);peer.generation=5n;a.x=999;
    assert.deepEqual(ids(router.route(sender,"phone")),[2n]);assert.deepEqual(ids(router.route(sender,"proximity")),[2n]);
    for(const invalid of [[participant(1n),participant(1n)],[participant(1n,{x:Infinity})],[participant(1n,{radioChannel:0})],
        [participant(1n,{phonePeer:sender})],[participant(1n,{generation:0n})],Array.from({length:129},(_,i)=>participant(BigInt(i+1)))]) {
        assert.throws(()=>router.replace(2n,invalid),/rejected/);assert.deepEqual(router.stats(),{revision:1n,participants:2});
    }
    assert.throws(()=>router.replace(1n,[]),/snapshot/);assert.throws(()=>new LocalVoiceRouter(101),/policy/);
    assert.deepEqual(ids(router.route(sender,"phone")),[2n]);
});

test("full synthetic 128-participant snapshot never emits more than 32 recipients",()=>{
    const router=new LocalVoiceRouter();
    router.replace(1n,Array.from({length:MAX_VOICE_PARTICIPANTS},(_,i)=>participant(BigInt(MAX_VOICE_PARTICIPANTS-i),{radioChannel:1})));
    const expected=Array.from({length:32},(_,i)=>BigInt(i+2));
    assert.deepEqual(ids(router.route(sender,"radio")),expected);assert.deepEqual(ids(router.route(sender,"proximity")),expected);
    router.replace(2n,[]);assert.deepEqual(router.route(sender,"radio"),[]);
});

test("one-use voice plan rechecks grants, current generation and bounded selection without adding recipients",()=>{
    const router=new LocalVoiceRouter(30,3);
    router.replace(1n,[participant(1n),participant(2n,{x:1}),participant(3n,{x:2}),participant(4n,{x:3})]);
    const plan=router.plan(sender,"proximity");assert.equal(plan.recipientCount,3);assert.ok(Object.isFrozen(plan));
    router.replace(2n,[participant(1n),participant(2n,{x:1,generation:2n}),participant(3n,{x:2,canListen:false}),
        participant(4n,{x:3}),participant(5n,{x:0})]);
    assert.deepEqual(plan.consume(),[{id:4n,generation:1n}]);assert.deepEqual(plan.consume(),[]);
});

test("voice plans expire, cannot survive a sender scope switch or sender generation change",()=>{
    const router=new LocalVoiceRouter();
    const from=[participant(1n,{radioChannel:1}),participant(2n,{radioChannel:1})];
    router.replace(1n,from);
    const radio=router.plan(sender,"radio"),proximity=router.plan(sender,"proximity"),expired=router.plan(sender,"radio");
    router.replace(2n,from.map(p=>({...p,radioChannel:2,dimension:1})));
    assert.deepEqual(radio.consume(),[]);assert.deepEqual(proximity.consume(),[]);
    router.replace(3n,from);assert.deepEqual(expired.consume(),[]);
    const stale=router.plan(sender,"radio");router.replace(4n,[{...from[0],generation:2n},from[1]]);
    assert.deepEqual(stale.consume(),[]);
});

test("phone plan never redirects an original call to another peer and a revoked sender cannot deliver",()=>{
    const router=new LocalVoiceRouter();
    const a=participant(1n,{phonePeer:{id:2n,generation:1n}}),b=participant(2n,{phonePeer:sender});
    router.replace(1n,[a,b]);const phone=router.plan(sender,"phone");
    router.replace(2n,[{...a,phonePeer:{id:3n,generation:1n}},participant(3n,{phonePeer:sender})]);
    assert.deepEqual(phone.consume(),[]);
    const permitted=router.plan(sender,"phone");assert.deepEqual(permitted.consume(),[{id:3n,generation:1n}]);
    const revoked=router.plan(sender,"phone");router.replace(3n,[{...a,canSpeak:false},b]);assert.deepEqual(revoked.consume(),[]);
});

test("voice plan budget bounds admitted work across modes and participants until a new valid revision",()=>{
    const router=new LocalVoiceRouter(30,32,2,3);
    const peers=[participant(1n,{radioChannel:1}),participant(2n,{radioChannel:1}),participant(3n,{radioChannel:1})];
    router.replace(1n,peers);
    const first=router.plan(sender,"radio");assert.equal(first.recipientCount,2);
    assert.equal(router.plan(sender,"phone").recipientCount,0); // consumes work even with no recipient
    assert.equal(router.plan(sender,"proximity").recipientCount,0);
    assert.equal(router.plan({id:2n,generation:1n},"radio").recipientCount,2);
    assert.equal(router.plan({id:3n,generation:1n},"radio").recipientCount,0);
    assert.equal(router.plan({id:999n,generation:1n},"radio").recipientCount,0);
    assert.deepEqual(router.planBudgetStats(),{admitted:3,senderDenied:1,revisionDenied:1,identityDenied:1,trackedSenders:2});
    assert.throws(()=>router.replace(2n,[peers[0],peers[0]]),/rejected/);
    assert.equal(router.plan(sender,"radio").recipientCount,0);
    router.replace(2n,peers);assert.deepEqual(router.planBudgetStats(),{admitted:0,senderDenied:0,revisionDenied:0,identityDenied:0,trackedSenders:0});
    assert.equal(router.plan(sender,"radio").recipientCount,2);assert.equal(first.consume().length,2);
});

test("voice budget rejects invalid configuration and tracks only current admitted senders",()=>{
    for(const caps of [[0,1],[9,1],[1,0],[1,1025]]) assert.throws(()=>new LocalVoiceRouter(30,32,...caps),/budget/);
    const router=new LocalVoiceRouter(30,32,1,128);
    router.replace(1n,Array.from({length:128},(_,i)=>participant(BigInt(i+1))));
    for(let id=1n;id<=256n;id++) router.plan({id,generation:1n},"proximity");
    assert.deepEqual(router.planBudgetStats(),{admitted:128,senderDenied:0,revisionDenied:0,identityDenied:128,trackedSenders:128});
    router.replace(2n,[]);assert.equal(router.planBudgetStats().trackedSenders,0);
});

test("voice frame fanout accounts exact current recipients, rejects whole over-budget delivery and consumes once",()=>{
    const router=new LocalVoiceRouter(30,32,8,1024,1000);
    const peers=[participant(1n),participant(2n),participant(3n)];
    router.replace(1n,peers);
    const first=router.planFrame(sender,"proximity",400);const denied=router.planFrame(sender,"proximity",200);
    assert.equal(first.consume().accountedBytes,800);assert.equal(first.consume().outcome,"consumed");
    assert.deepEqual(denied.consume(),{recipients:[],accountedBytes:0,outcome:"budget"});
    assert.equal(router.planFrame(sender,"proximity",100).consume().accountedBytes,200);
    assert.deepEqual(router.frameBudgetStats(),{accountedBytes:1000,admittedFrames:2,deniedFrames:1,maxBytes:1000});
    assert.throws(()=>router.replace(2n,[peers[0],peers[0]]),/rejected/);
    assert.equal(router.frameBudgetStats().accountedBytes,1000);
});

test("voice frame uses delivery revision budget after revalidation and rejects invalid encoded sizes",()=>{
    const router=new LocalVoiceRouter(30,32,8,1024,500);
    const peers=[participant(1n),participant(2n),participant(3n)];router.replace(1n,peers);
    for(const size of [0,-1,1201,1.5,NaN]) assert.throws(()=>router.planFrame(sender,"proximity",size),/size/);
    assert.equal(router.planBudgetStats().admitted,0);
    const plan=router.planFrame(sender,"proximity",300);
    router.replace(2n,[peers[0],peers[1],{...peers[2],canListen:false}]);
    assert.deepEqual(plan.consume(),{recipients:[{id:2n,generation:1n}],accountedBytes:300,outcome:"admitted"});
    assert.equal(router.planFrame(sender,"proximity",300).consume().outcome,"budget");
    router.replace(3n,peers);assert.equal(router.frameBudgetStats().accountedBytes,0);
    assert.throws(()=>new LocalVoiceRouter(30,32,8,1024,0),/frame budget/);
});

test("recipient blocks apply before selection in every mode, with exact synthetic generation scope",()=>{
    const router=new LocalVoiceRouter(30,1);
    const a=participant(1n,{radioChannel:1,phonePeer:{id:2n,generation:1n}});
    const b=participant(2n,{radioChannel:1,phonePeer:sender,blockedSenders:[sender]});
    const c=participant(3n,{radioChannel:1,x:5});
    router.replace(1n,[a,b,c]);
    assert.deepEqual(ids(router.route(sender,"proximity")),[3n]);
    assert.deepEqual(ids(router.route(sender,"radio")),[3n]);
    assert.deepEqual(router.route(sender,"phone"),[]);
    assert.deepEqual(ids(router.route(b,"phone")),[1n]); // directional policy
    const newer={...a,generation:2n};
    router.replace(2n,[newer,{...b,phonePeer:newer},c]);
    for(const mode of ["proximity","radio","phone"] as const) assert.deepEqual(ids(router.route(newer,mode)),[2n]);
});

test("recipient block policy is copied, bounded and atomically validated",()=>{
    const router=new LocalVoiceRouter();
    const blocked={...sender},list=[blocked];
    const a=participant(1n),b=participant(2n,{blockedSenders:list});
    router.replace(1n,[a,b]);blocked.generation=2n;list.length=0;
    assert.deepEqual(router.route(sender,"proximity"),[]);
    for(const invalid of [[{id:1n,generation:0n}],[{id:2n,generation:1n}],[sender,{...sender,generation:2n}],
        Array.from({length:MAX_VOICE_BLOCKED_SENDERS+1},(_,i)=>({id:BigInt(i+3),generation:1n}))]) {
        assert.throws(()=>router.replace(2n,[a,{...b,blockedSenders:invalid}]),/block policy/);
        assert.equal(router.stats().revision,1n);
        assert.deepEqual(router.route(sender,"proximity"),[]);
    }
    router.replace(2n,[a,{...b,blockedSenders:Array.from({length:MAX_VOICE_BLOCKED_SENDERS},(_,i)=>({id:BigInt(i+3),generation:1n}))}]);
    assert.deepEqual(ids(router.route(sender,"proximity")),[2n]);
});

test("pending plans honor new blocks, cannot add newly unblocked recipients, and charge only retained fanout",()=>{
    const router=new LocalVoiceRouter(30,32,8,1024,1000);
    const a=participant(1n,{radioChannel:1}),b=participant(2n,{radioChannel:1}),c=participant(3n,{radioChannel:1,blockedSenders:[sender]}),d=participant(4n,{radioChannel:1});
    router.replace(1n,[a,b,c,d]);
    const plan=router.plan(sender,"proximity"),frame=router.planFrame(sender,"radio",400);
    router.replace(2n,[a,{...b,blockedSenders:[sender]},{...c,blockedSenders:[]},d]);
    assert.deepEqual(ids(plan.consume()),[4n]);
    assert.deepEqual(frame.consume(),{recipients:[{id:4n,generation:1n}],accountedBytes:400,outcome:"admitted"});
    assert.equal(router.frameBudgetStats().accountedBytes,400);
    assert.deepEqual(ids(router.route(sender,"radio")),[3n,4n]);
});

const frameRequest=(p:VoiceParticipant,encodedBytes=100):LocalVoiceFrameRequest=>({sender:{id:p.id,generation:p.generation},mode:"proximity",encodedBytes});

test("fair voice batch rotates the first sender across accepted revisions independently of input order",()=>{
    const router=new LocalVoiceRouter(30,32,8,1024,200,"fair-batch");
    const peers=[participant(3n),participant(1n),participant(2n)];
    const winners:bigint[]=[];
    for(const revision of [1n,5n,22n,23n]) {
        router.replace(revision,peers);
        const results=router.admitFrameBatch(revision,peers.map(p=>frameRequest(p)).reverse());
        assert.equal(results.length,3);assert.ok(Object.isFrozen(results)&&Object.isFrozen(results[0])&&Object.isFrozen(results[0].sender));
        assert.deepEqual(results.map(r=>r.outcome),["admitted","budget","budget"]);
        assert.equal(results.reduce((sum,r)=>sum+r.accountedBytes,0),200);
        assert.equal(router.frameBudgetStats().accountedBytes,200);
        winners.push(results[0].sender.id);
    }
    assert.deepEqual(winners,[1n,2n,3n,1n]);
});

test("fair voice batch validates the complete exact revision and rejects mixing individual admission",()=>{
    const router=new LocalVoiceRouter(30,32,8,1024,1000,"fair-batch");
    const a=participant(1n),b=participant(2n),request=frameRequest(a),other=frameRequest(b);
    router.replace(1n,[a,b]);
    assert.throws(()=>router.plan(sender,"proximity"),/disabled/);
    assert.throws(()=>router.planFrame(sender,"proximity",100),/disabled/);
    assert.throws(()=>new LocalVoiceRouter().admitFrameBatch(1n,[request]),/disabled/);
    assert.throws(()=>new LocalVoiceRouter(30,32,8,1024,1000,"unknown" as never),/policy/);
    assert.throws(()=>router.admitFrameBatch(2n,[request]),/batch rejected/);
    for(const invalid of [[],[request,request],[request,{...other,encodedBytes:1201}],
        [request,{...other,mode:"unknown" as never}],[request,{...other,sender:{id:2n,generation:2n}}],
        [request,frameRequest(participant(3n))],Array(129).fill(request)]) {
        assert.throws(()=>router.admitFrameBatch(1n,invalid),/batch/);
        assert.equal(router.planBudgetStats().admitted,0);assert.equal(router.frameBudgetStats().accountedBytes,0);
    }
    assert.deepEqual(router.admitFrameBatch(1n,[other,request]).map(r=>r.sender.id),[1n,2n]);
    assert.throws(()=>router.replace(2n,[a,a]),/rejected/);
    assert.throws(()=>router.admitFrameBatch(1n,[request]),/batch rejected/);
    router.replace(4n,[a,b]);assert.throws(()=>router.admitFrameBatch(1n,[request]),/batch rejected/);
    assert.deepEqual(router.admitFrameBatch(4n,[other,request]).map(r=>r.sender.id),[2n,1n]);
});

test("fair voice batch honors work cap, whole-frame byte cap, and current recipient policy",()=>{
    const router=new LocalVoiceRouter(30,32,8,3,300,"fair-batch");
    const a=participant(1n),b=participant(2n,{blockedSenders:[sender]}),c=participant(3n),d=participant(4n);
    router.replace(1n,[a,b,c,d]);
    const results=router.admitFrameBatch(1n,[frameRequest(a,200),frameRequest(b,100),frameRequest(c,100),frameRequest(d,100)]);
    assert.deepEqual(results.map(r=>r.outcome),["budget","admitted","budget","empty"]);
    assert.deepEqual(ids(results[1].recipients),[1n,3n,4n]);assert.equal(results[1].accountedBytes,300);
    assert.equal(router.planBudgetStats().revisionDenied,1);assert.equal(router.planBudgetStats().admitted,3);
    assert.deepEqual(router.frameBudgetStats(),{accountedBytes:300,admittedFrames:1,deniedFrames:2,maxBytes:300});
    router.replace(2n,[a,c,d]); // prior first ID remains, skip departed B
    const next=router.admitFrameBatch(2n,[frameRequest(a),frameRequest(c),frameRequest(d)]);
    assert.equal(next[0].sender.id,3n);assert.equal(next[0].outcome,"admitted");
});

test("voice diagnostic snapshots expose precise identity-free aggregate batch outcomes and reset current only",()=>{
    const router=new LocalVoiceRouter(30,32,8,2,200,"fair-batch");
    const a=participant(11n),b=participant(22n),c=participant(33n);
    const initial=router.diagnostics();assert.equal(initial.batch?.current,null);assert.equal(initial.batch?.processing.samples,0);
    router.replace(1n,[a,b,c]);router.admitFrameBatch(1n,[frameRequest(a),frameRequest(b),frameRequest(c)]);
    const report=router.diagnostics();
    const counts={requests:3,admitted:1,budgetDenied:1,empty:1,recipientPairs:2,accountedBytes:200};
    assert.deepEqual(report.batch?.current,counts);assert.deepEqual(report.batch?.lifetime,{...counts,batches:1});
    assert.equal(report.plans.revisionDenied,1);assert.equal(report.fanout.remainingBytes,0);
    assert.ok(Object.isFrozen(report)&&Object.isFrozen(report.batch)&&Object.isFrozen(report.batch?.current)&&Object.isFrozen(report.batch?.lifetime));
    const serialized=JSON.stringify(report);assert.doesNotMatch(serialized,/"(?:id|generation|sender|recipients|radioChannel|dimension|phonePeer|blockedSenders)"/);
    assert.throws(()=>router.replace(2n,[a,a]),/rejected/);assert.deepEqual(router.diagnostics(),report);
    assert.throws(()=>router.admitFrameBatch(1n,[frameRequest(a)]),/rejected/);assert.deepEqual(router.diagnostics(),report);
    router.replace(2n,[a,b,c]);const reset=router.diagnostics();
    assert.equal(reset.batch?.current,null);assert.equal(reset.fanout.accountedBytes,0);assert.equal(reset.fanout.remainingBytes,200);
    assert.deepEqual(reset.batch?.lifetime,report.batch?.lifetime);assert.equal(reset.batch?.processing.samples,1);
    assert.equal(initial.batch?.lifetime.batches,0);assert.equal(report.batch?.current?.admitted,1);
});

test("voice diagnostic processing timing stays bounded across revisions while totals survive",()=>{
    const router=new LocalVoiceRouter(30,32,8,1024,200,"fair-batch");const a=participant(1n),b=participant(2n,{canListen:false});
    for(let i=1;i<=130;i++) {
        router.replace(BigInt(i),[a,b]);router.admitFrameBatch(BigInt(i),[frameRequest(a),frameRequest(b)]);
    }
    const report=router.diagnostics();assert.deepEqual(report.batch?.lifetime,{requests:260,admitted:130,budgetDenied:0,empty:130,recipientPairs:130,accountedBytes:13000,batches:130});
    const timing=report.batch!.processing;
    assert.equal(timing.samples,128);assert.ok(timing.p50Ms!>=0&&timing.p95Ms!>=timing.p50Ms!&&timing.p99Ms!>=timing.p95Ms!&&timing.maxMs!>=timing.p99Ms!);
    const individual=new LocalVoiceRouter();individual.replace(1n,[a,b]);individual.planFrame(b,"proximity",100).consume();
    assert.equal(individual.diagnostics().batch,null);assert.equal(individual.diagnostics().fanout.accountedBytes,100);
});
