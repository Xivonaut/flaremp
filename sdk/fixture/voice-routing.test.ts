import assert from "node:assert/strict";
import { test } from "node:test";
import { LocalVoiceRouter, MAX_VOICE_PARTICIPANTS, type VoiceParticipant } from "./voice-routing.ts";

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
