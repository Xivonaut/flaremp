/** Original local readout demonstration; no external sources or server. */
import { createHash } from "node:crypto";
import { mkdir,mkdtemp,rm,writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AssetCatalog,MAX_TRANSFER_BYTES } from "../../sdk/fixture/assets.ts";
import { LocalAssetVisibility } from "../../sdk/fixture/asset-visibility.ts";
import { captureResourceReport,encodeResourceReport,formatResourceReport } from "../../sdk/fixture/asset-readout.ts";
import { ResourceReportHistory } from "../../sdk/fixture/asset-history.ts";
import { captureLocalClientReport,encodeLocalClientReport,formatLocalClientReport } from "../../sdk/fixture/client-readout.ts";
import { renderLocalClientHtml,renderLocalClientHistoryHtml } from "../../sdk/fixture/client-html.ts";
import { LocalClientReportHistory } from "../../sdk/fixture/client-history.ts";
import { LocalClientDiagnosticChannel } from "../../sdk/fixture/client-channel.ts";
import { LocalClientPanel } from "../../sdk/fixture/client-panel.ts";
import { LocalVoiceRouter } from "../../sdk/fixture/voice-routing.ts";
import assert from "node:assert/strict";

const args=process.argv.slice(2);
if(args.length>1||(args.length===1&&!['--json','--timeline','--client','--client-json','--client-html','--client-timeline','--client-timeline-html','--client-channel','--client-panel-html'].includes(args[0]))) throw new Error("usage: node examples/asset-fixture/inspector.ts [--json|--timeline|--client|--client-json|--client-html|--client-timeline|--client-timeline-html|--client-channel|--client-panel-html]");
const root=await mkdtemp(join(tmpdir(),"flare-resource-inspector-"));
try {
    const cache=join(root,"cache");
    await mkdir(cache);
    const bytes=Buffer.alloc(32768,0x46);
    const path=join(root,"original.bin");
    await writeFile(path,bytes,{flag:"wx"});
    const catalog=new AssetCatalog([{id:"original",length:bytes.length,sha256:createHash("sha256").update(bytes).digest("hex")}]);
    const owner=new LocalAssetVisibility(cache,catalog,new Map([["original",path]]),2,MAX_TRANSFER_BYTES,1);
    try {
        const history=args[0]==="--timeline"?new ResourceReportHistory(owner):undefined;
        const timelineVoice=args[0]==="--client-timeline"||args[0]==="--client-timeline-html"?new LocalVoiceRouter(30,32,8,1024,100,"fair-batch"):undefined;
        const clientHistory=timelineVoice?new LocalClientReportHistory(owner,timelineVoice):undefined;
        const channelVoice=args[0]==="--client-channel"||args[0]==="--client-panel-html"?new LocalVoiceRouter(30,32,8,1024,100,"fair-batch"):undefined;
        const channel=channelVoice?new LocalClientDiagnosticChannel(owner,channelVoice):undefined;
        const connection=channel?.connect(1n);
        const panel=args[0]==="--client-panel-html"?new LocalClientPanel():undefined;
        if(panel&&connection) panel.bind(connection.consumer);
        const start=performance.now();
        history?.sample(0);
        clientHistory?.sample(0);
        connection?.publisher.publish(0);
        const initial=panel?.prepare();
        owner.setDesired(1,[{slot:1,id:"original",priority:255},{slot:2,id:"original",priority:1}]);
        const step=owner.step();
        history?.sample(performance.now()-start);
        clientHistory?.sample(performance.now()-start);
        connection?.publisher.publish(performance.now()-start);
        await step.settled;
        assert.deepEqual(owner.read(1),bytes);
        assert.deepEqual(owner.read(2),bytes);
        const report=captureResourceReport(owner);
        assert.equal(report.visibility.ready,2);
        assert.equal(report.jobs.localLoads,1);
        if(history) {
            history.sample(performance.now()-start);
            owner.setDesired(2,[]);
            await owner.close();
            history.sample(performance.now()-start);
            assert.equal(history.summary().range?.admitted,1);
            assert.equal(history.summary().range?.encodedBytes,32832);
            console.log(history.encode());
        } else if(clientHistory&&timelineVoice) {
            const peers=[1n,2n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
            timelineVoice.replace(1n,peers);timelineVoice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
            clientHistory.sample(performance.now()-start);
            timelineVoice.replace(2n,[]);owner.setDesired(2,[]);await owner.close();clientHistory.sample(performance.now()-start);
            const range=clientHistory.summary().range;
            assert.equal(range?.resourceDeliveredBytes,32768);assert.equal(range?.voiceAdmitted,1);assert.equal(range?.voiceBudgetDenied,1);
            console.log(args[0]==="--client-timeline-html"?renderLocalClientHistoryHtml(clientHistory):clientHistory.encode());
        } else if(channel&&connection&&channelVoice) {
            const peers=[1n,2n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
            channelVoice.replace(1n,peers);channelVoice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
            connection.publisher.publish(performance.now()-start);
            if(panel) {
                if(initial?.kind!=="prepared") throw Error("expected initial panel ticket");
                assert.equal(panel.finish(initial.ticket),"stale");const ready=panel.prepare();if(ready.kind!=="prepared") throw Error("expected ready panel ticket");
                assert.equal(panel.finish(ready.ticket),"rendered");const frame=panel.display();assert.ok(frame);assert.equal(frame.sequence,3);assert.match(frame.html,/2 ready slots/);
                connection.disconnect();assert.equal(panel.display(),null);panel.detach();console.log(frame.html);
            } else {
                const latest=connection.consumer.take();assert.equal(latest?.sequence,3);assert.equal(latest?.report.resources.visibility.ready,2);
                assert.equal(latest?.report.voice.fanout.accountedBytes,100);assert.ok(latest&&connection.consumer.isCurrent(latest));
                connection.disconnect();assert.equal(connection.consumer.isCurrent(latest),false);
                const stats=channel.stats();assert.deepEqual(stats,{connections:1,offered:3,replaced:2,taken:1,discarded:0,connected:false,pending:0,lastEpoch:"1"});
                console.log(JSON.stringify({schemaVersion:1,scope:"local-synthetic",latest,stats}));
            }
        } else if(args[0]==="--client"||args[0]==="--client-json"||args[0]==="--client-html") {
            const voice=new LocalVoiceRouter(30,32,8,1024,100,"fair-batch");
            const peers=[1n,2n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
            voice.replace(1n,peers);voice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
            const client=captureLocalClientReport(owner,voice);
            assert.equal(client.resources.visibility.ready,2);assert.equal(client.voice.batch?.current?.admitted,1);assert.equal(client.voice.batch?.current?.budgetDenied,1);
            console.log(args[0]==="--client-html"?renderLocalClientHtml(client):args[0]==="--client-json"?encodeLocalClientReport(client):formatLocalClientReport(client));
        } else {
            console.log(args[0]==="--json"?encodeResourceReport(report):formatResourceReport(report));
        }
    } finally {await owner.close();}
} finally {await rm(root,{recursive:true,force:true});}
