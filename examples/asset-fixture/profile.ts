/** Reproducible original local binary fixture, no copyrighted assets or network. */
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { mkdtemp, mkdir, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import assert from "node:assert/strict";
import { AssetCatalog, AssetReceiver, LocalAssetCache, loadLocalAsset, CHUNK_BYTES, VerifiedAsset, type AssetSpec } from "../../sdk/fixture/assets.ts";
import { encodeAssetCatalog, verifySignedAssetCatalog } from "../../sdk/fixture/signed-assets.ts";
import { LocalAssetJobs } from "../../sdk/fixture/asset-jobs.ts";
import { LocalAssetDemand } from "../../sdk/fixture/asset-demand.ts";
import { LocalAssetScene } from "../../sdk/fixture/asset-scene.ts";
import { LocalAssetVisibility } from "../../sdk/fixture/asset-visibility.ts";
import { LocalEntityAssets,type SyntheticEntity,type SyntheticEntityKind } from "../../sdk/fixture/entity-assets.ts";
import { encodeLocalFullView,syncLocalFullView,MAX_LOCAL_FULL_VIEW_BYTES } from "../../sdk/fixture/entity-view-frame.ts";
import { encodeLocalFullViewRecord,LocalFullViewRecordIngress,MAX_LOCAL_VIEW_RECORD_BYTES } from "../../sdk/fixture/entity-view-record.ts";
import { readLocalFullViewStream,MAX_LOCAL_VIEW_CHUNK_BYTES } from "../../sdk/fixture/entity-view-stream.ts";
import { LocalEntityAssetSession } from "../../sdk/fixture/entity-asset-session.ts";
import { Readable } from "node:stream";
import { setImmediate as nextTurn } from "node:timers/promises";
import { LocalFramedAssetReceiver, LocalAssetFrameSource, MAX_ASSET_FRAME_BYTES, encodeAssetChunkFrame } from "../../sdk/fixture/asset-frame.ts";
import { LocalFramedAssetCache } from "../../sdk/fixture/framed-asset-cache.ts";

const root = await mkdtemp(join(tmpdir(),"flare-asset-profile-"));
const assetCount = 8;
const length = 512 * 1024;
const warmRepeats = 3;
function percentile(samples: number[], value: number): string {
    const sorted = [...samples].sort((a,b)=>a-b);
    return sorted[Math.ceil(sorted.length*value/100)-1].toFixed(3);
}
try {
    const source = join(root,"source");
    const cacheRoot = join(root,"cache");
    await mkdir(source); await mkdir(cacheRoot);
    const specs: AssetSpec[] = [];
    for(let a=0;a<assetCount;a++) {
        const id = `synthetic-${a}`;
        const bytes = Buffer.alloc(length);
        for(let i=0;i<length;i++) bytes[i] = (i*31+(i>>>8)+a)&255;
        specs.push({id,length,sha256:createHash("sha256").update(bytes).digest("hex")});
        await writeFile(join(source,`${id}.bin`),bytes,{flag:"wx"});
    }
    const pin = { id: "synthetic-profile", revision: 1 };
    const { privateKey, publicKey } = generateKeyPairSync("ed25519"); // ephemeral local fixture only
    const manifest = encodeAssetCatalog(pin, new AssetCatalog(specs));
    const signature = sign(null, manifest, privateKey);
    const signatureSamples: number[] = [];
    const catalog = verifySignedAssetCatalog(manifest, signature, publicKey, pin);
    for (let i = 0; i < 100; i++) {
        const start = performance.now();
        const verified = verifySignedAssetCatalog(manifest, signature, publicKey, pin);
        signatureSamples.push(performance.now()-start);
        assert.deepEqual(verified.entries(), catalog.entries());
    }
    const receiver = new AssetReceiver(catalog);
    const cache = new LocalAssetCache(cacheRoot,catalog);
    const empty = await cache.audit();
    assert.equal(empty.missingBytes,catalog.declaredBytes);
    assert.equal(empty.verifiedBytes + empty.unusableBytes,0);
    const cold: number[] = [], warm: number[] = [];
    for(const spec of specs) {
        const start = performance.now();
        const result = await loadLocalAsset(catalog,cache,receiver,spec.id,join(source,`${spec.id}.bin`));
        cold.push(performance.now()-start);
        assert.equal(result.source,"local");
        assert.equal(result.bytes.length,length);
    }
    const reopened = new LocalAssetCache(cacheRoot,catalog);
    for(let repeat=0;repeat<warmRepeats;repeat++) for(const spec of specs) {
        const start = performance.now();
        const result = await loadLocalAsset(catalog,reopened,receiver,spec.id,join(root,"nonexistent-source.bin"));
        warm.push(performance.now()-start);
        assert.equal(result.source,"cache");
        assert.equal(result.bytes.length,length);
    }
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
    const auditStart = performance.now();
    const audit = await reopened.audit();
    const auditMs = performance.now()-auditStart;
    assert.equal(audit.verifiedBytes,catalog.declaredBytes);
    assert.equal(audit.entries.length,assetCount);
    assert.equal(audit.missingBytes + audit.unusableBytes,0);
    console.log(`original local asset fixture assets=${assetCount} bytes=${catalog.declaredBytes} chunk_bytes=${CHUNK_BYTES} cold_chunks=${assetCount*length/CHUNK_BYTES}`);
    for(const [mode,samples] of [["cold",cold],["warm",warm]] as const) console.log(`${mode} samples=${samples.length} p50_ms=${percentile(samples,50)} p95_ms=${percentile(samples,95)} p99_ms=${percentile(samples,99)} total_ms=${samples.reduce((a,b)=>a+b,0).toFixed(3)}`);
    console.log(`cache_hits=${warm.length}/${warm.length} skips_source=true; local filesystem/verification only; no network or engine`);
    console.log(`cache_audit entries=${audit.entries.length} verified_bytes=${audit.verifiedBytes} missing_bytes=${audit.missingBytes} unusable_bytes=${audit.unusableBytes} elapsed_ms=${auditMs.toFixed(3)}`);
    console.log(`signed_catalog bytes=${manifest.length} samples=${signatureSamples.length} p50_ms=${percentile(signatureSamples,50)} p95_ms=${percentile(signatureSamples,95)} p99_ms=${percentile(signatureSamples,99)}`);

    const jobsRoot = join(root,"jobs-cache");
    await mkdir(jobsRoot);
    const jobs = new LocalAssetJobs(jobsRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])));
    try {
        for (const mode of ["local","cache"] as const) {
            const start = performance.now();
            const completion: number[] = [];
            const batch = specs.map(s=>jobs.request(s.id).result.then(result=>{
                completion.push(performance.now()-start);
                assert.equal(result.source,mode);
                assert.equal(result.bytes.length,s.length);
            }));
            const peak = jobs.stats();
            assert.deepEqual(peak,{active:1,queued:assetCount-1,reservedBytes:catalog.declaredBytes,closed:false});
            await Promise.all(batch);
            assert.deepEqual(jobs.stats(),{active:0,queued:0,reservedBytes:0,closed:false});
            console.log(`asset_job_batch mode=${mode} jobs=${completion.length} peak_reserved_bytes=${peak.reservedBytes} peak_queued=${peak.queued} p50_completion_ms=${percentile(completion,50)} p95_completion_ms=${percentile(completion,95)} p99_completion_ms=${percentile(completion,99)}`);
        }
    } finally { await jobs.close(); }

    const demandRoot = join(root,"demand-cache");
    await mkdir(demandRoot);
    const demand = new LocalAssetDemand(demandRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])));
    try {
        for (const mode of ["local","cache"] as const) {
            const start = performance.now();
            const completion: number[] = [];
            const requests = Array.from({length:16},(_,i)=>{
                const spec = specs[i%4];
                return demand.request(i+1,spec.id).result.then(result=>{
                    completion.push(performance.now()-start);
                    assert.equal(result.source,mode);
                    assert.equal(result.bytes.length,spec.length);
                    assert.equal(createHash("sha256").update(result.bytes).digest("hex"),spec.sha256);
                });
            });
            const peak = demand.stats();
            assert.equal(peak.subscribers,16);
            assert.equal(peak.groups,4);
            assert.equal(peak.reservedDeliveryBytes,16*length);
            assert.equal(peak.jobs.reservedBytes,4*length);
            await Promise.all(requests);
            assert.equal(demand.stats().subscribers+demand.stats().groups+demand.stats().reservedDeliveryBytes,0);
            console.log(`asset_demand_batch mode=${mode} consumers=${completion.length} groups=${peak.groups} delivery_bytes=${peak.reservedDeliveryBytes} job_bytes=${peak.jobs.reservedBytes} p50_completion_ms=${percentile(completion,50)} p95_completion_ms=${percentile(completion,95)} p99_completion_ms=${percentile(completion,99)}`);
        }
    } finally { await demand.close(); }

    const sceneRoot = join(root,"scene-cache");
    await mkdir(sceneRoot);
    const scene = new LocalAssetScene(sceneRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])));
    try {
        const start = performance.now();
        const readiness: number[] = [];
        const requests = Array.from({length:16},(_,i)=>scene.request(i+1,specs[i%4].id));
        assert.deepEqual(scene.stats(),{pending:16,resident:0,uniqueContents:4,reservedBytes:4*length,residentBytes:0,closed:false});
        await Promise.all(requests.map((request,i)=>request.ready.then(ticket=>{
            readiness.push(performance.now()-start);
            assert.equal(createHash("sha256").update(scene.read(ticket)).digest("hex"),specs[i%4].sha256);
        })));
        const attachStart = performance.now();
        const extra = Array.from({length:16},(_,i)=>scene.request(i+17,specs[i%4].id));
        await Promise.all(extra.map(request=>request.ready));
        const attachMs = performance.now()-attachStart;
        const resident = scene.stats();
        assert.deepEqual(resident,{pending:0,resident:32,uniqueContents:4,reservedBytes:4*length,residentBytes:4*length,closed:false});
        for (const request of requests) assert.equal(scene.release(request.ticket),true);
        assert.equal(scene.stats().residentBytes,4*length);
        for (const request of extra) assert.equal(scene.release(request.ticket),true);
        assert.equal(scene.stats().residentBytes+scene.stats().reservedBytes,0);
        console.log(`asset_scene initial_slots=${requests.length} peak_slots=${resident.resident} unique_contents=${resident.uniqueContents} resident_bytes=${resident.residentBytes} initial_p50_ms=${percentile(readiness,50)} initial_p95_ms=${percentile(readiness,95)} initial_p99_ms=${percentile(readiness,99)} resident_attach_batch_ms=${attachMs.toFixed(3)} released_bytes=${scene.stats().residentBytes}`);
    } finally { await scene.close(); }

    const visibilityRoot = join(root,"visibility-cache");
    await mkdir(visibilityRoot);
    const visibility = new LocalAssetVisibility(visibilityRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])),8);
    try {
        const stepSamples: number[] = [], viewSamples: number[] = [];
        let starts=0,retired=0,peakBytes=0;
        for(let revision=1;revision<=4;revision++) {
            const start=performance.now();
            const desired=Array.from({length:32},(_,i)=>{
                const slot=(revision-1)*16+i+1;
                return {slot,id:specs[(slot-1)%assetCount].id,priority:(slot%8)*32};
            });
            retired+=visibility.setDesired(revision,desired);
            for(let i=0;i<4 && visibility.stats().waiting>0;i++) {
                const before=performance.now();
                const step=visibility.step();
                stepSamples.push(performance.now()-before);
                assert.ok(step.started>0 && step.started<=8);
                assert.equal(step.deferred+step.failed,0);
                starts+=step.started;
                await step.settled;
                peakBytes=Math.max(peakBytes,visibility.stats().scene.residentBytes);
            }
            viewSamples.push(performance.now()-start);
            assert.equal(visibility.stats().ready,32);
            for(const entry of desired) assert.equal(createHash("sha256").update(visibility.read(entry.slot)).digest("hex"),catalog.spec(entry.id).sha256);
        }
        retired+=visibility.setDesired(5,[]);
        assert.equal(visibility.stats().scene.reservedBytes,0);
        assert.equal(starts,80);
        assert.equal(retired,80);
        console.log(`asset_visibility views=4 slots_per_view=32 starts=${starts} retired=${retired} peak_resident_bytes=${peakBytes} steps=${stepSamples.length} step_p50_ms=${percentile(stepSamples,50)} step_p95_ms=${percentile(stepSamples,95)} step_p99_ms=${percentile(stepSamples,99)} convergence_p50_ms=${percentile(viewSamples,50)} convergence_p95_ms=${percentile(viewSamples,95)} convergence_p99_ms=${percentile(viewSamples,99)}`);
    } finally { await visibility.close(); }
    const framed = new LocalFramedAssetReceiver(catalog,1);
    const frameSamples:number[]=[];
    let uniqueFrameBytes=0,deliveredFrameBytes=0,duplicates=0,retries=0,uniqueFrames=0;
    for(const spec of specs) {
        const sourceBytes=await readFile(join(source,`${spec.id}.bin`));
        const start=performance.now();
        const ticket=framed.begin(spec.id);
        const frames=Array.from({length:Math.ceil(spec.length/CHUNK_BYTES)},(_,i)=>
            encodeAssetChunkFrame({epoch:framed.epoch,generation:ticket.generation,id:spec.id,
                offset:i*CHUNK_BYTES,bytes:sourceBytes.subarray(i*CHUNK_BYTES,(i+1)*CHUNK_BYTES)}));
        uniqueFrames+=frames.length;
        uniqueFrameBytes+=frames.reduce((total,frame)=>total+frame.length,0);
        for(let i=frames.length-1;i>=1;i--) {
            assert.equal(framed.receive(ticket,frames[i]),"accepted");
            deliveredFrameBytes+=frames[i].length;
        }
        assert.equal(framed.receive(ticket,frames[1]),"duplicate");
        deliveredFrameBytes+=frames[1].length; duplicates++;
        assert.throws(()=>framed.finish(ticket),/incomplete/);
        assert.equal(framed.receive(ticket,frames[0]),"accepted");
        deliveredFrameBytes+=frames[0].length; retries++;
        assert.deepEqual(framed.finish(ticket).bytes(),sourceBytes);
        frameSamples.push(performance.now()-start);
    }
    assert.deepEqual(framed.stats(),{active:0,reservedBytes:0});
    console.log(`asset_frames assets=${assetCount} payload_bytes=${catalog.declaredBytes} unique_frames=${uniqueFrames} unique_frame_bytes=${uniqueFrameBytes} delivered_frame_bytes=${deliveredFrameBytes} duplicates=${duplicates} explicit_retries=${retries} local_p50_ms=${percentile(frameSamples,50)} local_p95_ms=${percentile(frameSamples,95)} local_p99_ms=${percentile(frameSamples,99)}`);

    // Explicit, bounded local rounds: four concurrent synthetic transfers, no sockets or timer.
    const paced=new LocalFramedAssetReceiver(catalog,2);
    const budget=4*MAX_ASSET_FRAME_BYTES;
    const batchTimes:number[]=[];
    let firstFrames=0,omitted=0,recovered=0,encodedBytes=0,omittedBytes=0,peakBatch=0,peakReserved=0;
    for(let base=0;base<specs.length;base+=4) {
        const active=await Promise.all(specs.slice(base,base+4).map(async spec=>{
            const bytes=await readFile(join(source,`${spec.id}.bin`));
            const ticket=paced.begin(spec.id);
            return {ticket,bytes,source:new LocalAssetFrameSource(new VerifiedAsset(spec,bytes),paced.epoch,ticket),
                offsets:paced.missingOffsets(ticket)};
        }));
        peakReserved=Math.max(peakReserved,paced.stats().reservedBytes);
        for(let round=0;round<32 && active.some(a=>a.offsets.length>0);round++) {
            for(const a of active) {
                if(!a.offsets.length) continue;
                const start=performance.now();
                const batch=a.source.batch(a.offsets,budget);
                assert.ok(batch.frames.length>0 && batch.encodedBytes<=budget);
                a.offsets=a.offsets.slice(batch.frames.length);
                encodedBytes+=batch.encodedBytes;
                peakBatch=Math.max(peakBatch,batch.encodedBytes);
                for(const frame of [...batch.frames].reverse()) {
                    if(firstFrames++%20===0) {omitted++; omittedBytes+=frame.length; continue;}
                    paced.receive(a.ticket,frame);
                }
                batchTimes.push(performance.now()-start);
            }
        }
        for(const a of active) {
            assert.equal(a.offsets.length,0);
            for(let round=0;round<32 && paced.missingOffsets(a.ticket).length>0;round++) {
                const start=performance.now();
                const batch=a.source.batch(paced.missingOffsets(a.ticket),budget);
                assert.ok(batch.frames.length>0 && batch.encodedBytes<=budget);
                encodedBytes+=batch.encodedBytes;
                peakBatch=Math.max(peakBatch,batch.encodedBytes);
                for(const frame of batch.frames) {paced.receive(a.ticket,frame); recovered++;}
                batchTimes.push(performance.now()-start);
            }
            assert.deepEqual(paced.finish(a.ticket).bytes(),a.bytes);
        }
    }
    assert.equal(firstFrames,256);
    assert.equal(omitted,13);
    assert.equal(recovered,omitted);
    assert.equal(encodedBytes-omittedBytes,uniqueFrameBytes);
    assert.deepEqual(paced.stats(),{active:0,reservedBytes:0});
    console.log(`asset_budgeted_batches assets=${assetCount} first_frames=${firstFrames} omitted=${omitted} recovered=${recovered} generated_bytes=${encodedBytes} omitted_bytes=${omittedBytes} delivered_bytes=${encodedBytes-omittedBytes} cap_bytes=${budget} peak_batch_bytes=${peakBatch} peak_receiver_reserved_bytes=${peakReserved} batches=${batchTimes.length} local_p50_ms=${percentile(batchTimes,50)} local_p95_ms=${percentile(batchTimes,95)} local_p99_ms=${percentile(batchTimes,99)}`);
    const framedCacheRoot=join(root,"framed-cache");
    await mkdir(framedCacheRoot);
    const integrated=new LocalFramedAssetCache(framedCacheRoot,catalog,3);
    const integratedCold:number[]=[], integratedWarm:number[]=[];
    let cacheFrames=0,cacheFrameBytes=0,stored=0,warmHits=0;
    for(const spec of specs) {
        const bytes=await readFile(join(source,`${spec.id}.bin`));
        const start=performance.now();
        const opened=await integrated.open(spec.id);
        if(opened.kind!=="transfer") throw new Error("expected fresh framed cache miss");
        const sender=new LocalAssetFrameSource(new VerifiedAsset(spec,bytes),integrated.epoch,opened.ticket);
        for(let step=0;step<128 && integrated.missingOffsets(opened.ticket).length>0;step++) {
            const batch=sender.batch(integrated.missingOffsets(opened.ticket),budget);
            assert.ok(batch.frames.length>0 && batch.encodedBytes<=budget);
            for(const frame of [...batch.frames].reverse()) integrated.receive(opened.ticket,frame);
            cacheFrames+=batch.frames.length;cacheFrameBytes+=batch.encodedBytes;
        }
        const result=await integrated.finish(opened.ticket);
        assert.equal(result.status,"stored");stored++;
        assert.deepEqual(result.bytes,bytes);
        integratedCold.push(performance.now()-start);
    }
    const warmOwner=new LocalFramedAssetCache(framedCacheRoot,catalog,4);
    for(let round=0;round<warmRepeats;round++) {
        for(const spec of specs) {
            const start=performance.now();
            const opened=await warmOwner.open(spec.id);
            assert.equal(opened.kind,"cache");
            if(opened.kind!=="cache") throw new Error("expected framed cache hit");
            assert.equal(createHash("sha256").update(opened.bytes).digest("hex"),spec.sha256);
            integratedWarm.push(performance.now()-start);
            warmHits++;
        }
    }
    const integratedAudit=await new LocalAssetCache(framedCacheRoot,catalog).audit();
    assert.equal(integratedAudit.verifiedBytes,catalog.declaredBytes);
    assert.deepEqual(integrated.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.deepEqual(warmOwner.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.equal(cacheFrames,256);
    assert.equal(cacheFrameBytes,uniqueFrameBytes);
    console.log(`asset_framed_cache stored=${stored} warm_hits=${warmHits} cold_frames=${cacheFrames} cold_encoded_bytes=${cacheFrameBytes} verified_bytes=${integratedAudit.verifiedBytes} cold_p50_ms=${percentile(integratedCold,50)} cold_p95_ms=${percentile(integratedCold,95)} cold_p99_ms=${percentile(integratedCold,99)} warm_p50_ms=${percentile(integratedWarm,50)} warm_p95_ms=${percentile(integratedWarm,95)} warm_p99_ms=${percentile(integratedWarm,99)}`);
    const framedVisibilityRoot=join(root,"framed-visibility-cache");
    await mkdir(framedVisibilityRoot);
    const desired=Array.from({length:32},(_,i)=>({slot:i+1,id:specs[i%assetCount].id,priority:255-i}));
    for(const mode of ["cold","warm"] as const) {
        // Warm owner deliberately has no valid source paths; only verified disk cache can satisfy it.
        const paths=new Map(specs.map(s=>[s.id,mode==="cold"?join(source,`${s.id}.bin`):join(root,"missing",s.id)]));
        const owner=new LocalAssetVisibility(framedVisibilityRoot,catalog,paths,8,catalog.declaredBytes,mode==="cold"?5:6);
        const samples:number[]=[];
        const start=performance.now();
        let started=0;
        try {
            owner.setDesired(1,desired);
            for(let step=0;step<32 && owner.stats().waiting>0;step++) {
                const before=performance.now();
                const result=owner.step();
                assert.ok(result.started>0 && result.started<=8);
                assert.equal(result.deferred+result.failed,0);
                await result.settled;
                samples.push(performance.now()-before);
                started+=result.started;
            }
            assert.equal(owner.stats().ready,32);
            const residency=owner.stats().scene;
            for(const entry of desired) assert.equal(createHash("sha256").update(owner.read(entry.slot)).digest("hex"),catalog.spec(entry.id).sha256);
            const elapsed=performance.now()-start;
            assert.equal(owner.setDesired(2,[]),32);
            assert.equal(owner.stats().scene.reservedBytes,0);
            const metrics=owner.diagnostics();
            assert.equal(metrics.admitted,8);
            assert.equal(metrics.localLoads,mode==="cold"?8:0);
            assert.equal(metrics.cacheHits,mode==="warm"?8:0);
            assert.equal(metrics.deliveredBytes,catalog.declaredBytes);
            assert.equal(metrics.queueWait.samples,8);
            assert.equal(metrics.service.samples,8);
            assert.equal(metrics.peakJobs,8);
            assert.equal(metrics.peakReservedBytes,catalog.declaredBytes);
            assert.deepEqual(metrics.frames,{acceptedFrames:mode==="cold"?256:0,duplicateFrames:0,
                encodedBytes:mode==="cold"?uniqueFrameBytes:0});
            assert.equal(metrics.failed+metrics.cancelledQueued+metrics.cancelledActive+metrics.backpressure,0);
            assert.equal(metrics.cacheCapacityDenied,0);
            console.log(`asset_framed_visibility mode=${mode} ready_slots=${started} unique_contents=${residency.uniqueContents} resident_bytes=${residency.residentBytes} steps=${samples.length} step_p50_ms=${percentile(samples,50)} step_p95_ms=${percentile(samples,95)} step_p99_ms=${percentile(samples,99)} convergence_ms=${elapsed.toFixed(3)}`);
            console.log(`asset_job_diagnostics mode=${mode} ${JSON.stringify(metrics)}`);
        } finally {await owner.close();}
    }
    assert.equal((await new LocalAssetCache(framedVisibilityRoot,catalog).audit()).verifiedBytes,catalog.declaredBytes);
    const budgetRoot=join(root,"budgeted-cache");
    await mkdir(budgetRoot);
    const cacheLimit=4*length;
    const budgetOwner=new LocalAssetVisibility(budgetRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])),
        8,catalog.declaredBytes,7,cacheLimit);
    const budgetStart=performance.now();
    try {
        budgetOwner.setDesired(1,specs.map((s,i)=>({slot:i+1,id:s.id,priority:255-i})));
        await budgetOwner.step().settled;
        const elapsed=performance.now()-budgetStart;
        const observed=budgetOwner.stats(),metrics=budgetOwner.diagnostics();
        assert.equal(observed.ready,4);
        assert.equal(observed.failed,4);
        assert.equal(metrics.localLoads,4);
        assert.equal(metrics.failed,4);
        assert.equal(metrics.cacheCapacityDenied,4);
        assert.deepEqual(metrics.frames,{acceptedFrames:128,duplicateFrames:0,encodedBytes:uniqueFrameBytes/2});
        for(let i=0;i<4;i++) assert.equal(createHash("sha256").update(budgetOwner.read(i+1)).digest("hex"),specs[i].sha256);
        assert.equal(budgetOwner.step().started,0);
        budgetOwner.setDesired(2,[]);
        assert.equal(budgetOwner.stats().scene.reservedBytes,0);
        const audited=new LocalAssetCache(budgetRoot,catalog,cacheLimit);
        assert.deepEqual(await audited.capacity(),{limitBytes:cacheLimit,knownBytes:cacheLimit,availableBytes:0,overBudget:false});
        assert.equal((await audited.audit()).verifiedBytes,cacheLimit);
        console.log(`asset_cache_capacity limit_bytes=${cacheLimit} known_bytes=${cacheLimit} admitted=${observed.ready} rejected=${observed.failed} cache_capacity_denied=${metrics.cacheCapacityDenied} accepted_frames=${metrics.frames?.acceptedFrames} encoded_bytes=${metrics.frames?.encodedBytes} job_reserved_bytes=${metrics.current.reservedBytes} settle_ms=${elapsed.toFixed(3)}`);
    } finally {await budgetOwner.close();}
    // Explicit local repair of a missing original source while the other slot stays resident.
    const recoveryRoot=join(root,"recovery-cache"),restored=join(root,"restored-original.bin");
    await mkdir(recoveryRoot);
    const recoveryCatalog=new AssetCatalog(specs.slice(0,2));
    const recovery=new LocalAssetVisibility(recoveryRoot,recoveryCatalog,new Map([
        [specs[0].id,restored],[specs[1].id,join(source,`${specs[1].id}.bin`)],
    ]),2,2*length,8);
    try {
        recovery.setDesired(1,[{slot:1,id:specs[0].id,priority:255},{slot:2,id:specs[1].id,priority:1}]);
        await recovery.step().settled;
        assert.equal(recovery.stats().retryEligible,1);
        assert.equal(recovery.stats().ready,1);
        await writeFile(restored,await readFile(join(source,`${specs[0].id}.bin`)),{flag:"wx"});
        const recoveryStart=performance.now();
        assert.equal(recovery.rearmFailed(1,[1]),1);
        assert.equal(recovery.diagnostics().admitted,2);
        assert.equal(recovery.state(2),"ready");
        await recovery.step().settled;
        const elapsed=performance.now()-recoveryStart,metrics=recovery.diagnostics();
        assert.equal(recovery.stats().ready,2);
        assert.equal(recovery.stats().rearmedSlots,1);
        assert.equal(metrics.admitted,3);
        assert.equal(metrics.failed,1);
        assert.equal(metrics.localLoads,2);
        assert.equal(metrics.current.reservedBytes,0);
        assert.equal(metrics.frames?.acceptedFrames,64);
        for(let i=0;i<2;i++) assert.equal(createHash("sha256").update(recovery.read(i+1)).digest("hex"),specs[i].sha256);
        console.log(`asset_visibility_recovery ready_slots=${recovery.stats().ready} rearmed_slots=${recovery.stats().rearmedSlots} physical_jobs=${metrics.admitted} failed_jobs=${metrics.failed} accepted_frames=${metrics.frames?.acceptedFrames} reserved_bytes=${metrics.current.reservedBytes} recovery_ms=${elapsed.toFixed(3)}`);
    } finally {await recovery.close();}
    const entityRoot=join(root,"entity-assets");await mkdir(entityRoot);
    const kinds:SyntheticEntityKind[]=["player","vehicle","npc","object"];
    const entityOwner=new LocalEntityAssets(entityRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])),
        {player:specs[0].id,vehicle:specs[1].id,npc:specs[2].id,object:specs[3].id},1n,9n,64,16,4*length,9);
    try {
        const remote:SyntheticEntity[]=Array.from({length:511},(_,i)=>({id:BigInt(i+2),kind:kinds[i%4],dimension:0,x:i+1,y:0,z:0}));
        for(const [tick,x,offset] of [[1n,0,0],[2n,512,447]] as const) {
            const encoded=encodeLocalFullView({epoch:9n,tick,entities:[{id:1n,kind:"player",dimension:0,x,y:0,z:0},...remote]});
            assert.equal(encoded.length,MAX_LOCAL_FULL_VIEW_BYTES);
            const start=performance.now();
            const projection=syncLocalFullView(entityOwner,encoded,9n);
            assert.deepEqual(projection,{selected:64,omitted:447,retired:tick===1n?0:64});
            for(let i=0;i<4;i++) {const step=entityOwner.step();assert.equal(step.started,16);await step.settled;}
            const settled=performance.now()-start,report=entityOwner.stats().report;
            assert.equal(report.visibility.ready,64);
            assert.equal(report.residency.uniqueContents,4);
            assert.equal(report.jobs.current.reservedBytes,0);
            assert.equal(report.jobs.localLoads,4);
            assert.equal(report.jobs.admitted,tick===1n?4:8);
            assert.equal(report.jobs.cacheHits,tick===1n?0:4);
            assert.equal(report.jobs.failed,0);
            for(let i=offset;i<offset+64;i++) assert.equal(createHash("sha256").update(entityOwner.read(remote[i].id)).digest("hex"),specs[i%4].sha256);
            console.log(`entity_asset_projection tick=${tick} view_entities=512 local_full_view_bytes=${encoded.length} selected=${projection.selected} omitted=${projection.omitted} retired=${projection.retired} ready=${report.visibility.ready} physical_jobs=${report.jobs.admitted} cache_hits=${report.jobs.cacheHits} resident_bytes=${report.residency.residentBytes} settle_ms=${settled.toFixed(3)}`);
        }
    } finally {await entityOwner.close();}
    const mailboxRoot=join(root,"latest-view-mailbox");await mkdir(mailboxRoot);
    const mailbox=new LocalEntityAssets(mailboxRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])),
        {player:specs[0].id,vehicle:specs[1].id,npc:specs[2].id,object:specs[3].id},1n,10n,64,16,4*length,10);
    const ingress=new LocalFullViewRecordIngress(mailbox,10n);
    try {
        const remote:SyntheticEntity[]=Array.from({length:511},(_,i)=>({id:BigInt(i+2),kind:kinds[i%4],dimension:0,x:i+1,y:0,z:0}));
        const offersMs:number[]=[],applyMs:number[]=[],bursts=30,perBurst=10;
        let peakPartialPayload=0,recordBytes=0;
        for(let burst=0;burst<bursts;burst++) {
            const x=burst%2===0?0:512,offset=x===0?0:447;
            for(let i=0;i<perBurst;i++) {
                const tick=BigInt(burst*perBurst+i+1);
                const offeredX=i===perBurst-1?x:512-x;
                const frame=encodeLocalFullView({epoch:10n,tick,entities:[{id:1n,kind:"player",dimension:0,x:offeredX,y:0,z:0},...remote]});
                const record=encodeLocalFullViewRecord(frame);
                assert.equal(record.length,MAX_LOCAL_VIEW_RECORD_BYTES);recordBytes+=record.length;
                const start=performance.now();
                assert.deepEqual(ingress.push(record.subarray(0,2)),{consumed:2,outcome:null});
                assert.deepEqual(ingress.push(record.subarray(2,9)),{consumed:7,outcome:null});
                peakPartialPayload=Math.max(peakPartialPayload,ingress.stats().payloadReservedBytes);
                assert.deepEqual(ingress.push(record.subarray(9)),{consumed:record.length-9,outcome:i===0?"queued":"replaced"});
                offersMs.push(performance.now()-start);
            }
            assert.equal(mailbox.mailboxStats().pending,1);
            assert.equal(mailbox.mailboxStats().pendingEntities,512);
            const start=performance.now();
            assert.deepEqual(mailbox.applyLatest(),{selected:64,omitted:447,retired:burst===0?0:64});
            for(let i=0;i<4;i++) {const step=mailbox.step();assert.equal(step.started,16);await step.settled;}
            applyMs.push(performance.now()-start);
            const report=mailbox.stats().report;
            assert.equal(report.visibility.ready,64);
            assert.equal(report.jobs.current.reservedBytes,0);
            for(let i=offset;i<offset+64;i++) assert.equal(createHash("sha256").update(mailbox.read(remote[i].id)).digest("hex"),specs[i%4].sha256);
            assert.equal(mailbox.state(remote[x===0?510:0].id),undefined);
        }
        const report=mailbox.stats();
        assert.deepEqual(report.mailbox,{offered:300,coalesced:270,applied:30,discarded:0,pending:0,pendingEntities:0});
        assert.equal(report.report.jobs.admitted,120);
        assert.equal(report.report.jobs.localLoads,4);
        assert.equal(report.report.jobs.cacheHits,116);
        assert.equal(report.report.jobs.failed,0);
        ingress.finish();
        assert.deepEqual(ingress.stats(),{closed:true,bufferedBytes:0,payloadReservedBytes:0,accepted:300,coalesced:270});
        assert.equal(peakPartialPayload,MAX_LOCAL_FULL_VIEW_BYTES);
        console.log(`entity_asset_record_mailbox offered=300 applied=30 coalesced=270 record_bytes=${recordBytes} peak_partial_payload=${peakPartialPayload} peak_pending_views=1 ready=${report.report.visibility.ready} physical_jobs=${report.report.jobs.admitted} cache_hits=${report.report.jobs.cacheHits} offer_p50_ms=${percentile(offersMs,50)} offer_p95_ms=${percentile(offersMs,95)} offer_p99_ms=${percentile(offersMs,99)} apply_settle_p50_ms=${percentile(applyMs,50)} apply_settle_p95_ms=${percentile(applyMs,95)} apply_settle_p99_ms=${percentile(applyMs,99)}`);
    } finally {ingress.close();await mailbox.close();}
    const readerRoot=join(root,"async-view-reader");await mkdir(readerRoot);
    const readerOwner=new LocalEntityAssets(readerRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])),
        {player:specs[0].id,vehicle:specs[1].id,npc:specs[2].id,object:specs[3].id},1n,11n,64,16,4*length,11);
    try {
        const remotes:SyntheticEntity[]=Array.from({length:511},(_,i)=>({id:BigInt(i+2),kind:kinds[i%4],dimension:0,x:i+1,y:0,z:0}));
        async function* originalRecords() {
            for(let i=1;i<=300;i++) {
                const x=i%2===0?512:0;
                const record=encodeLocalFullViewRecord(encodeLocalFullView({epoch:11n,tick:BigInt(i),entities:[
                    {id:1n,kind:"player",dimension:0,x,y:0,z:0},...remotes]}));
                yield record.subarray(0,2);await nextTurn();
                yield record.subarray(2,9);await nextTurn();
                yield record.subarray(9);await nextTurn();
            }
        }
        const readable=Readable.from(originalRecords(),{objectMode:false});
        const started=performance.now();
        const received=await readLocalFullViewStream(readable,readerOwner,11n,{maxRecords:300,maxBytes:300*MAX_LOCAL_VIEW_RECORD_BYTES});
        const ingestionMs=performance.now()-started;
        assert.equal(received.records,300);assert.equal(received.coalesced,299);
        assert.equal(received.bytes,300*MAX_LOCAL_VIEW_RECORD_BYTES);
        assert.ok(received.peakChunkBytes<=MAX_LOCAL_VIEW_CHUNK_BYTES);
        assert.ok(received.peakPartialPayloadBytes<=MAX_LOCAL_FULL_VIEW_BYTES);
        assert.ok(readable.destroyed);
        assert.equal(readerOwner.stats().report.jobs.admitted,0);
        assert.equal(readerOwner.mailboxStats().pending,1);
        const appliedAt=performance.now();
        assert.deepEqual(readerOwner.applyLatest(),{selected:64,omitted:447,retired:0});
        for(let i=0;i<4;i++) {const step=readerOwner.step();assert.equal(step.started,16);await step.settled;}
        const applyMs=performance.now()-appliedAt,report=readerOwner.stats().report;
        assert.equal(report.visibility.ready,64);assert.equal(report.jobs.admitted,4);
        assert.equal(report.jobs.current.reservedBytes,0);
        for(let i=447;i<511;i++) assert.equal(createHash("sha256").update(readerOwner.read(remotes[i].id)).digest("hex"),specs[i%4].sha256);
        console.log(`entity_asset_async_reader records=${received.records} coalesced=${received.coalesced} bytes=${received.bytes} chunks=${received.chunks} peak_chunk_bytes=${received.peakChunkBytes} peak_partial_payload=${received.peakPartialPayloadBytes} ready=${report.visibility.ready} physical_jobs=${report.jobs.admitted} ingest_ms=${ingestionMs.toFixed(3)} apply_settle_ms=${applyMs.toFixed(3)}`);
    } finally {await readerOwner.close();}
    const sessionRoot=join(root,"entity-asset-session");await mkdir(sessionRoot);
    const session=new LocalEntityAssetSession(sessionRoot,catalog,new Map(specs.map(s=>[s.id,join(source,`${s.id}.bin`)])),
        {player:specs[0].id,vehicle:specs[1].id,npc:specs[2].id,object:specs[3].id},
        {backend:"framed",maxSelected:64,maxStarts:16,maxResidentBytes:4*length,maxKnownCacheBytes:4*length});
    try {
        const remote:SyntheticEntity[]=Array.from({length:511},(_,i)=>({id:BigInt(i+2),kind:kinds[i%4],dimension:0,x:i+1,y:0,z:0}));
        for(let cycle=0;cycle<3;cycle++) {
            const epoch=BigInt(cycle+1),x=cycle%2===0?0:512,offset=x===0?0:447;
            const connection=session.connect(1n,epoch);
            const record=encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick:0n,entities:[{id:1n,kind:"player",dimension:0,x,y:0,z:0},...remote]}));
            const start=performance.now();
            await connection.ingest(Readable.from([record.subarray(0,2),record.subarray(2)],{objectMode:false}));
            assert.deepEqual(connection.applyLatest(),{selected:64,omitted:447,retired:0});
            for(let i=0;i<4;i++) {const step=connection.step();assert.equal(step.started,16);await step.settled;}
            const elapsed=performance.now()-start,report=session.stats().owner!.report;
            assert.equal(report.visibility.ready,64);assert.equal(report.jobs.admitted,4);
            assert.equal(report.jobs.localLoads,cycle===0?4:0);assert.equal(report.jobs.cacheHits,cycle===0?0:4);
            assert.equal(report.jobs.backend,"framed");assert.equal(report.jobs.frames?.acceptedFrames,cycle===0?4*length/CHUNK_BYTES:0);
            assert.equal(report.jobs.current.reservedBytes,0);
            for(let i=offset;i<offset+64;i++) assert.equal(createHash("sha256").update(connection.read(remote[i].id)).digest("hex"),specs[i%4].sha256);
            const drainStart=performance.now();await connection.disconnect();const drainMs=performance.now()-drainStart;
            assert.equal(session.stats().owner,null);
            console.log(`entity_asset_session epoch=${epoch} backend=framed ready=64 local_loads=${report.jobs.localLoads} cache_hits=${report.jobs.cacheHits} frames=${report.jobs.frames?.acceptedFrames} encoded_bytes=${report.jobs.frames?.encodedBytes} final_reservations=0 ingest_apply_ms=${elapsed.toFixed(3)} disconnect_ms=${drainMs.toFixed(3)}`);
        }
        const lifecycle=session.lifecycleReport();
        assert.equal(lifecycle.totals.drained,3);assert.equal(lifecycle.totals.readCompleted,3);
        assert.equal(lifecycle.totals.physicalJobs,12);assert.equal(lifecycle.totals.cacheHits,8);
        assert.equal(lifecycle.totals.acceptedBytes,3*MAX_LOCAL_VIEW_RECORD_BYTES);
        console.log(`entity_asset_session_lifecycle ${JSON.stringify(lifecycle)}`);
    } finally {await session.disconnect();}
} finally { await rm(root,{recursive:true,force:true}); }
