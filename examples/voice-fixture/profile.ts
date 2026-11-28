import assert from "node:assert/strict";
import { LocalVoiceRouter, MAX_VOICE_PARTICIPANTS, type VoiceParticipant } from "../../sdk/fixture/voice-routing.ts";

for(const dense of [false,true]) {
    const router=new LocalVoiceRouter();
    const peers:VoiceParticipant[]=Array.from({length:MAX_VOICE_PARTICIPANTS},(_,i)=>({
        id:BigInt(i+1),generation:1n,dimension:0,x:dense?i%16:i*100,y:dense?Math.floor(i/16):0,z:0,
        canSpeak:true,canListen:true,radioChannel:Math.floor(i/8)+1,
        phonePeer:{id:BigInt((i^1)+1),generation:1n},
    }));
    const samples:number[]=[];
    let proximity=0,radio=0,phone=0;
    for(let tick=1;tick<=100;tick++) {
        router.replace(BigInt(tick),peers);
        const start=performance.now();
        for(const source of peers) {
            proximity+=router.route(source,"proximity").length;
            radio+=router.route(source,"radio").length;
            phone+=router.route(source,"phone").length;
        }
        samples.push(performance.now()-start);
    }
    assert.equal(proximity,dense?100*128*32:0);assert.equal(radio,100*128*7);assert.equal(phone,100*128);
    samples.sort((a,b)=>a-b);
    const percentile=(p:number)=>samples[Math.ceil(samples.length*p)-1].toFixed(3);
    console.log(`voice_fixture layout=${dense?"dense":"distributed"} participants=128 snapshots=100 routes=38400 proximity_recipients=${proximity} radio_recipients=${radio} phone_recipients=${phone} local_routing_ms_p50=${percentile(.5)} p95=${percentile(.95)} p99=${percentile(.99)}`);
    const recheckSamples:number[]=[];
    let retained=0;
    for(let batch=0;batch<100;batch++) {
        const revision=BigInt(101+batch*2);router.replace(revision,peers);
        const plans=peers.map(source=>router.plan(source,"radio"));
        router.replace(revision+1n,peers.map(p=>({...p,canListen:p.id%2n===0n})));
        const start=performance.now();
        for(const plan of plans) retained+=plan.consume().length;
        recheckSamples.push(performance.now()-start);
    }
    assert.equal(retained,100*64*7); // four listening members per channel, self excluded for those four
    recheckSamples.sort((a,b)=>a-b);
    const recheckPercentile=(p:number)=>recheckSamples[Math.ceil(recheckSamples.length*p)-1].toFixed(3);
    console.log(`voice_fixture_recheck layout=${dense?"dense":"distributed"} plans=12800 retained_recipients=${retained} local_recheck_ms_p50=${recheckPercentile(.5)} p95=${recheckPercentile(.95)} p99=${recheckPercentile(.99)}`);
    router.replace(301n,peers);
    for(const source of peers) for(let attempt=0;attempt<9;attempt++) router.plan(source,"radio");
    const budget=router.planBudgetStats();
    assert.deepEqual(budget,{admitted:1024,senderDenied:128,revisionDenied:0,identityDenied:0,trackedSenders:128});
    console.log(`voice_fixture_budget layout=${dense?"dense":"distributed"} ${JSON.stringify(budget)}`);
    router.replace(302n,peers);
    for(const source of peers) router.planFrame(source,"radio",400).consume();
    const fanout=router.frameBudgetStats();
    assert.deepEqual(fanout,{accountedBytes:260400,admittedFrames:93,deniedFrames:35,maxBytes:262144});
    console.log(`voice_fixture_fanout layout=${dense?"dense":"distributed"} ${JSON.stringify(fanout)}`);
    router.replace(303n,peers.map(p=>({...p,blockedSenders:[p.phonePeer!]})));
    let blockedRadio=0,blockedPhone=0;
    for(const source of peers) {
        blockedRadio+=router.route(source,"radio").length;
        blockedPhone+=router.route(source,"phone").length;
    }
    assert.equal(blockedRadio,128*6);assert.equal(blockedPhone,0);
    console.log(`voice_fixture_blocks layout=${dense?"dense":"distributed"} participants=128 radio_recipients=${blockedRadio} phone_recipients=${blockedPhone}`);
}
