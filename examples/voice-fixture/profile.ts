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
}
