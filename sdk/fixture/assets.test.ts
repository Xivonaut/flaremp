import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { spawn, spawnSync } from "node:child_process";
import { mkdtemp, mkdir, readFile, readdir, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { PassThrough, Readable } from "node:stream";
import { setImmediate as nextTurn } from "node:timers/promises";
import { test, type TestContext } from "node:test";
import { AssetCatalog, AssetReceiver, LocalAssetCache, VerifiedAsset, loadLocalAsset, CHUNK_BYTES, MAX_ASSET_BYTES, MAX_ASSETS, MAX_CATALOG_BYTES, MAX_TRANSFERS, AssetCacheCapacityError } from "./assets.ts";
import { encodeAssetCatalog, verifySignedAssetCatalog, MAX_SIGNED_CATALOG_BYTES } from "./signed-assets.ts";
import { LocalAssetJobs, MAX_ASSET_JOBS } from "./asset-jobs.ts";
import { LocalAssetDemand, MAX_ASSET_DEMANDS } from "./asset-demand.ts";
import { LocalAssetScene } from "./asset-scene.ts";
import { LocalAssetVisibility, MAX_VISIBILITY_STARTS } from "./asset-visibility.ts";
import { ASSET_CHUNK_HEADER_BYTES, MAX_ASSET_FRAME_BYTES, MAX_ASSET_BATCH_BYTES, encodeAssetChunkFrame, decodeAssetChunkFrame, LocalFramedAssetReceiver, LocalAssetFrameSource } from "./asset-frame.ts";
import { LocalFramedAssetCache, loadLocalFramedAsset } from "./framed-asset-cache.ts";
import { AssetTimingWindow, ASSET_TIMING_WINDOW, saturatingAdd } from "./asset-metrics.ts";
import { captureResourceReport,encodeResourceReport,formatResourceReport,RESOURCE_REPORT_VERSION } from "./asset-readout.ts";
import { captureLocalClientReport,encodeLocalClientReport,formatLocalClientReport } from "./client-readout.ts";
import { renderLocalClientHtml,MAX_LOCAL_CLIENT_HTML_BYTES,renderLocalClientHistoryHtml,MAX_LOCAL_CLIENT_HISTORY_HTML_BYTES } from "./client-html.ts";
import { LocalClientReportHistory,LOCAL_CLIENT_HISTORY_LIMIT } from "./client-history.ts";
import { LocalClientDiagnosticChannel } from "./client-channel.ts";
import { LocalClientPanel } from "./client-panel.ts";
import { LocalVoiceRouter } from "./voice-routing.ts";
import { ResourceReportHistory,RESOURCE_HISTORY_LIMIT } from "./asset-history.ts";
import { LocalEntityAssets,MAX_SYNTHETIC_VIEW_ENTITIES,type SyntheticEntity,type EntityAssetBindings } from "./entity-assets.ts";
import { decodeLocalFullView,encodeLocalFullView,syncLocalFullView,offerLocalFullView,MAX_LOCAL_FULL_VIEW_BYTES } from "./entity-view-frame.ts";
import { encodeLocalFullViewRecord,LocalFullViewRecordIngress,MAX_LOCAL_VIEW_RECORD_BYTES } from "./entity-view-record.ts";
import { readLocalFullViewStream,MAX_LOCAL_VIEW_CHUNK_BYTES } from "./entity-view-stream.ts";
import { readFourFixturePipe } from "./entity-view-pipe-test-support.ts";
import { LocalEntityAssetSession } from "./entity-asset-session.ts";

function data(length = CHUNK_BYTES * 3 + 7, seed = 0): Buffer { return Buffer.from(Array.from({ length }, (_, i) => (i * 31 + (i >>> 8) + seed) & 255)); }
function spec(id: string, bytes: Buffer) { return { id, length: bytes.length, sha256: createHash("sha256").update(bytes).digest("hex") }; }
function parts(bytes: Buffer): [number, Buffer][] {
    const result: [number, Buffer][] = [];
    for (let offset = 0; offset < bytes.length; offset += CHUNK_BYTES) result.push([offset, bytes.subarray(offset, offset+CHUNK_BYTES)]);
    return result;
}
async function setup(t: TestContext) {
    const root = await mkdtemp(join(tmpdir(), "flare-asset-test-"));
    t.after(() => rm(root, { recursive: true, force: true }));
    const cacheRoot = join(root, "cache");
    await mkdir(cacheRoot);
    const bytes = data();
    const item = spec("synthetic-coast", bytes);
    const catalog = new AssetCatalog([item]);
    const source = join(root, "original-data.bin");
    await writeFile(source, bytes);
    return { root, cacheRoot, bytes, item, catalog, source, cache: new LocalAssetCache(cacheRoot, catalog), receiver: new AssetReceiver(catalog) };
}

test("signed local catalog authenticates exact canonical asset pins and supports verified cache", async (t) => {
    const { item, bytes, cacheRoot, source } = await setup(t);
    const alias = { ...item, id: "alias" };
    const pin = { id: "original-fixture", revision: 2 };
    const { privateKey, publicKey } = generateKeyPairSync("ed25519");
    const canonical = encodeAssetCatalog(pin, new AssetCatalog([item, alias]));
    assert.deepEqual(canonical, encodeAssetCatalog(pin, new AssetCatalog([alias, item])));
    const signature = sign(null, canonical, privateKey);
    const catalog = verifySignedAssetCatalog(canonical, signature, publicKey, pin);
    assert.deepEqual(catalog.entries(), [alias, item]);
    canonical.fill(0);
    signature.fill(0);
    const cache = new LocalAssetCache(cacheRoot, catalog);
    assert.deepEqual(await loadLocalAsset(catalog, cache, new AssetReceiver(catalog), item.id, source), { source: "local", bytes });
    assert.deepEqual(await cache.read(alias.id), bytes);
    assert.equal((await cache.audit()).verifiedBytes, bytes.length);
});

test("signed catalog rejects tampering, wrong trust anchor, identity and revision", () => {
    const pin = { id: "original-fixture", revision: 2 };
    const { privateKey, publicKey } = generateKeyPairSync("ed25519");
    const wrong = generateKeyPairSync("ed25519").publicKey;
    const item = spec("asset", data(8));
    const canonical = encodeAssetCatalog(pin, new AssetCatalog([item]));
    const signature = sign(null, canonical, privateKey);
    const mutation = Buffer.from(canonical);
    mutation[mutation.length - 2] ^= 1;
    assert.throws(() => verifySignedAssetCatalog(mutation, signature, publicKey, pin), /signature/);
    const badSignature = Buffer.from(signature); badSignature[0] ^= 1;
    assert.throws(() => verifySignedAssetCatalog(canonical, badSignature, publicKey, pin), /signature/);
    assert.throws(() => verifySignedAssetCatalog(canonical, signature, wrong, pin), /signature/);
    assert.throws(() => verifySignedAssetCatalog(canonical, signature, privateKey, pin), /public key/);
    assert.throws(() => verifySignedAssetCatalog(canonical, signature, generateKeyPairSync("x25519").publicKey, pin), /public key/);
    assert.throws(() => verifySignedAssetCatalog(canonical, signature, publicKey, { ...pin, revision: 3 }), /revision/);
    assert.throws(() => verifySignedAssetCatalog(canonical, signature, publicKey, { ...pin, id: "other" }), /identity/);
    assert.throws(() => verifySignedAssetCatalog(canonical, signature.subarray(1), publicKey, pin), /bounds/);
    assert.throws(() => verifySignedAssetCatalog(Buffer.alloc(MAX_SIGNED_CATALOG_BYTES+1), signature, publicKey, pin), /bounds/);
});

test("even correctly signed malformed or noncanonical catalogs are rejected", () => {
    const pin = { id: "original-fixture", revision: 1 };
    const { privateKey, publicKey } = generateKeyPairSync("ed25519");
    const digest = spec("asset", data(8)).sha256;
    const header = "FLARE-ASSET-CATALOG/1\noriginal-fixture\n1\n";
    const records = [
        "", `asset 08 ${digest}\n`, `asset 8 ${digest}\r\n`,
        `asset 8 ${digest}\nasset 8 ${digest}\n`,
        `z 8 ${digest}\na 8 ${digest}\n`,
        `asset 8 ${digest}\nother 9 ${digest}\n`,
        `asset 8 ${digest}`, `asset 8 ${digest.toUpperCase()}\n`,
        `../asset 8 ${digest}\n`, `asset 8 ${digest}\n\n`,
        Array.from({length:MAX_ASSETS+1}, (_, i) => `a${i} 8 ${digest}\n`).join(""),
    ];
    for (const record of records) {
        const bytes = Buffer.from(header + record);
        assert.throws(() => verifySignedAssetCatalog(bytes, sign(null, bytes, privateKey), publicKey, pin));
    }
    assert.throws(() => encodeAssetCatalog({ ...pin, revision: 0 }, new AssetCatalog([spec("asset", data(8))])), /revision/);
});

test("maximum signed catalog stays bounded and round trips", () => {
    const pin = { id: "a".repeat(48), revision: 0xffff_ffff };
    const { privateKey, publicKey } = generateKeyPairSync("ed25519");
    const catalog = new AssetCatalog(Array.from({length: MAX_ASSETS}, (_, i) => ({
        id: "a".repeat(46) + String(i).padStart(2,"0"),
        length: MAX_CATALOG_BYTES / MAX_ASSETS,
        sha256: String(i).padStart(64,"0"),
    })));
    const encoded = encodeAssetCatalog(pin, catalog);
    assert.ok(encoded.length <= MAX_SIGNED_CATALOG_BYTES);
    const verified = verifySignedAssetCatalog(encoded, sign(null, encoded, privateKey), publicKey, pin);
    assert.equal(verified.entries().length, MAX_ASSETS);
    assert.equal(verified.declaredBytes, MAX_CATALOG_BYTES);
});

test("catalog enforces exact digest, portable identifiers and aggregate limits", () => {
    const bytes = data(10);
    const item = spec("asset", bytes);
    for (const bad of [ { ...item, id: "../outside" }, { ...item, length: 0 }, { ...item, length: MAX_ASSET_BYTES+1 }, { ...item, length: 0.5 }, { ...item, sha256: "not-a-digest" }, { ...item, sha256: item.sha256.toUpperCase() } ]) assert.throws(() => new AssetCatalog([bad]));
    assert.throws(() => new AssetCatalog([item, item]), /duplicate/);
    assert.throws(() => new AssetCatalog(Array.from({length:MAX_ASSETS+1}, (_,i)=>({...item,id:`r${i}`}))), /count/);
    const large = Array.from({length:MAX_CATALOG_BYTES/MAX_ASSET_BYTES+1}, (_,i)=>({id:`r${i}`,length:MAX_ASSET_BYTES,sha256:String(i).padStart(64,"0")}));
    assert.throws(() => new AssetCatalog(large), /byte limit/);
    assert.throws(() => new AssetCatalog([item, {...item,id:"other",length:11}]), /conflicting digest length/);
    const catalog = new AssetCatalog([item]);
    assert.equal(catalog.declaredBytes, 10);
    assert.throws(() => catalog.spec("missing"), /trusted catalog/);
});

test("original asset chunk frame round trips exact bounded bytes and copies mutable input", () => {
    const bytes=data(CHUNK_BYTES);
    const frame={epoch:0xffff_ffff,generation:Number.MAX_SAFE_INTEGER,id:"a".repeat(48),offset:MAX_ASSET_BYTES-CHUNK_BYTES,bytes};
    const encoded=encodeAssetChunkFrame(frame);
    assert.equal(encoded.length,MAX_ASSET_FRAME_BYTES);
    assert.equal(encoded.subarray(0,4).toString(),"FAC1");
    assert.equal(encoded.readUInt32LE(4),frame.epoch);
    assert.equal(encoded.readBigUInt64LE(8),BigInt(frame.generation));
    assert.equal(encoded.readUInt32LE(16),frame.offset);
    const decoded=decodeAssetChunkFrame(encoded);
    assert.deepEqual(decoded,frame);
    const copy=Buffer.from(decoded.bytes);
    encoded.fill(0); bytes.fill(0);
    assert.deepEqual(decoded.bytes,copy);
});

test("asset frame rejects wrong version/reserved fields, length, encoding and out-of-range values", () => {
    const frame={epoch:1,generation:1,id:"asset",offset:0,bytes:data(4)};
    const good=encodeAssetChunkFrame(frame);
    for(const bad of [good.subarray(0,good.length-1),Buffer.concat([good,Buffer.from([0])]),Buffer.alloc(MAX_ASSET_FRAME_BYTES+1)]) {
        assert.throws(()=>decodeAssetChunkFrame(bad),/length/);
    }
    for(const mutate of [
        (b:Buffer)=>{b[0]=0;},(b:Buffer)=>{b[23]=1;},(b:Buffer)=>{b[22]=0;},
        (b:Buffer)=>{b[ASSET_CHUNK_HEADER_BYTES]=0xe1;},(b:Buffer)=>{b.writeUInt32LE(0,4);},
        (b:Buffer)=>{b.writeBigUInt64LE(2n**53n,8);},(b:Buffer)=>{b.writeUInt32LE(1,16);},
    ]) {
        const bad=Buffer.from(good); mutate(bad);
        assert.throws(()=>decodeAssetChunkFrame(bad));
    }
    for(const changed of [{epoch:0},{generation:0},{generation:Infinity},{id:"../path"},{offset:1},{offset:MAX_ASSET_BYTES},{bytes:Buffer.alloc(0)},{bytes:Buffer.alloc(CHUNK_BYTES+1)}]) {
        assert.throws(()=>encodeAssetChunkFrame({...frame,...changed}));
    }
});

test("framed receiver reorders, deduplicates, requires complete exact catalog bytes and recovers omissions", () => {
    const bytes=data(CHUNK_BYTES*2+7);
    const catalog=new AssetCatalog([spec("asset",bytes)]);
    const receiver=new LocalFramedAssetReceiver(catalog,7);
    const ticket=receiver.begin("asset");
    const frames=parts(bytes).map(([offset,chunk])=>encodeAssetChunkFrame({epoch:7,...ticket,offset,bytes:chunk}));
    assert.equal(receiver.receive(ticket,frames[2]),"accepted");
    assert.equal(receiver.receive(ticket,frames[0]),"accepted");
    assert.equal(receiver.receive(ticket,frames[0]),"duplicate");
    assert.throws(()=>receiver.finish(ticket),/incomplete/);
    assert.throws(()=>receiver.receive(ticket,encodeAssetChunkFrame({epoch:7,...ticket,offset:CHUNK_BYTES,bytes:data(3)})),/chunk bounds/);
    assert.equal(receiver.receive(ticket,frames[1]),"accepted");
    assert.deepEqual(receiver.finish(ticket).bytes(),bytes);
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
});

test("framed receiver fences stale epochs, generations, foreign tickets and rejects conflicting content", () => {
    const bytes=data(20);
    const catalog=new AssetCatalog([spec("asset",bytes)]);
    const old=new LocalFramedAssetReceiver(catalog,1), receiver=new LocalFramedAssetReceiver(catalog,2);
    const oldTicket=old.begin("asset"), ticket=receiver.begin("asset");
    const frame=(epoch:number,generation:number,id:string,payload:Uint8Array)=>encodeAssetChunkFrame({epoch,generation,id,offset:0,bytes:payload});
    assert.throws(()=>receiver.receive(ticket,frame(1,ticket.generation,"asset",bytes)),/scope/);
    assert.throws(()=>receiver.receive(ticket,frame(2,ticket.generation,"other",bytes)),/scope/);
    assert.throws(()=>receiver.receive(oldTicket,frame(2,oldTicket.generation,"asset",bytes)),/stale/);
    assert.equal(receiver.cancel(ticket),true);
    const fresh=receiver.begin("asset");
    assert.throws(()=>receiver.receive(fresh,frame(2,ticket.generation,"asset",bytes)),/scope/);
    assert.equal(receiver.receive(fresh,frame(2,fresh.generation,"asset",bytes)),"accepted");
    assert.throws(()=>receiver.receive(fresh,frame(2,fresh.generation,"asset",data(20,1))),/conflicting/);
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
    const wrong=receiver.begin("asset");
    receiver.receive(wrong,frame(2,wrong.generation,"asset",data(20,1)));
    assert.throws(()=>receiver.finish(wrong),/integrity/);
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
});

test("missing offsets are exact bounded immutable snapshots scoped to the current ticket", () => {
    const bytes=data(CHUNK_BYTES*2+7);
    const catalog=new AssetCatalog([spec("asset",bytes),spec("other",data(1))]);
    const receiver=new LocalFramedAssetReceiver(catalog,7), foreign=new LocalFramedAssetReceiver(catalog,8);
    const ticket=receiver.begin("asset"), other=receiver.begin("other");
    const source=new LocalAssetFrameSource(new VerifiedAsset(catalog.spec("asset"),bytes),7,ticket);
    const initial=receiver.missingOffsets(ticket);
    assert.deepEqual(initial,[0,CHUNK_BYTES,2*CHUNK_BYTES]);
    assert.ok(Object.isFrozen(initial));
    assert.throws(()=>receiver.missingOffsets(foreign.begin("asset")),/stale/);
    receiver.receive(ticket,source.batch([CHUNK_BYTES],MAX_ASSET_BATCH_BYTES).frames[0]);
    assert.deepEqual(receiver.missingOffsets(ticket),[0,2*CHUNK_BYTES]);
    assert.deepEqual(initial,[0,CHUNK_BYTES,2*CHUNK_BYTES]);
    assert.deepEqual(receiver.missingOffsets(other),[0]);
    assert.equal(receiver.cancel(ticket),true);
    assert.throws(()=>receiver.missingOffsets(ticket),/stale/);
    const fresh=receiver.begin("asset");
    assert.deepEqual(receiver.missingOffsets(fresh),initial);
    assert.throws(()=>receiver.receive(fresh,source.batch([0],MAX_ASSET_BATCH_BYTES).frames[0]),/scope/);
});

test("asset frame source obeys exact encoded byte budget with isolated copies and short tail", () => {
    const bytes=data(CHUNK_BYTES*2+7), item=spec("asset",bytes);
    const catalog=new AssetCatalog([item]), receiver=new LocalFramedAssetReceiver(catalog,4);
    const ticket=receiver.begin(item.id);
    const source=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),4,ticket);
    const overhead=ASSET_CHUNK_HEADER_BYTES+item.id.length;
    const full=overhead+CHUNK_BYTES;
    assert.deepEqual(source.batch([0,CHUNK_BYTES],full-1),{frames:[],encodedBytes:0});
    const first=source.batch(receiver.missingOffsets(ticket),full);
    assert.equal(first.encodedBytes,full);
    assert.equal(first.frames.length,1);
    first.frames[0].fill(0);
    const resent=source.batch([0],full);
    assert.deepEqual(decodeAssetChunkFrame(resent.frames[0]).bytes,bytes.subarray(0,CHUNK_BYTES));
    receiver.receive(ticket,resent.frames[0]);
    const tail=source.batch(receiver.missingOffsets(ticket),full+overhead+7);
    assert.equal(tail.encodedBytes,full+overhead+7);
    assert.equal(tail.frames.length,2);
    for(const frame of [...tail.frames].reverse()) receiver.receive(ticket,frame);
    assert.deepEqual(receiver.missingOffsets(ticket),[]);
    assert.deepEqual(receiver.finish(ticket).bytes(),bytes);
    assert.throws(()=>receiver.missingOffsets(ticket),/stale/);
});

test("asset frame source rejects invalid budget or entire invalid offset list before return", () => {
    const bytes=data(CHUNK_BYTES*2+7), item=spec("asset",bytes);
    const verified=new VerifiedAsset(item,bytes), ticket={id:"asset",generation:1};
    for(const [epoch,scope] of [[0,ticket],[1,{...ticket,id:"other"}],[1,{...ticket,generation:0}]] as const) {
        assert.throws(()=>new LocalAssetFrameSource(verified,epoch,scope),/scope/);
    }
    const source=new LocalAssetFrameSource(verified,1,ticket);
    for(const budget of [0,NaN,1.5,MAX_ASSET_BATCH_BYTES+1]) assert.throws(()=>source.batch([0],budget),/bounds/);
    for(const offsets of [[0,0],[CHUNK_BYTES,0],[0,1],[0,3*CHUNK_BYTES],[0,NaN],Array(2),[0,CHUNK_BYTES,2*CHUNK_BYTES,3*CHUNK_BYTES]]) {
        assert.throws(()=>source.batch(offsets,1),/bounds|offsets/);
    }
    assert.deepEqual(source.batch([],1),{frames:[],encodedBytes:0});
});

test("maximum-size source and missing snapshot remain bounded across explicit rounds", () => {
    const bytes=Buffer.alloc(MAX_ASSET_BYTES,0x2a), item=spec("maximum",bytes);
    const catalog=new AssetCatalog([item]), receiver=new LocalFramedAssetReceiver(catalog,42);
    const ticket=receiver.begin(item.id), source=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),42,ticket);
    assert.equal(receiver.missingOffsets(ticket).length,128);
    let rounds=0, count=0;
    while(receiver.missingOffsets(ticket).length>0 && rounds++<128) {
        const batch=source.batch(receiver.missingOffsets(ticket),MAX_ASSET_BATCH_BYTES);
        assert.ok(batch.frames.length>0 && batch.encodedBytes<=MAX_ASSET_BATCH_BYTES);
        assert.equal(batch.encodedBytes,batch.frames.reduce((sum,frame)=>sum+frame.length,0));
        count+=batch.frames.length;
        for(const frame of batch.frames) receiver.receive(ticket,frame);
    }
    assert.equal(count,128);
    assert.deepEqual(receiver.finish(ticket).bytes(),bytes);
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
});

test("framed cache publishes complete verified bytes then serves independent warm hits", async t => {
    const {item,bytes,catalog,cacheRoot,cache}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,3);
    const opened=await owner.open(item.id);
    assert.equal(opened.kind,"transfer");
    if(opened.kind!=="transfer") throw new Error("expected transfer");
    const ticket=opened.ticket;
    const sender=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),owner.epoch,ticket);
    const frames=sender.batch(owner.missingOffsets(ticket),MAX_ASSET_BATCH_BYTES).frames;
    for(const frame of frames.slice(1).reverse()) owner.receive(ticket,frame);
    assert.equal(owner.receive(ticket,frames[1]),"duplicate");
    await assert.rejects(owner.finish(ticket),/incomplete/);
    assert.deepEqual(owner.stats(),{phase:"receiving",active:1,reservedBytes:bytes.length});
    assert.equal((await cache.audit()).verifiedBytes,0);
    assert.deepEqual(owner.missingOffsets(ticket),[0]);
    owner.receive(ticket,sender.batch(owner.missingOffsets(ticket),MAX_ASSET_BATCH_BYTES).frames[0]);
    const result=await owner.finish(ticket);
    assert.equal(result.status,"stored");
    assert.deepEqual(result.bytes,bytes);
    result.bytes.fill(0);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    await assert.rejects(owner.finish(ticket),/stale/);
    const warm=await owner.open(item.id);
    assert.deepEqual(warm,{kind:"cache",bytes});
    if(warm.kind!=="cache") throw new Error("expected cache hit");
    warm.bytes.fill(0);
    assert.deepEqual(await owner.open(item.id),{kind:"cache",bytes});
});

test("framed cache fences concurrent and stale operations and permits explicit retry", async t=>{
    const {item,bytes,catalog,cacheRoot}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,7);
    const pending=owner.open(item.id);
    assert.equal(owner.stats().phase,"checking");
    await assert.rejects(owner.open(item.id),/busy/);
    const opened=await pending;
    if(opened.kind!=="transfer") throw new Error("expected transfer");
    const old=opened.ticket;
    assert.equal(owner.cancel({...old}),false);
    assert.equal(owner.cancel(old),true);
    const fresh=await owner.open(item.id);
    if(fresh.kind!=="transfer") throw new Error("expected transfer");
    assert.throws(()=>owner.missingOffsets(old),/stale/);
    assert.throws(()=>owner.receive(old,Buffer.alloc(0)),/stale/);
    assert.throws(()=>owner.receive(fresh.ticket,Buffer.alloc(0)),/length/);
    assert.equal(owner.stats().active,1);
    const sender=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),7,fresh.ticket);
    for(const frame of sender.batch(owner.missingOffsets(fresh.ticket),MAX_ASSET_BATCH_BYTES).frames) owner.receive(fresh.ticket,frame);
    const finishing=owner.finish(fresh.ticket);
    assert.equal(owner.stats().phase,"publishing");
    await assert.rejects(owner.open(item.id),/busy/);
    assert.equal(owner.cancel(fresh.ticket),false);
    assert.deepEqual((await finishing).bytes,bytes);
    assert.equal(owner.stats().phase,"idle");
});

test("framed cache never publishes conflicts or digest mismatches and rejects corrupted cache hits", async t=>{
    const {item,bytes,catalog,cacheRoot,cache}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,9);
    const begin=async()=>{
        const opened=await owner.open(item.id);
        if(opened.kind!=="transfer") throw new Error("expected transfer");
        return opened.ticket;
    };
    const frame=(ticket:ReturnType<AssetReceiver["begin"]>,offset:number,payload:Buffer)=>
        encodeAssetChunkFrame({epoch:9,...ticket,offset,bytes:payload});
    const old=await begin();
    const first=bytes.subarray(0,CHUNK_BYTES);
    owner.receive(old,frame(old,0,first));
    assert.throws(()=>owner.receive(old,frame(old,0,data(CHUNK_BYTES,1))),/conflicting/);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    const incorrect=await begin();
    for(const [offset,chunk] of parts(data(bytes.length,1))) owner.receive(incorrect,frame(incorrect,offset,chunk));
    await assert.rejects(owner.finish(incorrect),/integrity/);
    assert.equal((await cache.audit()).verifiedBytes,0);
    assert.equal(owner.stats().phase,"idle");
    const correct=await begin();
    for(const [offset,chunk] of parts(bytes)) owner.receive(correct,frame(correct,offset,chunk));
    await owner.finish(correct);
    const path=join(cacheRoot,`sha256-${item.sha256}.bin`);
    await writeFile(path,data(bytes.length,2));
    await assert.rejects(owner.open(item.id),/integrity/);
    assert.deepEqual(await readFile(path),data(bytes.length,2));
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
});

test("framed cache aborts checking or publication without retained reservations", async t=>{
    const {item,bytes,catalog,cacheRoot,cache}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,10);
    const checking=new AbortController();
    const pending=owner.open(item.id,checking.signal);
    checking.abort(new Error("cancel check"));
    await assert.rejects(pending,/cancel check/);
    assert.equal(owner.stats().phase,"idle");
    const opened=await owner.open(item.id);
    if(opened.kind!=="transfer") throw new Error("expected transfer");
    const sender=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),10,opened.ticket);
    for(const frame of sender.batch(owner.missingOffsets(opened.ticket),MAX_ASSET_BATCH_BYTES).frames) owner.receive(opened.ticket,frame);
    const publishing=new AbortController();
    const result=owner.finish(opened.ticket,publishing.signal);
    publishing.abort(new Error("cancel publication"));
    await assert.rejects(result,/cancel publication/);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.equal((await cache.audit()).verifiedBytes,0);
    const fresh=await owner.open(item.id);
    if(fresh.kind!=="transfer") throw new Error("expected transfer");
    const aborted=new AbortController();aborted.abort(new Error("cancel early"));
    await assert.rejects(owner.finish(fresh.ticket,aborted.signal),/cancel early/);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
});

test("framed cache handles intervening publishers without replacing existing content", async t=>{
    const {item,bytes,catalog,cacheRoot,cache}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,11);
    const prepare=async()=>{
        const opened=await owner.open(item.id);
        if(opened.kind!=="transfer") throw new Error("expected transfer");
        const sender=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),11,opened.ticket);
        for(const frame of sender.batch(owner.missingOffsets(opened.ticket),MAX_ASSET_BATCH_BYTES).frames) owner.receive(opened.ticket,frame);
        return opened.ticket;
    };
    const ticket=await prepare();
    const path=join(cacheRoot,`sha256-${item.sha256}.bin`);
    const corrupt=data(bytes.length,2);
    await writeFile(path,corrupt,{flag:"wx"});
    await assert.rejects(owner.finish(ticket),/integrity/);
    assert.deepEqual(await readFile(path),corrupt);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    await rm(path); // only this test's own deliberately corrupt fixture
    const fresh=await prepare();
    assert.equal(await cache.put(item.id,new VerifiedAsset(item,bytes)),"stored");
    assert.deepEqual(await owner.finish(fresh),{status:"hit",bytes});
    assert.equal(owner.stats().phase,"idle");
});

test("cache budget admits exact unique bytes, aliases and verified hits without replacing data",async t=>{
    const {item,bytes,cacheRoot}=await setup(t);
    const alias={...item,id:"alias"},otherBytes=data(12,6),other=spec("other",otherBytes);
    const catalog=new AssetCatalog([item,alias,other]);
    for(const invalid of [-1,NaN,1.5,MAX_CATALOG_BYTES+1]) assert.throws(()=>new LocalAssetCache(cacheRoot,catalog,invalid),/capacity/);
    const cache=new LocalAssetCache(cacheRoot,catalog,bytes.length);
    assert.deepEqual(await cache.capacity(),{limitBytes:bytes.length,knownBytes:0,availableBytes:bytes.length,overBudget:false});
    assert.equal(await cache.put(item.id,new VerifiedAsset(item,bytes)),"stored");
    assert.equal(await cache.put(alias.id,new VerifiedAsset(alias,bytes)),"hit");
    await assert.rejects(cache.put(other.id,new VerifiedAsset(other,otherBytes)),AssetCacheCapacityError);
    assert.deepEqual(await cache.capacity(),{limitBytes:bytes.length,knownBytes:bytes.length,availableBytes:0,overBudget:false});
    assert.deepEqual(await cache.read(alias.id),bytes);
    assert.equal(await cache.read(other.id),undefined);
    assert.equal((await readdir(cacheRoot)).length,1);
    const smaller=new LocalAssetCache(cacheRoot,catalog,0);
    assert.deepEqual(await smaller.capacity(),{limitBytes:0,knownBytes:bytes.length,availableBytes:0,overBudget:true});
    assert.equal(await smaller.put(item.id,new VerifiedAsset(item,bytes)),"hit");
    await assert.rejects(smaller.put(other.id,new VerifiedAsset(other,otherBytes)),AssetCacheCapacityError);
});

test("cache budget counts same-length corrupt content, rejects wrong-size entries and never scans unknown files",async t=>{
    const {item,bytes,cacheRoot}=await setup(t);
    const otherBytes=data(6,2),other=spec("other",otherBytes);
    const catalog=new AssetCatalog([item,other]);
    const cache=new LocalAssetCache(cacheRoot,catalog,bytes.length);
    const path=join(cacheRoot,`sha256-${item.sha256}.bin`);
    await writeFile(path,data(bytes.length,9));
    await writeFile(join(cacheRoot,"unknown.bin"),Buffer.alloc(200));
    assert.equal((await cache.capacity()).knownBytes,bytes.length);
    assert.equal((await cache.audit()).unusableBytes,bytes.length);
    await assert.rejects(cache.put(other.id,new VerifiedAsset(other,otherBytes)),AssetCacheCapacityError);
    await writeFile(path,Buffer.alloc(1));
    await assert.rejects(cache.capacity(),/file type or length/);
    await assert.rejects(cache.put(other.id,new VerifiedAsset(other,otherBytes)),/file type or length/);
    assert.equal((await readFile(join(cacheRoot,"unknown.bin"))).length,200);
    assert.equal(await cache.read(other.id),undefined);
});

test("framed cache capacity failure releases reservation and preserves previously verified content",async t=>{
    const {item,bytes,cacheRoot,source}=await setup(t);
    const otherBytes=data(12,3),other=spec("other",otherBytes),catalog=new AssetCatalog([item,other]);
    const otherPath=join(cacheRoot,"original-other.bin");
    await writeFile(otherPath,otherBytes);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,38,bytes.length);
    assert.deepEqual(await loadLocalFramedAsset(catalog,owner,item.id,source),{source:"local",bytes});
    await assert.rejects(loadLocalFramedAsset(catalog,owner,other.id,otherPath),AssetCacheCapacityError);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.deepEqual(await loadLocalFramedAsset(catalog,owner,item.id,source),{source:"cache",bytes});
    const audit=await new LocalAssetCache(cacheRoot,catalog).audit();
    assert.equal(audit.verifiedBytes,bytes.length);
    assert.equal(audit.missingBytes,otherBytes.length);
});

test("capacity preflight rejects a miss before source I/O or receiver reservation in both local backends",async t=>{
    const {item,bytes,root,cacheRoot}=await setup(t);
    const catalog=new AssetCatalog([item]);
    const cache=new LocalAssetCache(cacheRoot,catalog,0),receiver=new AssetReceiver(catalog);
    const absent=join(root,"absent-source");
    let begins=0;
    const begin=receiver.begin.bind(receiver);
    receiver.begin=(id)=>{begins++;return begin(id);};
    await assert.rejects(loadLocalAsset(catalog,cache,receiver,item.id,absent),AssetCacheCapacityError);
    assert.equal(begins,0);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,40,0);
    await assert.rejects(owner.open(item.id),AssetCacheCapacityError);
    await assert.rejects(loadLocalFramedAsset(catalog,owner,item.id,absent),AssetCacheCapacityError);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.deepEqual(owner.diagnostics(),{acceptedFrames:0,duplicateFrames:0,encodedBytes:0});
    const original=new LocalAssetCache(cacheRoot,catalog);
    await original.put(item.id,new VerifiedAsset(item,bytes));
    assert.deepEqual(await loadLocalAsset(catalog,cache,receiver,item.id,absent),{source:"cache",bytes});
    assert.deepEqual(await loadLocalFramedAsset(catalog,owner,item.id,absent),{source:"cache",bytes});
});

test("successful preflight is advisory and publication rechecks intervening known occupancy",async t=>{
    const {item,bytes,cacheRoot}=await setup(t);
    const otherBytes=data(bytes.length,12),other=spec("other",otherBytes),catalog=new AssetCatalog([item,other]);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,41,bytes.length);
    const opened=await owner.open(item.id);
    if(opened.kind!=="transfer") throw Error("expected transfer");
    const sender=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),41,opened.ticket);
    for(const frame of sender.batch(owner.missingOffsets(opened.ticket),MAX_ASSET_BATCH_BYTES).frames) owner.receive(opened.ticket,frame);
    const separate=new LocalAssetCache(cacheRoot,catalog);
    await separate.put(other.id,new VerifiedAsset(other,otherBytes));
    await assert.rejects(owner.finish(opened.ticket),AssetCacheCapacityError);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.equal(await separate.read(item.id),undefined);
    assert.deepEqual(await separate.read(other.id),otherBytes);
});

test("capacity preflight checks known invalid entries and cancellation without publishing",async t=>{
    const {item,bytes,cacheRoot}=await setup(t);
    const otherBytes=data(4,2),other=spec("other",otherBytes),catalog=new AssetCatalog([item,other]);
    const cache=new LocalAssetCache(cacheRoot,catalog,bytes.length+otherBytes.length);
    const aborted=new AbortController();aborted.abort();
    await assert.rejects(cache.prepare(item.id,aborted.signal),{name:"AbortError"});
    assert.equal(await cache.prepare(item.id),undefined);
    await writeFile(join(cacheRoot,`sha256-${other.sha256}.bin`),Buffer.alloc(1));
    await assert.rejects(cache.prepare(item.id),/file type or length/);
    assert.equal(await cache.read(item.id),undefined);
});

test("out-of-order exact chunks, identical duplicates and defensive copies", () => {
    const bytes = data();
    const catalog = new AssetCatalog([spec("asset", bytes)]);
    const receiver = new AssetReceiver(catalog);
    const ticket = receiver.begin("asset");
    const chunks = parts(bytes).reverse();
    for (const [offset, chunk] of chunks) {
        const copy = Buffer.from(chunk);
        assert.equal(receiver.receive(ticket, offset, copy), "accepted");
        assert.equal(receiver.receive(ticket, offset, copy), "duplicate");
        copy.fill(0);
    }
    const verified = receiver.finish(ticket);
    assert.deepEqual(verified.bytes(), bytes);
    verified.bytes().fill(0);
    assert.deepEqual(verified.bytes(), bytes);
    assert.deepEqual(receiver.stats(), {active:0,reservedBytes:0});
    assert.throws(() => receiver.finish(ticket), /stale/);
});

test("reject malformed offset, chunk and incomplete finish without consuming valid state", () => {
    const bytes = data();
    const receiver = new AssetReceiver(new AssetCatalog([spec("asset",bytes)]));
    const ticket = receiver.begin("asset");
    for (const [offset, chunk] of [[-1,bytes.subarray(0,CHUNK_BYTES)], [1,bytes.subarray(0,CHUNK_BYTES)], [NaN,bytes.subarray(0,CHUNK_BYTES)], [0,Buffer.alloc(CHUNK_BYTES+1)], [CHUNK_BYTES*3,Buffer.alloc(CHUNK_BYTES)]] as [number,Buffer][]) assert.throws(() => receiver.receive(ticket,offset,chunk), /bounds/);
    assert.throws(() => receiver.finish(ticket), /incomplete/);
    for (const [offset, chunk] of parts(bytes)) receiver.receive(ticket,offset,chunk);
    assert.deepEqual(receiver.finish(ticket).bytes(),bytes);
});

test("conflicting duplicate and complete hash mismatch release slots and never verify", () => {
    const bytes = data();
    const receiver = new AssetReceiver(new AssetCatalog([spec("asset", bytes)]));
    let ticket = receiver.begin("asset");
    receiver.receive(ticket,0,bytes.subarray(0,CHUNK_BYTES));
    assert.throws(() => receiver.receive(ticket,0,Buffer.alloc(CHUNK_BYTES)), /conflicting/);
    assert.equal(receiver.stats().active,0);
    ticket = receiver.begin("asset");
    const damaged = Buffer.from(bytes); damaged[5] ^= 1;
    for (const [offset, chunk] of parts(damaged)) receiver.receive(ticket,offset,chunk);
    assert.throws(() => receiver.finish(ticket), /integrity/);
    assert.deepEqual(receiver.stats(), {active:0,reservedBytes:0});
});

test("transfer concurrency, reserved-byte backpressure, cancellation and receiver identity fence", () => {
    const bytes = data(100);
    const catalog = new AssetCatalog(["a","b","c"].map((id)=>spec(id,bytes)));
    assert.throws(()=>new AssetReceiver(catalog,MAX_TRANSFERS+1), /policy/);
    const receiver = new AssetReceiver(catalog,2,150);
    const old = receiver.begin("a");
    assert.throws(()=>receiver.begin("a"), /already/);
    assert.throws(()=>receiver.begin("b"), /backpressure/);
    assert.equal(receiver.cancel(old),true);
    const current = receiver.begin("a");
    assert.notEqual(current.generation,old.generation);
    const foreign = new AssetReceiver(catalog).begin("a");
    assert.throws(()=>receiver.receive(old,0,bytes), /stale/);
    assert.throws(()=>receiver.receive(foreign,0,bytes), /stale/);
    assert.equal(receiver.cancel(old),false);
    receiver.receive(current,0,bytes);
    assert.deepEqual(receiver.finish(current).bytes(),bytes);
    const slots = new AssetReceiver(catalog,1,1_000);
    slots.begin("a");
    assert.throws(()=>slots.begin("b"),/backpressure/);
});

test("actual asynchronous local chunk reads publish immutable cache and hit after source removal", async (t) => {
    const { bytes, item, catalog, cacheRoot, cache, receiver, source } = await setup(t);
    const first = await loadLocalAsset(catalog,cache,receiver,item.id,source);
    assert.deepEqual(first,{source:"local",bytes});
    const files = await readdir(cacheRoot);
    assert.deepEqual(files,[`sha256-${item.sha256}.bin`]);
    assert.deepEqual(await readFile(join(cacheRoot,files[0])),bytes);
    await rm(source);
    const reopened = new LocalAssetCache(cacheRoot,catalog);
    assert.deepEqual(await loadLocalAsset(catalog,reopened,receiver,item.id,source),{source:"cache",bytes});
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
});

test("corrupt existing cache rejects reads and puts without overwriting", async (t) => {
    const { bytes, item, cacheRoot, cache } = await setup(t);
    const verified = new VerifiedAsset(item,bytes);
    assert.equal(await cache.put(item.id,verified),"stored");
    assert.equal(await cache.put(item.id,verified),"hit");
    const path = join(cacheRoot,`sha256-${item.sha256}.bin`);
    const damaged = Buffer.from(bytes); damaged[0] ^= 1;
    await writeFile(path,damaged);
    await assert.rejects(cache.read(item.id),/integrity/);
    await assert.rejects(cache.put(item.id,verified),/integrity/);
    assert.deepEqual(await readFile(path),damaged);
});

test("missing/interrupted or mismatched source never publishes and releases transfer", async (t) => {
    const { bytes, item, catalog, cacheRoot, cache, receiver, source } = await setup(t);
    await writeFile(source,bytes.subarray(0,bytes.length-1));
    await assert.rejects(loadLocalAsset(catalog,cache,receiver,item.id,source),/length/);
    const damaged = Buffer.from(bytes); damaged[0] ^= 1;
    await writeFile(source,damaged);
    await assert.rejects(loadLocalAsset(catalog,cache,receiver,item.id,source),/integrity/);
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
    assert.deepEqual(await readdir(cacheRoot),[]);
});

test("cache rejects nonregular entries, serializes work and verifies catalog identity", async (t) => {
    const { bytes, item, cacheRoot, cache } = await setup(t);
    const first = cache.read(item.id);
    await assert.rejects(cache.read(item.id),/busy/);
    assert.equal(await first,undefined);
    const different = new VerifiedAsset({...item,id:"other"},bytes);
    await assert.rejects(cache.put(item.id,different),/catalog mismatch/);
    const path = join(cacheRoot,`sha256-${item.sha256}.bin`);
    await mkdir(path);
    await assert.rejects(cache.read(item.id),/type/);
    await rm(path,{recursive:true});
    if(process.platform!=="win32") {
        const outside = join(cacheRoot,"other.bin");
        await writeFile(outside,bytes);
        await symlink(outside,path);
        await assert.rejects(cache.read(item.id),/type/);
    }
});

test("identical content deduplicates across IDs and competing cache publishers do not overwrite", async (t) => {
    const { bytes, item, cacheRoot } = await setup(t);
    const other = { ...item, id: "other" };
    const catalog = new AssetCatalog([item,other]);
    const first = new LocalAssetCache(cacheRoot,catalog);
    const second = new LocalAssetCache(cacheRoot,catalog);
    const published = await Promise.all([first.put(item.id,new VerifiedAsset(item,bytes)),second.put(other.id,new VerifiedAsset(other,bytes))]);
    assert.deepEqual(published.sort(),["hit","stored"]);
    assert.deepEqual(await first.read(other.id),bytes);
    assert.deepEqual(await readdir(cacheRoot),[`sha256-${item.sha256}.bin`]);
});

test("caller catalog mismatch cannot activate a different receiver/cache pin", async (t) => {
    const { bytes, item, catalog, cacheRoot, source } = await setup(t);
    const changed = Buffer.from(bytes); changed[0] ^= 1;
    const otherCatalog = new AssetCatalog([spec(item.id,changed)]);
    const receiver = new AssetReceiver(otherCatalog);
    const cache = new LocalAssetCache(cacheRoot,otherCatalog);
    await writeFile(source,changed);
    await assert.rejects(loadLocalAsset(catalog,cache,receiver,item.id,source),/integrity/);
    assert.deepEqual(await readdir(cacheRoot),[]);
    assert.deepEqual(receiver.stats(),{active:0,reservedBytes:0});
});

test("audit distinguishes known verified, missing and unusable bytes without repair or discovery", async (t) => {
    const { bytes, item, cacheRoot } = await setup(t);
    const absent = spec("absent", data(17, 1));
    const corrupt = spec("corrupt", data(25, 2));
    const nonregular = spec("nonregular", data(9, 3));
    const catalog = new AssetCatalog([item, { ...item, id: "alias" }, absent, corrupt, nonregular]);
    const cache = new LocalAssetCache(cacheRoot, catalog);
    await cache.put(item.id, new VerifiedAsset(item, bytes));
    const damaged = Buffer.alloc(corrupt.length);
    const corruptPath = join(cacheRoot, `sha256-${corrupt.sha256}.bin`);
    await writeFile(corruptPath, damaged);
    await mkdir(join(cacheRoot, `sha256-${nonregular.sha256}.bin`));
    await writeFile(join(cacheRoot, "unrelated.bin"), data(27));
    const before = (await readdir(cacheRoot)).sort();
    const report = await cache.audit();
    assert.deepEqual(report, {
        entries: [
            { sha256: item.sha256, length: item.length, ids: [item.id, "alias"], status: "verified" },
            { sha256: absent.sha256, length: absent.length, ids: [absent.id], status: "missing" },
            { sha256: corrupt.sha256, length: corrupt.length, ids: [corrupt.id], status: "unusable" },
            { sha256: nonregular.sha256, length: nonregular.length, ids: [nonregular.id], status: "unusable" },
        ],
        declaredUniqueBytes: item.length + absent.length + corrupt.length + nonregular.length,
        verifiedBytes: item.length, missingBytes: absent.length, unusableBytes: corrupt.length + nonregular.length,
    });
    assert.ok(Object.isFrozen(report) && Object.isFrozen(report.entries) && Object.isFrozen(report.entries[0].ids));
    assert.ok(Object.isFrozen(catalog.entries()) && Object.isFrozen(catalog.entries()[0]));
    assert.deepEqual((await readdir(cacheRoot)).sort(), before);
    assert.deepEqual(await readFile(corruptPath), damaged);
    assert.deepEqual(await cache.read("alias"), bytes);
});

test("audit excludes concurrent work and revalidates rather than retaining a verified flag", async (t) => {
    const { bytes, item, cacheRoot, cache } = await setup(t);
    const pending = cache.audit();
    await assert.rejects(cache.read(item.id), /busy/);
    await assert.rejects(cache.audit(), /busy/);
    assert.equal((await pending).missingBytes, bytes.length);
    await cache.put(item.id, new VerifiedAsset(item, bytes));
    assert.equal((await cache.audit()).verifiedBytes, bytes.length);
    await writeFile(join(cacheRoot, `sha256-${item.sha256}.bin`), Buffer.alloc(bytes.length));
    assert.equal((await cache.audit()).unusableBytes, bytes.length);
    await assert.rejects(cache.read(item.id), /integrity/);
});

test("pre-aborted and in-flight cache reads reject without poisoning existing entries or busy state", async (t) => {
    const { bytes, item, catalog, cacheRoot, cache, receiver, source } = await setup(t);
    await cache.put(item.id, new VerifiedAsset(item, bytes));
    const cancelled = new AbortController();
    cancelled.abort();
    await assert.rejects(loadLocalAsset(catalog, cache, receiver, item.id, source, cancelled.signal), { name: "AbortError" });
    await assert.rejects(cache.put(item.id, new VerifiedAsset(item, bytes), cancelled.signal), { name: "AbortError" });
    const active = new AbortController();
    const pending = cache.read(item.id, active.signal);
    active.abort();
    await assert.rejects(pending, { name: "AbortError" });
    assert.deepEqual(await cache.read(item.id), bytes);
    assert.deepEqual(await readdir(cacheRoot), [`sha256-${item.sha256}.bin`]);
});

test("cancel after first received chunk releases reservation and does not publish; fresh request succeeds", async (t) => {
    const { bytes, item, catalog, cacheRoot, cache, source } = await setup(t);
    const controller = new AbortController();
    let accepted = 0;
    class CancellingReceiver extends AssetReceiver {
        override receive(ticket: Parameters<AssetReceiver["receive"]>[0], offset: number, chunk: Uint8Array): "accepted" | "duplicate" {
            const result = super.receive(ticket, offset, chunk);
            accepted++;
            if (accepted === 1) controller.abort();
            return result;
        }
    }
    const receiver = new CancellingReceiver(catalog);
    await assert.rejects(loadLocalAsset(catalog, cache, receiver, item.id, source, controller.signal), { name: "AbortError" });
    assert.equal(accepted, 1);
    assert.deepEqual(receiver.stats(), { active: 0, reservedBytes: 0 });
    assert.deepEqual(await readdir(cacheRoot), []);
    assert.deepEqual(await loadLocalAsset(catalog, cache, receiver, item.id, source), { source: "local", bytes });
    assert.deepEqual(receiver.stats(), { active: 0, reservedBytes: 0 });
});

test("cancelled publication before commit leaves cache empty and allows subsequent publication", async (t) => {
    const { bytes, item, cacheRoot, cache } = await setup(t);
    const controller = new AbortController();
    const verified = new VerifiedAsset(item, bytes);
    const pending = cache.put(item.id, verified, controller.signal);
    controller.abort();
    await assert.rejects(pending, { name: "AbortError" });
    assert.deepEqual(await readdir(cacheRoot), []);
    assert.equal(await cache.put(item.id, verified), "stored");
});

test("late cancellation after verified publication suppresses delivery without deleting shared cache content", async (t) => {
    const { bytes, item, catalog, cacheRoot, source, receiver } = await setup(t);
    const controller = new AbortController();
    class CancellingCache extends LocalAssetCache {
        override async put(id: string, asset: VerifiedAsset, signal?: AbortSignal): Promise<"stored" | "hit"> {
            const result = await super.put(id, asset, signal);
            controller.abort();
            return result;
        }
    }
    const cache = new CancellingCache(cacheRoot, catalog);
    await assert.rejects(loadLocalAsset(catalog, cache, receiver, item.id, source, controller.signal), { name: "AbortError" });
    assert.deepEqual(receiver.stats(), { active: 0, reservedBytes: 0 });
    assert.deepEqual(await cache.read(item.id), bytes);
    assert.deepEqual(await readdir(cacheRoot), [`sha256-${item.sha256}.bin`]);
    assert.deepEqual(await loadLocalAsset(catalog, cache, receiver, item.id, source), { source: "cache", bytes });
});

async function jobSetup(t: TestContext) {
    const root = await mkdtemp(join(tmpdir(), "flare-asset-jobs-"));
    t.after(() => rm(root, { recursive: true, force: true }));
    const cache = join(root, "cache");
    await mkdir(cache);
    const bytes = [data(100, 1), data(100, 2), data(100, 3)];
    const ids = ["one", "two", "three"];
    const sources = new Map<string, string>();
    for (let i = 0; i < ids.length; i++) {
        const path = join(root, ids[i]);
        await writeFile(path, bytes[i]);
        sources.set(ids[i], path);
    }
    return { root, cache, bytes, ids, sources, catalog: new AssetCatalog(ids.map((id, i) => spec(id, bytes[i]))) };
}

test("bounded asset jobs serialize FIFO publication using a copied trusted source map", async (t) => {
    const { root, cache, bytes, sources, catalog } = await jobSetup(t);
    const jobs = new LocalAssetJobs(cache, catalog, sources);
    sources.set("one", join(root, "missing")); // caller changes cannot redirect admitted jobs
    const order: string[] = [];
    const tasks = ["one", "two", "three"].map(id => {
        const request = jobs.request(id);
        return request.result.then(result => { order.push(id); return result; });
    });
    assert.deepEqual(jobs.stats(), { active:1, queued:2, reservedBytes:300, closed:false });
    assert.deepEqual(await Promise.all(tasks), bytes.map(value => ({ source:"local", bytes:value })));
    assert.deepEqual(order, ["one", "two", "three"]);
    assert.deepEqual(jobs.stats(), { active:0, queued:0, reservedBytes:0, closed:false });
    assert.deepEqual(await jobs.request("one").result, { source:"cache", bytes:bytes[0] });
    await jobs.close();
});

test("asset job count and byte limits, cancellation reservation and stale ticket identity", async (t) => {
    const { cache, sources, catalog } = await jobSetup(t);
    const jobs = new LocalAssetJobs(cache, catalog, sources, 2, 300);
    const first = jobs.request("one"), second = jobs.request("two");
    assert.throws(() => jobs.request("one"), /already pending/);
    assert.throws(() => jobs.request("three"), /backpressure/);
    assert.equal(jobs.cancel({ ...second.ticket }), false);
    const secondRejected = assert.rejects(second.result, { name:"AbortError" });
    assert.equal(jobs.cancel(second.ticket), true);
    await secondRejected;
    assert.deepEqual(jobs.stats(), { active:1, queued:0, reservedBytes:100, closed:false });
    const cancelled = assert.rejects(first.result, { name:"AbortError" });
    assert.equal(jobs.cancel(first.ticket), true);
    assert.equal(jobs.cancel(first.ticket), false);
    assert.throws(() => jobs.request("one"), /already pending/);
    assert.equal(jobs.stats().reservedBytes, 100);
    await cancelled;
    const fresh = jobs.request("one");
    assert.notEqual(fresh.ticket.generation, first.ticket.generation);
    assert.equal(jobs.cancel(first.ticket), false);
    await fresh.result;
    await jobs.close();

    const byteBound = new LocalAssetJobs(cache, catalog, sources, 3, 199);
    const pending = byteBound.request("one");
    assert.throws(() => byteBound.request("two"), /backpressure/);
    await pending.result;
    await byteBound.close();
});

test("asset jobs reject untrusted selections and a failed job does not block the next", async (t) => {
    const { root, cache, sources, catalog, bytes } = await jobSetup(t);
    assert.throws(() => new LocalAssetJobs(cache,catalog,sources,MAX_ASSET_JOBS+1), /policy/);
    assert.throws(() => new LocalAssetJobs(cache,catalog,new Map()), /source map/);
    const invalid = new Map(sources); invalid.set("one", "");
    assert.throws(() => new LocalAssetJobs(cache,catalog,invalid), /path/);
    sources.set("one", join(root, "missing"));
    const jobs = new LocalAssetJobs(cache, catalog, sources);
    assert.throws(() => jobs.request("unknown"), /trusted catalog/);
    const failed = jobs.request("one"), next = jobs.request("two");
    await assert.rejects(failed.result, {code:"ENOENT"});
    assert.deepEqual(await next.result, { source:"local", bytes:bytes[1] });
    assert.equal(jobs.stats().reservedBytes,0);
    await jobs.close();
});

test("asset job close cancels pending and active work, drains slots, and rejects new work", async (t) => {
    const { cache, sources, catalog } = await jobSetup(t);
    const jobs = new LocalAssetJobs(cache,catalog,sources);
    const a = jobs.request("one"), b = jobs.request("two"), c = jobs.request("three");
    const outcomes = Promise.allSettled([a.result,b.result,c.result]);
    const draining = jobs.close();
    assert.equal(jobs.stats().closed,true);
    assert.equal(jobs.stats().queued,0);
    assert.throws(() => jobs.request("three"), /closed/);
    await draining;
    for (const result of await outcomes) {
        assert.equal(result.status,"rejected");
        if (result.status === "rejected") assert.equal(result.reason.name,"AbortError");
    }
    assert.deepEqual(jobs.stats(), { active:0, queued:0, reservedBytes:0, closed:true });
    assert.deepEqual(await readdir(cache), []);
    await jobs.close();
});

test("local asset timing summary keeps only the latest bounded samples",()=>{
    const window=new AssetTimingWindow();
    assert.deepEqual(window.summary(),{samples:0,p50Ms:null,p95Ms:null,p99Ms:null,maxMs:null});
    for(const invalid of [-1,NaN,Infinity]) assert.throws(()=>window.record(invalid),/sample/);
    for(let i=1;i<=ASSET_TIMING_WINDOW+1;i++) window.record(i);
    const summary=window.summary();
    assert.deepEqual(summary,{samples:128,p50Ms:65,p95Ms:123,p99Ms:128,maxMs:129});
    assert.ok(Object.isFrozen(summary));
    window.record(0);
    assert.deepEqual(window.summary(),{samples:128,p50Ms:65,p95Ms:123,p99Ms:128,maxMs:129});
    assert.equal(saturatingAdd(Number.MAX_SAFE_INTEGER-1,5),Number.MAX_SAFE_INTEGER);
});

test("job diagnostics distinguish pressure, failure, queued/active cancellation and verified delivery",async t=>{
    const {root,cache,bytes,sources,catalog}=await jobSetup(t);
    sources.set("one",join(root,"absent"));
    const jobs=new LocalAssetJobs(cache,catalog,sources,2,300);
    const initial=jobs.diagnostics();
    assert.equal(initial.backend,"direct");
    assert.equal(initial.frames,null);
    const a=jobs.request("one"),b=jobs.request("two");
    assert.throws(()=>jobs.request("three"),/backpressure/);
    const rejectedB=assert.rejects(b.result,{name:"AbortError"});
    assert.equal(jobs.cancel(b.ticket),true);
    await rejectedB;
    await assert.rejects(a.result,{code:"ENOENT"});
    await jobs.request("two").result;
    await jobs.request("two").result;
    const c=jobs.request("three");
    const rejectedC=assert.rejects(c.result,{name:"AbortError"});
    assert.equal(jobs.cancel(c.ticket),true);
    await rejectedC;
    const metrics=jobs.diagnostics();
    assert.deepEqual({admitted:metrics.admitted,backpressure:metrics.backpressure,failed:metrics.failed,
        cancelledQueued:metrics.cancelledQueued,cancelledActive:metrics.cancelledActive,cacheHits:metrics.cacheHits,
        localLoads:metrics.localLoads,deliveredBytes:metrics.deliveredBytes,peakJobs:metrics.peakJobs,peakReservedBytes:metrics.peakReservedBytes},
        {admitted:5,backpressure:1,failed:1,cancelledQueued:1,cancelledActive:1,cacheHits:1,localLoads:1,
        deliveredBytes:2*bytes[1].length,peakJobs:2,peakReservedBytes:bytes[0].length+bytes[1].length});
    assert.equal(metrics.queueWait.samples,4);
    assert.equal(metrics.cacheCapacityDenied,0);
    assert.equal(metrics.service.samples,4);
    assert.ok(metrics.queueWait.p99Ms!>=0 && metrics.service.p99Ms!>=0);
    assert.equal(initial.admitted,0);
    assert.ok(Object.isFrozen(metrics));
    await jobs.close();
});

test("framed diagnostics count accepted and duplicate encoded bytes but not rejected input",async t=>{
    const {item,bytes,catalog,cacheRoot}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,34);
    const opened=await owner.open(item.id);
    if(opened.kind!=="transfer") throw Error("expected transfer");
    const sender=new LocalAssetFrameSource(new VerifiedAsset(item,bytes),34,opened.ticket);
    const [frame]=sender.batch([0],MAX_ASSET_BATCH_BYTES).frames;
    assert.equal(owner.receive(opened.ticket,frame),"accepted");
    assert.equal(owner.receive(opened.ticket,frame),"duplicate");
    assert.throws(()=>owner.receive(opened.ticket,Buffer.alloc(0)),/length/);
    assert.equal(owner.cancel(opened.ticket),true);
    assert.deepEqual(owner.diagnostics(),{acceptedFrames:1,duplicateFrames:1,encodedBytes:2*frame.length});
    const fresh=await owner.open(item.id);
    if(fresh.kind!=="transfer") throw Error("expected transfer");
    assert.throws(()=>owner.receive(fresh.ticket,frame),/scope/);
    assert.equal(owner.cancel(fresh.ticket),true);
    assert.deepEqual(owner.diagnostics(),{acceptedFrames:1,duplicateFrames:1,encodedBytes:2*frame.length});
});

test("versioned resource report preserves immutable pending and completed observations",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),2,bytes.length,35);
    owner.setDesired(1,[{slot:1,id:item.id,priority:10},{slot:2,id:item.id,priority:1}]);
    const waiting=captureResourceReport(owner);
    assert.equal(waiting.schemaVersion,RESOURCE_REPORT_VERSION);
    assert.equal(waiting.scope,"local-synthetic");
    assert.equal(waiting.visibility.waiting,2);
    const step=owner.step();
    const pending=captureResourceReport(owner);
    assert.equal(pending.visibility.pending,2);
    assert.equal(pending.jobs.current.active,1);
    assert.equal(pending.jobs.current.reservedBytes,bytes.length);
    await step.settled;
    const ready=captureResourceReport(owner);
    assert.equal(ready.visibility.ready,2);
    assert.equal(ready.residency.uniqueContents,1);
    assert.equal(ready.residency.residentBytes,bytes.length);
    assert.equal(ready.jobs.localLoads,1);
    assert.equal(ready.jobs.current.active,0);
    await owner.close();
    const closed=captureResourceReport(owner);
    assert.equal(closed.residency.closed,true);
    assert.equal(closed.jobs.current.closed,true);
    assert.equal(closed.residency.residentBytes,0);
    assert.equal(pending.visibility.pending,2);
    assert.equal(ready.residency.residentBytes,bytes.length);
    for(const object of [ready,ready.visibility,ready.residency,ready.jobs,ready.jobs.current,ready.jobs.service,ready.jobs.frames]) {
        assert.ok(Object.isFrozen(object));
    }
});

test("resource report JSON and terminal output show bounded aggregates and no asset identities",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),1,bytes.length,36);
    owner.setDesired(1,[{slot:45,id:item.id,priority:255}]);
    await owner.step().settled;
    const report=captureResourceReport(owner);
    const json=encodeResourceReport(report),human=formatResourceReport(report);
    assert.deepEqual(JSON.parse(json),report);
    assert.equal(encodeResourceReport(report),json);
    for(const privateValue of [item.id,source,item.sha256]) {
        assert.ok(!json.includes(privateValue));
        assert.ok(!human.includes(privateValue));
    }
    assert.match(human,/LOCAL SYNTHETIC FIXTURE/);
    assert.match(human,/P99 \d+\.\d{3} ms/);
    assert.match(human,/Local encoded frames: 4 accepted/);
    assert.match(human,/no CPU\/RSS, wire bandwidth or native rendering/);
    assert.ok(Buffer.byteLength(json)<4096);
    await owner.close();
});

test("resource readout distinguishes empty timing, direct backend and failed local jobs",async t=>{
    const {item,catalog,cacheRoot,root}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,join(root,"missing")]]));
    const initial=captureResourceReport(owner);
    assert.equal(initial.jobs.frames,null);
    const initialText=formatResourceReport(initial);
    assert.match(initialText,/P99 n\/a ms/);
    assert.match(initialText,/n\/a \(direct backend\)/);
    owner.setDesired(1,[{slot:1,id:item.id,priority:1}]);
    await owner.step().settled;
    const failed=captureResourceReport(owner);
    assert.equal(failed.visibility.failed,1);
    assert.equal(failed.jobs.failed,1);
    assert.equal(failed.jobs.cacheCapacityDenied,0);
    assert.equal(failed.jobs.service.samples,1);
    assert.equal(failed.residency.residentBytes,0);
    await owner.close();
});

test("combined local client readout composes immutable resource and voice aggregates without identities",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),1,bytes.length,36);
    const voice=new LocalVoiceRouter(30,32,8,1024,100,"fair-batch");
    const peers=[11n,22n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
    const initial=captureLocalClientReport(owner,voice);assert.match(formatLocalClientReport(initial),/Voice batch: no current batch/);
    owner.setDesired(1,[{slot:45,id:item.id,priority:255}]);await owner.step().settled;
    voice.replace(1n,peers);voice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
    const active=captureLocalClientReport(owner,voice);const json=encodeLocalClientReport(active),human=formatLocalClientReport(active);
    assert.deepEqual(JSON.parse(json),active);assert.ok(Object.isFrozen(active));assert.equal(active.resources.visibility.ready,1);
    assert.equal(active.voice.batch?.current?.budgetDenied,1);assert.match(human,/Voice logical fanout: 100\/100 bytes/);
    assert.match(human,/Local batch wall time \(1 samples\): P50/);assert.match(human,/not measured audio\/wire bandwidth/);
    assert.doesNotMatch(json,/"(?:id|generation|sender|recipients|radioChannel)"/);
    for(const value of [item.id,source,item.sha256]) {assert.ok(!json.includes(value));assert.ok(!human.includes(value));}
    assert.ok(Buffer.byteLength(json)<8192);
    voice.replace(2n,[]);await owner.close();const closed=captureLocalClientReport(owner,voice);
    assert.equal(closed.resources.residency.closed,true);assert.equal(closed.voice.batch?.current,null);assert.equal(initial.resources.visibility.ready,0);assert.equal(active.voice.batch?.current?.accountedBytes,100);
});

test("local client HTML displays actual captured counters, semantic timing table and bounded offline gauges",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),1,bytes.length,36);
    const voice=new LocalVoiceRouter(30,32,8,1024,100,"fair-batch");
    const peers=[11n,22n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
    owner.setDesired(1,[{slot:45,id:item.id,priority:255}]);await owner.step().settled;
    voice.replace(1n,peers);voice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
    const report=captureLocalClientReport(owner,voice);const html=renderLocalClientHtml(report);
    assert.equal(renderLocalClientHtml(report),html);assert.ok(Buffer.byteLength(html)<MAX_LOCAL_CLIENT_HTML_BYTES);
    assert.match(html,/<!doctype html>/);assert.match(html,/<main>/);assert.match(html,/1 ready slots/);assert.match(html,/<meter min="0" max="100" value="100">100 \/ 100<\/meter>/);
    assert.match(html,/<dt>Byte-budget refusals<\/dt><dd>1<\/dd>/);assert.match(html,/<th scope="col">P99<\/th>/);
    assert.match(html,/Local synthetic fixture/);assert.match(html,/not connected to a game or server/);assert.match(html,/No measured network latency/);
    assert.match(html,/default-src 'none'/);assert.match(html,/prefers-reduced-motion/);assert.match(html,/name="viewport"/);
    assert.doesNotMatch(html,/<(?:script|iframe|object|form|link|img)\b|\b(?:href|src|onclick)=/i);
    for(const privateValue of [item.id,source,item.sha256]) assert.ok(!html.includes(privateValue));
    await owner.close();
});

test("local client HTML distinguishes no-data and individual voice state, escapes text and rejects unsupported schema or oversize",async t=>{
    const {item,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]));const voice=new LocalVoiceRouter();
    const report=captureLocalClientReport(owner,voice);const html=renderLocalClientHtml(report);
    assert.match(html,/Ready \/ desired slots: n\/a/);assert.match(html,/Not available in individual admission mode/);
    assert.match(html,/<th scope="row">Voice batch<\/th><td>n\/a<\/td><td>n\/a<\/td>/);
    const hostile={...report,voice:{...report.voice,revision:'<script>alert("x")</script>&'}};
    const escaped=renderLocalClientHtml(hostile);assert.match(escaped,/&lt;script&gt;alert\(&quot;x&quot;\)&lt;\/script&gt;&amp;/);assert.doesNotMatch(escaped,/<script>/);
    assert.throws(()=>renderLocalClientHtml({...report,schemaVersion:2 as never}),/schema rejected/);
    assert.throws(()=>renderLocalClientHtml({...report,voice:{...report.voice,revision:"x".repeat(MAX_LOCAL_CLIENT_HTML_BYTES)}}),/exceeds bound/);
    await owner.close();
});

test("combined local history retains immutable chronological samples and endpoint deltas across voice revision reset",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),1,bytes.length,36);
    const voice=new LocalVoiceRouter(30,32,8,1024,100,"fair-batch"),history=new LocalClientReportHistory(owner,voice,3);
    for(const capacity of [0,1.5,LOCAL_CLIENT_HISTORY_LIMIT+1]) assert.throws(()=>new LocalClientReportHistory(owner,voice,capacity),/capacity/);
    assert.equal(history.summary().range,null);assert.match(renderLocalClientHistoryHtml(history),/No captured samples yet/);
    const first=history.sample(0);history.sample(1);
    for(const elapsed of [-1,1,NaN,Infinity,Number.MAX_SAFE_INTEGER+1]) assert.throws(()=>history.sample(elapsed),/time/);
    assert.equal(history.summary().retained,2);
    owner.setDesired(1,[{slot:45,id:item.id,priority:255}]);await owner.step().settled;
    const peers=[11n,22n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
    voice.replace(1n,peers);voice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
    const ready=history.sample(2);voice.replace(2n,[]);await owner.close();history.sample(3);
    assert.deepEqual(history.samples().map(s=>s.sequence),[2,3,4]);assert.equal(history.summary().dropped,1);
    assert.deepEqual(history.summary().range,{elapsedMs:2,resourceJobs:1,resourceDeliveredBytes:bytes.length,
        resourceEncodedBytes:ready.report.resources.jobs.frames!.encodedBytes,voiceBatches:1,voiceAdmitted:1,voiceBudgetDenied:1,voiceAccountedBytes:100});
    assert.equal(first.report.resources.visibility.ready,0);assert.equal(ready.report.voice.fanout.accountedBytes,100);
    assert.equal(history.samples().at(-1)?.report.voice.fanout.accountedBytes,0);assert.ok(Object.isFrozen(history.samples())&&Object.isFrozen(ready));
    const json=history.encode();assert.deepEqual(JSON.parse(json).summary,history.summary());assert.doesNotMatch(json,/"(?:id|generation|sender|recipients|radioChannel)"/);
    const html=renderLocalClientHistoryHtml(history);assert.match(html,/3 retained · 1 discarded/);assert.match(html,/<dt>Voice accounted logical bytes<\/dt><dd>100<\/dd>/);
    assert.equal((html.match(/<details\b/g)||[]).length,3);assert.equal((html.match(/<details class="panel" open>/g)||[]).length,1);
    assert.doesNotMatch(html,/<(?:script|iframe|form|link|object|img)\b|\b(?:href|src|onclick)=/i);
    for(const value of [item.id,source,item.sha256]) {assert.ok(!html.includes(value));assert.ok(!json.includes(value));}
});

test("combined client history and expandable offline HTML remain bounded at maximum retention and distinguish unavailable deltas",async t=>{
    const {item,catalog,cacheRoot,source}=await setup(t);const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]));
    const voice=new LocalVoiceRouter(),history=new LocalClientReportHistory(owner,voice);
    for(let i=0;i<LOCAL_CLIENT_HISTORY_LIMIT+3;i++) history.sample(i);
    const summary=history.summary();assert.equal(summary.retained,LOCAL_CLIENT_HISTORY_LIMIT);assert.equal(summary.dropped,3);
    assert.equal(summary.firstSequence,4);assert.equal(summary.lastSequence,LOCAL_CLIENT_HISTORY_LIMIT+3);assert.equal(summary.range?.voiceAdmitted,null);assert.equal(summary.range?.resourceEncodedBytes,null);
    const html=renderLocalClientHistoryHtml(history);assert.ok(Buffer.byteLength(html)<MAX_LOCAL_CLIENT_HISTORY_HTML_BYTES);
    assert.equal((html.match(/<details\b/g)||[]).length,LOCAL_CLIENT_HISTORY_LIMIT);assert.match(html,/<dt>Voice accounted logical bytes<\/dt><dd>n\/a<\/dd>/);
    assert.match(html,/default-src 'none'/);assert.match(html,/prefers-reduced-motion/);
    await owner.close();
});

test("local diagnostic channel coalesces pending snapshots and fences asynchronous display after newer publication",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),1,bytes.length,36);
    const voice=new LocalVoiceRouter(30,32,8,1024,100,"fair-batch"),channel=new LocalClientDiagnosticChannel(owner,voice);
    const connection=channel.connect(1n),{publisher,consumer}=connection;
    assert.deepEqual(Object.keys(consumer).sort(),["isCurrent","take"]);assert.ok(Object.isFrozen(consumer));
    assert.equal(consumer.take(),null);assert.equal(publisher.publish(0),"queued");
    const initial=consumer.take()!;assert.equal(initial.sequence,1);assert.equal(initial.report.resources.visibility.ready,0);assert.ok(consumer.isCurrent(initial));
    owner.setDesired(1,[{slot:45,id:item.id,priority:255}]);const step=owner.step();
    assert.equal(publisher.publish(1),"queued");assert.equal(consumer.isCurrent(initial),false);await step.settled;
    const peers=[11n,22n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
    voice.replace(1n,peers);voice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
    assert.equal(publisher.publish(2),"replaced");assert.equal(channel.stats().pending,1);
    const latest=consumer.take()!;assert.equal(latest.epoch,"1");assert.equal(latest.sequence,3);assert.equal(latest.report.resources.visibility.ready,1);
    assert.equal(latest.report.voice.fanout.accountedBytes,100);assert.ok(Object.isFrozen(latest)&&Object.isFrozen(latest.report));assert.equal(initial.report.resources.visibility.ready,0);
    assert.ok(consumer.isCurrent(latest));assert.equal(consumer.take(),null);assert.ok(consumer.isCurrent(latest));
    assert.deepEqual(channel.stats(),{connections:1,offered:3,replaced:1,taken:2,discarded:0,connected:true,pending:0,lastEpoch:"1"});
    const json=JSON.stringify(latest);assert.doesNotMatch(json,/"(?:id|generation|sender|recipients|radioChannel)"/);assert.ok(!json.includes(source));
    connection.disconnect();assert.equal(consumer.isCurrent(latest),false);await owner.close();
});

test("local diagnostic channel rejects stale handles and invalid time or epoch without replacing pending state",async t=>{
    const {item,catalog,cacheRoot,source}=await setup(t);const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]));
    const channel=new LocalClientDiagnosticChannel(owner,new LocalVoiceRouter());
    for(const epoch of [0n,-1n,1n<<64n,1 as never]) assert.throws(()=>channel.connect(epoch),/epoch/);
    const a=channel.connect(9n);assert.throws(()=>channel.connect(10n),/already connected/);a.publisher.publish(1);
    const before=channel.stats();for(const time of [0,1,NaN,Infinity,Number.MAX_SAFE_INTEGER+1]) assert.throws(()=>a.publisher.publish(time),/time/);
    assert.deepEqual(channel.stats(),before);const old=a.consumer.take()!;assert.equal(old.elapsedMs,1);a.publisher.publish(2);
    a.disconnect();a.disconnect();assert.equal(channel.stats().discarded,1);assert.throws(()=>channel.connect(9n),/epoch/);
    const b=channel.connect(10n);b.publisher.publish(0);a.disconnect();
    assert.throws(()=>a.publisher.publish(3),/obsolete/);assert.throws(()=>a.consumer.take(),/obsolete/);assert.equal(a.consumer.isCurrent(old),false);
    const next=b.consumer.take()!;assert.equal(next.epoch,"10");assert.equal(next.sequence,1);assert.ok(b.consumer.isCurrent(next));
    assert.equal(b.consumer.isCurrent(old),false);assert.equal(a.consumer.isCurrent(next),false);
    channel.disconnect();assert.equal(b.consumer.isCurrent(next),false);await owner.close();
});

test("a slow diagnostic consumer retains only the newest of a bounded synthetic burst",async t=>{
    const {item,catalog,cacheRoot,source}=await setup(t);const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]));
    const channel=new LocalClientDiagnosticChannel(owner,new LocalVoiceRouter()),connection=channel.connect(1n);
    for(let i=0;i<1024;i++) assert.equal(connection.publisher.publish(i),i===0?"queued":"replaced");
    assert.equal(channel.stats().pending,1);assert.equal(channel.stats().replaced,1023);
    assert.equal(connection.consumer.take()?.sequence,1024);assert.equal(connection.consumer.take(),null);
    assert.deepEqual(channel.stats(),{connections:1,offered:1024,replaced:1023,taken:1,discarded:0,connected:true,pending:0,lastEpoch:"1"});
    connection.disconnect();await owner.close();
});

test("local client panel renders only the current prepared update and keeps one ticket",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),1,bytes.length,36);
    const voice=new LocalVoiceRouter(30,32,8,1024,100,"fair-batch"),channel=new LocalClientDiagnosticChannel(owner,voice),connection=channel.connect(1n),panel=new LocalClientPanel();
    assert.equal(panel.prepare().kind,"unbound");panel.bind(connection.consumer);assert.equal(panel.prepare().kind,"empty");
    assert.throws(()=>panel.bind(connection.consumer),/detach/);connection.publisher.publish(0);
    const initial=panel.prepare();assert.equal(initial.kind,"prepared");if(initial.kind!=="prepared") throw Error("expected ticket");
    assert.equal(panel.prepare().kind,"busy");assert.equal(panel.finish({...initial.ticket}),"stale");assert.equal(panel.prepare().kind,"busy");
    owner.setDesired(1,[{slot:45,id:item.id,priority:255}]);await owner.step().settled;
    const peers=[11n,22n].map(id=>({id,generation:1n,x:0,y:0,z:0,dimension:0,canSpeak:true,canListen:true}));
    voice.replace(1n,peers);voice.admitFrameBatch(1n,peers.map(sender=>({sender,mode:"proximity",encodedBytes:100})));
    connection.publisher.publish(1);assert.equal(panel.finish(initial.ticket),"stale");assert.equal(panel.display(),null);
    const ready=panel.prepare();if(ready.kind!=="prepared") throw Error("expected ready ticket");
    assert.ok(Object.isFrozen(ready.ticket));assert.equal(panel.finish(ready.ticket),"rendered");const frame=panel.display()!;
    assert.equal(frame.epoch,"1");assert.equal(frame.sequence,2);assert.ok(Object.isFrozen(frame));assert.match(frame.html,/1 ready slots/);
    assert.match(frame.html,/<meter min="0" max="100" value="100">/);assert.ok(Buffer.byteLength(frame.html)<MAX_LOCAL_CLIENT_HTML_BYTES);
    assert.equal(panel.finish(ready.ticket),"stale");assert.equal(panel.display(),frame);assert.equal(panel.prepare().kind,"empty");
    connection.publisher.publish(2);assert.equal(panel.display(),null);connection.disconnect();panel.detach();await owner.close();
});

test("local client panel rejects obsolete tickets across detach, cancellation and reconnection",async t=>{
    const {item,catalog,cacheRoot,source}=await setup(t);const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]));
    const channel=new LocalClientDiagnosticChannel(owner,new LocalVoiceRouter()),a=channel.connect(7n),panel=new LocalClientPanel();
    panel.bind(a.consumer);a.publisher.publish(0);const old=panel.prepare();if(old.kind!=="prepared") throw Error("expected ticket");
    a.disconnect();assert.equal(panel.finish(old.ticket),"stale");assert.equal(panel.prepare().kind,"unavailable");assert.equal(panel.prepare().kind,"unbound");
    const b=channel.connect(8n);panel.bind(b.consumer);b.publisher.publish(0);const next=panel.prepare();if(next.kind!=="prepared") throw Error("expected ticket");
    assert.equal(panel.finish(old.ticket),"stale");assert.equal(panel.cancel(old.ticket),false);assert.equal(panel.prepare().kind,"busy");
    assert.equal(panel.cancel(next.ticket),true);assert.equal(panel.cancel(next.ticket),false);assert.equal(panel.finish(next.ticket),"stale");
    b.publisher.publish(1);const ready=panel.prepare();if(ready.kind!=="prepared") throw Error("expected ticket");
    assert.equal(panel.finish(ready.ticket),"rendered");assert.equal(panel.display()?.epoch,"8");
    b.disconnect();assert.equal(panel.display(),null);panel.detach();await owner.close();
});

test("resource history rolls over in chronological order and rejects invalid samples atomically",async t=>{
    const {item,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]));
    for(const capacity of [0,1.5,RESOURCE_HISTORY_LIMIT+1]) assert.throws(()=>new ResourceReportHistory(owner,capacity),/capacity/);
    const history=new ResourceReportHistory(owner,3);
    assert.deepEqual(history.summary(),{retained:0,dropped:0,firstSequence:null,lastSequence:null,range:null});
    const first=history.sample(0);
    for(const elapsed of [-1,0,NaN,Infinity]) assert.throws(()=>history.sample(elapsed),/time/);
    assert.equal(history.summary().retained,1);
    assert.equal(history.summary().range,null);
    history.sample(1);history.sample(2);history.sample(3);
    assert.deepEqual(history.samples().map(s=>s.sequence),[2,3,4]);
    assert.equal(history.summary().dropped,1);
    assert.equal(history.summary().range?.elapsedMs,2);
    assert.equal(history.summary().range?.encodedBytes,null);
    assert.equal(first.sequence,1);
    assert.ok(Object.isFrozen(history.samples()));
    const max=new ResourceReportHistory(owner);
    for(let i=0;i<RESOURCE_HISTORY_LIMIT+2;i++) max.sample(i);
    assert.equal(max.samples().length,RESOURCE_HISTORY_LIMIT);
    assert.equal(max.summary().dropped,2);
    await owner.close();
});

test("resource history tracks physical job and encoded-byte changes through local visibility lifecycle",async t=>{
    const {item,bytes,catalog,cacheRoot,source}=await setup(t);
    const owner=new LocalAssetVisibility(cacheRoot,catalog,new Map([[item.id,source]]),2,bytes.length,37);
    const history=new ResourceReportHistory(owner,8);
    const first=history.sample(0);
    owner.setDesired(1,[{slot:1,id:item.id,priority:10},{slot:2,id:item.id,priority:1}]);
    const step=owner.step();
    history.sample(1);
    await step.settled;
    const ready=history.sample(2);
    owner.setDesired(2,[]);
    history.sample(3);
    owner.setDesired(3,[{slot:3,id:item.id,priority:1}]);
    await owner.step().settled;
    history.sample(4);
    await owner.close();
    const closed=history.sample(5);
    const range=history.summary().range;
    assert.deepEqual(range,{elapsedMs:5,admitted:2,cacheHits:1,localLoads:1,failed:0,cacheCapacityDenied:0,cancelledQueued:0,cancelledActive:0,
        backpressure:0,deliveredBytes:2*bytes.length,encodedBytes:bytes.length+Math.ceil(bytes.length/CHUNK_BYTES)*(ASSET_CHUNK_HEADER_BYTES+item.id.length)});
    assert.equal(first.report.residency.residentBytes,0);
    assert.equal(ready.report.visibility.ready,2);
    assert.equal(closed.report.residency.closed,true);
    const json=history.encode(),decoded=JSON.parse(json);
    assert.equal(decoded.scope,"local-synthetic");
    assert.deepEqual(decoded.samples,history.samples());
    for(const privateValue of [item.id,source,item.sha256]) assert.ok(!json.includes(privateValue));
});

test("framed visibility cache budget failure is sticky and preserves successful resident data",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const owner=new LocalAssetVisibility(cache,catalog,sources,2,1000,39,bytes[0].length);
    owner.setDesired(1,[{slot:1,id:"one",priority:255},{slot:2,id:"two",priority:1}]);
    await owner.step().settled;
    assert.equal(owner.state(1),"ready");
    assert.equal(owner.state(2),"failed");
    assert.deepEqual(owner.read(1),bytes[0]);
    assert.equal(owner.step().started,0);
    assert.equal(owner.diagnostics().failed,1);
    assert.equal(owner.diagnostics().cacheCapacityDenied,1);
    assert.equal(owner.diagnostics().current.reservedBytes,0);
    await owner.close();
    assert.equal(owner.stats().scene.reservedBytes,0);
    assert.equal((await new LocalAssetCache(cache,catalog).audit()).verifiedBytes,bytes[0].length);
});

for(const epoch of [undefined,40]) test(`cache denial diagnostics remain physical and distinct (${epoch===undefined?"direct":"framed"})`,async t=>{
    const {cache,catalog,bytes,sources,root}=await jobSetup(t);
    sources.set("one",join(root,"absent"));
    const owner=new LocalAssetVisibility(cache,catalog,sources,3,1000,epoch,bytes[0].length);
    try {
        const history=new ResourceReportHistory(owner,4);
        const initial=history.sample(0);
        // An I/O failure while capacity is available, then a successful fill, then a denied miss.
        owner.setDesired(1,[{slot:1,id:"one",priority:255},{slot:2,id:"two",priority:2},{slot:3,id:"three",priority:1}]);
        await owner.step().settled;
        const report=history.sample(1).report;
        assert.equal(report.visibility.failed,2);
        assert.equal(report.visibility.ready,1);
        assert.equal(report.jobs.failed,2);
        assert.equal(report.jobs.cacheCapacityDenied,1);
        assert.equal(report.jobs.localLoads,1);
        assert.equal(report.jobs.backpressure,0);
        assert.equal(report.jobs.current.reservedBytes,0);
        assert.equal(initial.report.jobs.cacheCapacityDenied,0);
        assert.equal(history.summary().range?.failed,2);
        assert.equal(history.summary().range?.cacheCapacityDenied,1);
        assert.match(formatResourceReport(report),/failed 2 \(cache capacity denied 1\)/);
        assert.equal(JSON.parse(encodeResourceReport(report)).jobs.cacheCapacityDenied,1);
        assert.equal(owner.step().started,0);
    } finally {await owner.close();}
});

test("optional framed jobs preserve FIFO, copied source map and verified warm hits",async t=>{
    const {root,cache,bytes,sources,catalog}=await jobSetup(t);
    const jobs=new LocalAssetJobs(cache,catalog,sources,3,300,21);
    const onePath=sources.get("one")!;
    sources.set("one",join(root,"missing"));
    const order:string[]=[];
    const results=["one","two","three"].map(id=>jobs.request(id).result.then(value=>{order.push(id);return value;}));
    assert.deepEqual(jobs.stats(),{active:1,queued:2,reservedBytes:300,closed:false});
    assert.deepEqual(await Promise.all(results),bytes.map(value=>({source:"local",bytes:value})));
    assert.deepEqual(order,["one","two","three"]);
    await rm(onePath);
    assert.deepEqual(await jobs.request("one").result,{source:"cache",bytes:bytes[0]});
    const metrics=jobs.diagnostics();
    assert.equal(metrics.admitted,4);
    assert.equal(metrics.cacheHits,1);
    assert.equal(metrics.localLoads,3);
    assert.deepEqual(metrics.frames,{acceptedFrames:3,duplicateFrames:0,encodedBytes:bytes.reduce((sum,b)=>sum+b.length,0)+3*ASSET_CHUNK_HEADER_BYTES+"onetwothree".length});
    assert.equal(metrics.service.samples,4);
    await jobs.close();
    assert.deepEqual(jobs.stats(),{active:0,queued:0,reservedBytes:0,closed:true});
});

test("framed source rejects bad source and catalog mismatch without publishing or blocking the next job",async t=>{
    const {cache,bytes,sources,catalog}=await jobSetup(t);
    await writeFile(sources.get("one")!,data(bytes[0].length,9));
    const jobs=new LocalAssetJobs(cache,catalog,sources,3,300,22);
    const failed=jobs.request("one"),next=jobs.request("two");
    await assert.rejects(failed.result,/integrity/);
    assert.deepEqual(await next.result,{source:"local",bytes:bytes[1]});
    await jobs.close();
    const owner=new LocalFramedAssetCache(cache,catalog,23);
    const wrong=new AssetCatalog([spec("two",data(bytes[1].length,9))]);
    await assert.rejects(loadLocalFramedAsset(wrong,owner,"two",sources.get("two")!),/integrity/);
    assert.equal(owner.stats().phase,"idle");
    assert.equal((await new LocalAssetCache(cache,catalog).audit()).verifiedBytes,bytes[1].length);
});

test("framed loader cancellation after a bounded batch retires ticket and allows fresh work",async t=>{
    const {item,bytes,catalog,cacheRoot,source,cache}=await setup(t);
    const owner=new LocalFramedAssetCache(cacheRoot,catalog,24);
    const controller=new AbortController();
    const receive=owner.receive.bind(owner);
    let calls=0;
    owner.receive=(ticket,frame)=>{
        const result=receive(ticket,frame);
        if(++calls===1) controller.abort();
        return result;
    };
    await assert.rejects(loadLocalFramedAsset(catalog,owner,item.id,source,controller.signal),{name:"AbortError"});
    assert.ok(calls>=1 && calls<=4);
    assert.deepEqual(owner.stats(),{phase:"idle",active:0,reservedBytes:0});
    assert.equal((await cache.audit()).verifiedBytes,0);
    owner.receive=receive;
    assert.deepEqual(await loadLocalFramedAsset(catalog,owner,item.id,source),{source:"local",bytes});
});

test("framed visibility assembles coalesced original residency and revalidates warm cache without source",async t=>{
    const {item,bytes,root,cacheRoot,source}=await setup(t);
    const alias={...item,id:"alias"};
    const catalog=new AssetCatalog([item,alias]);
    const sources=new Map([[item.id,source],[alias.id,join(root,"absent-alias")]]);
    const visibility=new LocalAssetVisibility(cacheRoot,catalog,sources,2,bytes.length,25);
    const view=[{slot:1,id:item.id,priority:255},{slot:2,id:alias.id,priority:0}];
    visibility.setDesired(1,view);
    assert.equal(visibility.stats().ready,0);
    await visibility.step().settled;
    assert.deepEqual(visibility.read(1),bytes);
    assert.deepEqual(visibility.read(2),bytes);
    assert.equal(visibility.stats().scene.uniqueContents,1);
    assert.equal(visibility.stats().scene.residentBytes,bytes.length);
    visibility.setDesired(2,[]);
    assert.equal(visibility.stats().scene.reservedBytes,0);
    await rm(source);
    visibility.setDesired(3,[{slot:3,id:alias.id,priority:0}]);
    await visibility.step().settled;
    assert.deepEqual(visibility.read(3),bytes);
    const metrics=visibility.diagnostics();
    assert.equal(metrics.admitted,2); // two physical jobs, not three presentation references
    assert.equal(metrics.localLoads,1);
    assert.equal(metrics.cacheHits,1);
    assert.equal(metrics.deliveredBytes,2*bytes.length);
    assert.deepEqual(metrics.frames,{acceptedFrames:Math.ceil(bytes.length/CHUNK_BYTES),duplicateFrames:0,
        encodedBytes:bytes.length+Math.ceil(bytes.length/CHUNK_BYTES)*(ASSET_CHUNK_HEADER_BYTES+item.id.length)});
    await visibility.close();
    assert.equal(visibility.stats().scene.reservedBytes,0);
});

test("shared presentation demand coalesces aliases, preserves independent bytes and cancels only one consumer", async (t) => {
    const { root, cacheRoot, bytes, item, source } = await setup(t);
    const alias = {...item,id:"alias"};
    const catalog = new AssetCatalog([item,alias]);
    const demand = new LocalAssetDemand(cacheRoot,catalog,new Map([[item.id,source],[alias.id,join(root,"missing")]]));
    const a = demand.request(1,item.id), b = demand.request(2,alias.id), c = demand.request(3,item.id);
    assert.deepEqual(demand.stats(),{subscribers:3,groups:1,reservedDeliveryBytes:3*bytes.length,closed:false,
        jobs:{active:1,queued:0,reservedBytes:bytes.length,closed:false}});
    const rejected = assert.rejects(a.result,{name:"AbortError"});
    assert.equal(demand.cancel(a.ticket),true);
    await rejected;
    const [second,third] = await Promise.all([b.result,c.result]);
    assert.equal(second.source,"local"); assert.equal(third.source,"local");
    assert.deepEqual(second.bytes,bytes); assert.deepEqual(third.bytes,bytes);
    second.bytes.fill(0);
    assert.deepEqual(third.bytes,bytes);
    assert.equal(demand.stats().reservedDeliveryBytes,0);
    assert.equal(demand.stats().groups,0);
    assert.deepEqual(await demand.request(2,alias.id).result,{source:"cache",bytes});
    await demand.close();
});

test("shared demand enforces count and delivery-byte bounds and fences stale slot tickets", async (t) => {
    const { cache, sources, catalog, bytes } = await jobSetup(t);
    assert.throws(()=>new LocalAssetDemand(cache,catalog,sources,MAX_ASSET_DEMANDS+1),/policy/);
    const demand = new LocalAssetDemand(cache,catalog,sources,2,200);
    assert.throws(()=>demand.request(0,"one"),/slot/);
    assert.throws(()=>demand.request(1,"unknown"),/trusted catalog/);
    const a = demand.request(1,"one"), b = demand.request(2,"one");
    assert.throws(()=>demand.request(1,"two"),/already pending/);
    assert.throws(()=>demand.request(3,"one"),/backpressure/);
    assert.equal(demand.cancel({...a.ticket}),false);
    await Promise.all([a.result,b.result]);
    const next = demand.request(1,"one");
    assert.notEqual(next.ticket.generation,a.ticket.generation);
    assert.equal(demand.cancel(a.ticket),false);
    assert.deepEqual(await next.result,{source:"cache",bytes:bytes[0]});
    await demand.close();

    const byBytes = new LocalAssetDemand(cache,catalog,sources,3,199);
    const first = byBytes.request(1,"one");
    assert.throws(()=>byBytes.request(2,"one"),/backpressure/);
    await first.result;
    await byBytes.close();
});

test("last consumer cancellation drains the physical group, then permits a fresh request", async (t) => {
    const { cache, sources, catalog, bytes } = await jobSetup(t);
    const demand = new LocalAssetDemand(cache,catalog,sources);
    const a = demand.request(1,"one"), b = demand.request(2,"one");
    const outcomes = Promise.allSettled([a.result,b.result]);
    assert.equal(demand.cancel(a.ticket),true);
    assert.equal(demand.cancel(b.ticket),true);
    assert.throws(()=>demand.request(3,"one"),/draining/);
    assert.equal(demand.stats().reservedDeliveryBytes,0);
    assert.equal(demand.stats().jobs.reservedBytes,100);
    for (const outcome of await outcomes) assert.equal(outcome.status,"rejected");
    // Closing waits for the old group to settle; a separate local owner can then reuse the cache.
    await demand.close();
    assert.deepEqual(demand.stats(),{subscribers:0,groups:0,reservedDeliveryBytes:0,closed:true,
        jobs:{active:0,queued:0,reservedBytes:0,closed:true}});
    const reopened = new LocalAssetDemand(cache,catalog,sources);
    assert.deepEqual(await reopened.request(1,"one").result,{source:"local",bytes:bytes[0]});
    await reopened.close();
});

test("shared failure rejects all matching consumers, unrelated work proceeds and close drains", async (t) => {
    const { root, cache, sources, catalog, bytes } = await jobSetup(t);
    sources.set("one",join(root,"missing"));
    const demand = new LocalAssetDemand(cache,catalog,sources);
    const a = demand.request(1,"one"), b = demand.request(2,"one"), c = demand.request(3,"two");
    await Promise.all([assert.rejects(a.result,{code:"ENOENT"}),assert.rejects(b.result,{code:"ENOENT"})]);
    assert.deepEqual(await c.result,{source:"local",bytes:bytes[1]});
    const next = demand.request(1,"three");
    const rejected = assert.rejects(next.result,{name:"AbortError"});
    await demand.close();
    await rejected;
    assert.equal(demand.stats().groups,0);
    assert.throws(()=>demand.request(1,"three"),/closed/);
});

test("shared demand caps distinct groups including cancelled queued groups until settlement", async (t) => {
    const {root,cache} = await jobSetup(t);
    const specs = Array.from({length:MAX_ASSET_JOBS+1},(_,i)=>spec(`group-${i}`,data(8,i)));
    const sources = new Map<string,string>();
    for (let i=0;i<specs.length;i++) {
        const path = join(root,specs[i].id);
        await writeFile(path,data(8,i));
        sources.set(specs[i].id,path);
    }
    const demand = new LocalAssetDemand(cache,new AssetCatalog(specs),sources);
    const tasks = specs.slice(0,MAX_ASSET_JOBS).map((s,i)=>demand.request(i+1,s.id));
    const outcomes = Promise.allSettled(tasks.map(task=>task.result));
    assert.throws(()=>demand.request(MAX_ASSET_JOBS+1,specs[MAX_ASSET_JOBS].id),/group backpressure/);
    const last = tasks[tasks.length-1];
    assert.equal(demand.cancel(last.ticket),true);
    assert.throws(()=>demand.request(MAX_ASSET_JOBS+1,specs[MAX_ASSET_JOBS].id),/group backpressure/);
    await assert.rejects(last.result,{name:"AbortError"});
    const replacement = demand.request(MAX_ASSET_JOBS+1,specs[MAX_ASSET_JOBS].id);
    const replacementOutcome = Promise.allSettled([replacement.result]);
    await demand.close();
    await outcomes; await replacementOutcome;
    assert.equal(demand.stats().groups,0);
});

test("asset scene shares one verified resident copy across aliases and releases it at last reference", async (t) => {
    const {root,cacheRoot,bytes,item,source} = await setup(t);
    const alias = {...item,id:"alias"};
    const catalog = new AssetCatalog([item,alias]);
    const scene = new LocalAssetScene(cacheRoot,catalog,new Map([[item.id,source],[alias.id,join(root,"missing")]]));
    const a = scene.request(1,item.id), b = scene.request(2,alias.id);
    assert.deepEqual(scene.stats(),{pending:2,resident:0,uniqueContents:1,reservedBytes:bytes.length,residentBytes:0,closed:false});
    assert.throws(()=>scene.read(a.ticket),/not resident/);
    await Promise.all([a.ready,b.ready]);
    assert.deepEqual(scene.stats(),{pending:0,resident:2,uniqueContents:1,reservedBytes:bytes.length,residentBytes:bytes.length,closed:false});
    scene.read(a.ticket).fill(0);
    assert.deepEqual(scene.read(b.ticket),bytes);
    await rm(source);
    // A resident read must use the immutable backing bytes even if disk later changes.
    await writeFile(join(cacheRoot,`sha256-${item.sha256}.bin`),Buffer.alloc(bytes.length));
    const c = scene.request(3,item.id); // already resident, no disk load
    assert.equal(await c.ready,c.ticket);
    assert.deepEqual(scene.read(c.ticket),bytes);
    assert.equal(scene.release(a.ticket),true);
    assert.equal(scene.release(b.ticket),true);
    assert.equal(scene.stats().residentBytes,bytes.length);
    assert.equal(scene.release(c.ticket),true);
    assert.equal(scene.stats().residentBytes,0);
    assert.equal(scene.stats().reservedBytes,0);
    assert.throws(()=>scene.read(c.ticket),/not resident/);
    const renewed = scene.request(3,item.id);
    await assert.rejects(renewed.ready,/integrity/);
    assert.equal(scene.stats().reservedBytes,0);
    await scene.close();
});

test("asset scene bounds unique content and slots through pending and resident lifetime", async (t) => {
    const {cache,sources,catalog,bytes} = await jobSetup(t);
    const scene = new LocalAssetScene(cache,catalog,sources,2,100);
    const a = scene.request(1,"one"), b = scene.request(2,"one");
    assert.throws(()=>scene.request(3,"two"),/backpressure/);
    assert.throws(()=>scene.request(1,"one"),/occupied/);
    assert.throws(()=>scene.request(0,"one"),/slot/);
    await Promise.all([a.ready,b.ready]);
    scene.release(a.ticket);
    assert.throws(()=>scene.request(3,"two"),/backpressure/);
    scene.release(b.ticket);
    const next = scene.request(1,"two");
    assert.notEqual(next.ticket.generation,a.ticket.generation);
    assert.equal(scene.release(a.ticket),false);
    await next.ready;
    assert.deepEqual(scene.read(next.ticket),bytes[1]);
    assert.throws(()=>scene.read({...next.ticket}),/not resident/);
    await scene.close();
    assert.equal(scene.stats().reservedBytes,0);
});

test("retire pending slot and reuse its identity without old completion activating it", async (t) => {
    const {cache,sources,catalog,bytes} = await jobSetup(t);
    const scene = new LocalAssetScene(cache,catalog,sources);
    const old = scene.request(1,"one"), survivor = scene.request(2,"one");
    const rejected = assert.rejects(old.ready,{name:"AbortError"});
    assert.equal(scene.release(old.ticket),true);
    const fresh = scene.request(1,"two");
    await rejected;
    await Promise.all([survivor.ready,fresh.ready]);
    assert.throws(()=>scene.read(old.ticket),/not resident/);
    assert.equal(scene.release(old.ticket),false);
    assert.deepEqual(scene.read(fresh.ticket),bytes[1]);
    assert.deepEqual(scene.read(survivor.ticket),bytes[0]);
    assert.equal(scene.stats().resident,2);
    await scene.close();
});

test("asset scene failure releases slot and budget, shutdown cancels pending and removes residents", async (t) => {
    const {root,cache,sources,catalog} = await jobSetup(t);
    sources.set("one",join(root,"missing"));
    const scene = new LocalAssetScene(cache,catalog,sources,2,200);
    const first = scene.request(1,"one");
    await assert.rejects(first.ready,{code:"ENOENT"});
    assert.equal(scene.stats().reservedBytes,0);
    const ready = scene.request(1,"two");
    await ready.ready;
    const pending = scene.request(2,"three");
    const rejected = assert.rejects(pending.ready,{name:"AbortError"});
    await scene.close();
    await rejected;
    assert.deepEqual(scene.stats(),{pending:0,resident:0,uniqueContents:0,reservedBytes:0,residentBytes:0,closed:true});
    assert.throws(()=>scene.read(ready.ticket),/not resident/);
    assert.throws(()=>scene.request(1,"two"),/closed/);
    await scene.close();
});

test("visibility validates complete view atomically, prioritizes and bounds explicit starts", async (t) => {
    const {cache,sources,catalog,bytes} = await jobSetup(t);
    assert.throws(()=>new LocalAssetVisibility(cache,catalog,sources,MAX_VISIBILITY_STARTS+1),/budget/);
    const visibility = new LocalAssetVisibility(cache,catalog,sources,1);
    const view = [{slot:1,id:"one",priority:10},{slot:2,id:"two",priority:20},{slot:3,id:"three",priority:20}];
    visibility.setDesired(1,view);
    assert.throws(()=>visibility.setDesired(2,[view[0],{...view[1],id:"unknown"}]),/trusted catalog/);
    assert.throws(()=>visibility.setDesired(2,[view[0],view[0]]),/entry/);
    assert.throws(()=>visibility.setDesired(1,[]),/revision/);
    assert.equal(visibility.stats().desired,3);
    assert.equal(visibility.stats().revision,1);
    let step = visibility.step();
    assert.equal(step.started,1);
    assert.equal(visibility.state(2),"pending");
    assert.equal(visibility.state(3),"waiting");
    await step.settled;
    assert.deepEqual(visibility.read(2),bytes[1]);
    step=visibility.step(); await step.settled;
    assert.equal(visibility.state(3),"ready");
    step=visibility.step(); await step.settled;
    assert.equal(visibility.stats().ready,3);
    assert.equal(visibility.setDesired(2,[]),3);
    assert.equal(visibility.stats().scene.residentBytes,0);
    await visibility.close();
});

test("visibility immediately retires obsolete pending/ready slots and fences replaced completions", async (t) => {
    const {cache,sources,catalog,bytes} = await jobSetup(t);
    const visibility = new LocalAssetVisibility(cache,catalog,sources,2);
    visibility.setDesired(1,[{slot:1,id:"one",priority:0},{slot:2,id:"one",priority:0}]);
    const old=visibility.step();
    assert.equal(old.started,2);
    assert.equal(visibility.setDesired(2,[{slot:1,id:"two",priority:1},{slot:2,id:"one",priority:2}]),1);
    const fresh=visibility.step();
    await Promise.all([old.settled,fresh.settled]);
    assert.deepEqual(visibility.read(1),bytes[1]);
    assert.deepEqual(visibility.read(2),bytes[0]);
    assert.equal(visibility.setDesired(3,[{slot:2,id:"one",priority:0}]),1);
    assert.throws(()=>visibility.read(1),/not ready/);
    assert.equal(visibility.state(1),undefined);
    assert.equal(visibility.state(2),"ready");
    await visibility.close();
});

test("visibility defers pressure without evicting retained data and makes progress after removal", async (t) => {
    const {cache,sources,catalog,bytes} = await jobSetup(t);
    const visibility = new LocalAssetVisibility(cache,catalog,sources,3,100);
    visibility.setDesired(1,[{slot:1,id:"one",priority:100}]);
    await visibility.step().settled;
    visibility.setDesired(2,[{slot:1,id:"one",priority:0},{slot:2,id:"two",priority:255},{slot:3,id:"one",priority:0}]);
    const step=visibility.step();
    assert.equal(step.deferred,1);
    assert.equal(step.started,1); // pressure on a unique content cannot block an alias/retained content
    await step.settled;
    assert.equal(visibility.state(2),"waiting");
    assert.equal(visibility.state(3),"ready");
    visibility.setDesired(3,[{slot:2,id:"two",priority:0}]);
    await visibility.step().settled;
    assert.deepEqual(visibility.read(2),bytes[1]);
    await visibility.close();
});

test("visibility failure remains until membership changes; no implicit retry", async (t) => {
    const {root,cache,sources,catalog,bytes} = await jobSetup(t);
    const path=join(root,"temporarily-missing");
    sources.set("one",path);
    const visibility = new LocalAssetVisibility(cache,catalog,sources);
    const view=[{slot:1,id:"one",priority:0}];
    visibility.setDesired(1,view);
    await visibility.step().settled;
    assert.equal(visibility.state(1),"failed");
    await writeFile(path,bytes[0]);
    visibility.setDesired(2,view);
    assert.equal(visibility.step().started,0);
    visibility.setDesired(3,[]);
    visibility.setDesired(4,view);
    await visibility.step().settled;
    assert.deepEqual(visibility.read(1),bytes[0]);
    await visibility.close();
    assert.equal(visibility.stats().scene.reservedBytes,0);
});

for(const epoch of [undefined,42]) test(`explicit visibility re-arm recovers only failed retained slots (${epoch===undefined?"direct":"framed"})`,async t=>{
    const {root,cache,sources,catalog,bytes}=await jobSetup(t);
    const absent=join(root,"restored-source");
    sources.set("one",absent);
    const owner=new LocalAssetVisibility(cache,catalog,sources,2,300,epoch);
    const view=[{slot:1,id:"one",priority:255},{slot:2,id:"two",priority:1}];
    try {
        owner.setDesired(1,view);
        const pending=owner.step();
        assert.throws(()=>owner.rearmFailed(1,[1]),/membership/);
        await pending.settled;
        assert.equal(owner.stats().retryEligible,1);
        assert.equal(owner.state(2),"ready");
        owner.setDesired(2,view);
        const before=captureResourceReport(owner);
        for(const rejected of [[],[1,1],[1,2],[1,3],[1,NaN],Array(17).fill(1)]) {
            assert.throws(()=>owner.rearmFailed(2,rejected),/retry/);
            assert.deepEqual(captureResourceReport(owner),before);
        }
        assert.throws(()=>owner.rearmFailed(1,[1]),/revision/);
        await writeFile(absent,bytes[0],{flag:"wx"});
        assert.equal(owner.step().started,0);
        assert.equal(owner.rearmFailed(2,[1]),1);
        assert.equal(owner.state(1),"waiting");
        assert.equal(owner.stats().retryEligible,0);
        assert.equal(owner.stats().rearmedSlots,1);
        assert.equal(owner.diagnostics().admitted,2); // re-arm is not physical admission
        assert.deepEqual(owner.read(2),bytes[1]);
        assert.throws(()=>owner.rearmFailed(2,[1]),/membership/);
        await owner.step().settled;
        assert.deepEqual(owner.read(1),bytes[0]);
        assert.deepEqual(owner.read(2),bytes[1]);
        assert.equal(owner.diagnostics().admitted,3);
        assert.equal(owner.diagnostics().failed,1);
        assert.equal(owner.diagnostics().current.reservedBytes,0);
        assert.match(formatResourceReport(captureResourceReport(owner)),/1 re-armed/);
    } finally {await owner.close();}
    assert.throws(()=>owner.rearmFailed(2,[1]),/closed/);
    assert.equal(owner.stats().scene.reservedBytes,0);
});

test("re-arm batch is atomic, integrity checks remain mandatory, retry allowance survives retained revisions",async t=>{
    const {root,cache,sources,catalog,bytes}=await jobSetup(t);
    const absent=join(root,"restored-source");
    sources.set("one",absent);
    sources.set("three",join(root,"still-missing"));
    const owner=new LocalAssetVisibility(cache,catalog,sources,3,300,43);
    const view=[{slot:1,id:"one",priority:255},{slot:2,id:"two",priority:2},{slot:3,id:"three",priority:1}];
    try {
        owner.setDesired(1,view);
        await owner.step().settled;
        assert.equal(owner.stats().retryEligible,2);
        assert.throws(()=>owner.rearmFailed(1,[1,2,3]),/membership/);
        assert.equal(owner.stats().retryEligible,2);
        assert.equal(owner.rearmFailed(1,[1,3]),2);
        await writeFile(absent,data(bytes[0].length,99),{flag:"wx"});
        owner.setDesired(2,view);
        await owner.step().settled;
        assert.equal(owner.state(1),"failed");
        assert.equal(owner.state(3),"failed");
        assert.equal(owner.stats().retryEligible,0);
        assert.equal(owner.stats().rearmedSlots,2);
        assert.equal(owner.diagnostics().failed,4);
        assert.equal(owner.diagnostics().cacheCapacityDenied,0);
        assert.equal(owner.step().started,0);
        assert.throws(()=>owner.rearmFailed(2,[1]),/membership/);
        assert.equal((await new LocalAssetCache(cache,catalog).audit()).verifiedBytes,bytes[1].length);
        await writeFile(absent,bytes[0]); // original test file only
        owner.setDesired(3,[view[1],view[2]]);
        owner.setDesired(4,view);
        await owner.step().settled;
        assert.deepEqual(owner.read(1),bytes[0]);
        assert.deepEqual(owner.read(2),bytes[1]);
        assert.equal(owner.stats().retryEligible,0);
        assert.equal(owner.diagnostics().current.reservedBytes,0);
    } finally {await owner.close();}
});

test("visibility bounded wait age lets an older low priority slot outrank newly arrived demand", async (t) => {
    const {cache,sources,catalog} = await jobSetup(t);
    const visibility = new LocalAssetVisibility(cache,catalog,sources,1,100);
    visibility.setDesired(1,[{slot:1,id:"one",priority:255},{slot:2,id:"two",priority:0}]);
    await visibility.step().settled;
    for(let i=0;i<256;i++) {
        const step=visibility.step();
        assert.equal(step.started,0);
        assert.equal(step.deferred,1);
    }
    visibility.setDesired(2,[{slot:2,id:"two",priority:0},{slot:3,id:"three",priority:255}]);
    const step=visibility.step();
    assert.equal(step.started,1);
    assert.equal(visibility.state(2),"pending");
    assert.equal(visibility.state(3),"waiting");
    await step.settled;
    await visibility.close();
});

const entityBindings:EntityAssetBindings={player:"one",vehicle:"two",npc:"one",object:"three"};
function entity(id:bigint,x:number,kind:SyntheticEntity["kind"]="npc",dimension=0):SyntheticEntity {
    return {id,kind,dimension,x,y:0,z:0};
}

test("entity asset bridge projects the nearest 64 of a full 512-record view with exact u64 identities",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const own=(1n<<64n)-1n,epoch=99n;
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,own,epoch);
    try {
        const entities=[entity(own,0,"player"),...Array.from({length:MAX_SYNTHETIC_VIEW_ENTITIES-1},(_,i)=>entity(BigInt(511-i),511-i))];
        // Equal distance at the boundary is resolved by exact entity ID, not input order.
        entities[511]=entity(1n,64);
        entities[447]=entity(65n,64);
        assert.deepEqual(owner.sync({epoch,tick:0n,entities}),{selected:64,omitted:447,retired:0});
        assert.equal(owner.state(own),undefined);
        assert.equal(owner.state(64n),"waiting");
        assert.equal(owner.state(65n),undefined);
        for(let i=0;i<4;i++) {const step=owner.step();assert.equal(step.started,16);await step.settled;}
        assert.equal(owner.stats().report.visibility.ready,64);
        assert.equal(owner.stats().report.residency.uniqueContents,1);
        assert.equal(owner.stats().report.jobs.admitted,1);
        assert.deepEqual(owner.read(1n),bytes[0]);
        assert.deepEqual(owner.read(64n),bytes[0]);
        const before=owner.stats();
        for(const invalid of [
            {epoch:epoch+1n,tick:1n,entities}, {epoch,tick:0n,entities}, {epoch,tick:1n,entities:[...entities,entity(512n,0)]},
            {epoch,tick:1n,entities:entities.slice(1)}, {epoch,tick:1n,entities:[entities[0],entities[1],entities[1]]},
            {epoch,tick:1n,entities:[entities[0],entity(2n,20100)]}, {epoch,tick:1n,entities:[entities[0],entity(2n,NaN)]},
            {epoch,tick:1n,entities:[entities[0],entity(2n,0,"npc",1)]}, {epoch,tick:1n,entities:[entity(own,0,"object")]},
            {epoch,tick:1n,entities:[entities[0],entity(1n<<64n,0)]}, {epoch,tick:1n,entities:[entities[0],entity(0n,0)]},
            {epoch,tick:1n,entities:[entities[0],entity(511n,511,"npc",1),...entities.slice(2)]}, // invalid omitted record
        ]) {assert.throws(()=>owner.sync(invalid),/entity asset/);assert.deepEqual(owner.stats(),before);}
        assert.deepEqual(owner.sync({epoch,tick:1n,entities:[...entities].reverse()}),{selected:64,omitted:447,retired:0});
        assert.equal(owner.step().started,0);
        assert.equal(owner.stats().report.jobs.admitted,1);
    } finally {await owner.close();}
    assert.equal(owner.stats().report.residency.reservedBytes,0);
});

test("entity asset bridge retires replaced membership and never attaches stale completions even for equal assets",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,7n,1,1,300,7);
    try {
        owner.sync({epoch:7n,tick:1n,entities:[entity(1n,0,"player"),entity(2n,2),entity(3n,5)]});
        const old=owner.step();
        assert.equal(owner.state(2n),"pending");
        assert.deepEqual(owner.sync({epoch:7n,tick:2n,entities:[entity(1n,0,"player"),entity(3n,1)]}),{selected:1,omitted:0,retired:1});
        const deferred=owner.step();
        assert.equal(deferred.started,0);assert.equal(deferred.deferred,1);
        await old.settled;
        assert.equal(owner.state(2n),undefined);
        assert.throws(()=>owner.read(3n),/not ready/);
        await owner.settlePhysical(); // subscriber settlement is not physical cancellation cleanup
        assert.equal(owner.stats().report.jobs.current.reservedBytes,0);
        await owner.step().settled;
        assert.deepEqual(owner.read(3n),bytes[0]);
        assert.deepEqual(owner.sync({epoch:7n,tick:3n,entities:[entity(1n,0,"player"),entity(3n,8,"player")]}),{selected:1,omitted:0,retired:1});
        assert.equal(owner.state(3n),"waiting"); // different kind, same asset binding
        await owner.step().settled;
        assert.deepEqual(owner.read(3n),bytes[0]);
        assert.deepEqual(owner.sync({epoch:7n,tick:4n,entities:[entity(1n,0,"player",1),entity(3n,8,"player",1)]}),{selected:1,omitted:0,retired:1});
        assert.equal(owner.state(3n),"waiting");
        await owner.step().settled;
        assert.deepEqual(owner.read(3n),bytes[0]);
        assert.equal(owner.stats().report.jobs.current.reservedBytes,0);
    } finally {await owner.close();}
    assert.throws(()=>owner.sync({epoch:7n,tick:5n,entities:[entity(1n,0,"player")]}),/closed/);
});

test("entity asset bridge validates bindings, preserves operator retry fencing and recovers verified bytes",async t=>{
    const {cache,root,sources,catalog,bytes}=await jobSetup(t);
    const absent=join(root,"unavailable");sources.set("one",absent);
    assert.throws(()=>new LocalEntityAssets(cache,catalog,sources,{...entityBindings,npc:"unknown"},1n,1n),/catalog/);
    assert.throws(()=>new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,1n,65),/limit/);
    assert.throws(()=>new LocalEntityAssets(cache,catalog,sources,entityBindings,0n,1n),/identity/);
    const mutable={...entityBindings};
    const owner=new LocalEntityAssets(cache,catalog,sources,mutable,1n,1n,2,2,300);
    mutable.npc="three";
    try {
        const entities=[entity(1n,0,"player"),entity(2n,1),entity(3n,2,"vehicle")];
        owner.sync({epoch:1n,tick:1n,entities});await owner.step().settled;
        assert.equal(owner.state(2n),"failed");assert.deepEqual(owner.read(3n),bytes[1]);
        owner.sync({epoch:1n,tick:2n,entities});
        assert.throws(()=>owner.rearmFailed(1n,[2n]),/tick/);
        assert.throws(()=>owner.rearmFailed(2n,[2n,3n]),/membership/);
        await writeFile(absent,bytes[0],{flag:"wx"});
        assert.equal(owner.rearmFailed(2n,[2n]),1);
        await owner.step().settled;
        assert.deepEqual(owner.read(2n),bytes[0]);assert.deepEqual(owner.read(3n),bytes[1]);
        assert.equal(owner.stats().report.visibility.rearmedSlots,1);
        assert.equal(owner.stats().report.jobs.admitted,3);
    } finally {await owner.close();}
});

test("local full view matches shared original golden bytes with exact uint64 values and defensive decoding",async()=>{
    const max=(1n<<64n)-1n,tick=0x0102030405060708n,epoch=max;
    const records=[{...entity(1n,1,"player",7),y:-2},entity(max,10,"vehicle",7)];
    const golden=Buffer.from((await readFile(new URL("./testdata/entity-view-v1.hex",import.meta.url),"ascii")).trim(),"hex");
    assert.equal(golden.length,87);
    assert.deepEqual(encodeLocalFullView({epoch,tick,entities:[...records].reverse()},9n),golden);
    const decoded=decodeLocalFullView(golden,epoch);
    assert.deepEqual(decoded,{epoch,tick,entities:records});
    assert.ok(Object.isFrozen(decoded)&&Object.isFrozen(decoded.entities)&&decoded.entities.every(Object.isFrozen));
    golden.fill(0); // decoded data is independent of the source buffer
    assert.deepEqual(decoded.entities,records);
    assert.equal(decoded.tick,tick);
});

test("local full view rejects malformed complete frames, deltas, invalid records and noncanonical order",()=>{
    const epoch=1n,frame=encodeLocalFullView({epoch,tick:2n,entities:[entity(1n,0,"player"),entity(2n,4)]});
    const mutated=(mutate:(bytes:Buffer)=>void)=>{const copy=Buffer.from(frame);mutate(copy);return copy;};
    for(const invalid of [
        frame.subarray(0,frame.length-1),Buffer.concat([frame,Buffer.of(0)]),Buffer.alloc(MAX_LOCAL_FULL_VIEW_BYTES+1),
        mutated(b=>{b[0]=0;}),mutated(b=>{b[4]=2;}),mutated(b=>{b[6]=1;}),mutated(b=>{b[7]=1;}),
        mutated(b=>{b[16]=1;b.writeBigUInt64LE(1n,17);}),mutated(b=>{b.writeBigUInt64LE(1n,17);}),
        mutated(b=>{b.writeUInt16LE(1,35);}),mutated(b=>{b.writeUInt16LE(0,33);}),mutated(b=>{b.writeUInt16LE(513,33);}),
        mutated(b=>{b.writeBigUInt64LE(0n,37);}),mutated(b=>{b.writeBigUInt64LE(1n,62);}),mutated(b=>{b.writeBigUInt64LE(3n,37);}),
        mutated(b=>{b[45]=5;}),mutated(b=>{b.writeFloatLE(NaN,50);}),mutated(b=>{b.writeFloatLE(Infinity,54);}),
        mutated(b=>{b.writeFloatLE(20001,58);}),
    ]) assert.throws(()=>decodeLocalFullView(invalid,epoch),/local full view/);
    for(const invalid of [0n,-1n,1n<<64n,1 as unknown as bigint]) assert.throws(()=>decodeLocalFullView(frame,invalid),/epoch/);
    assert.throws(()=>encodeLocalFullView({epoch,tick:2n,entities:[entity(1n,0),entity(1n,5)]}),/duplicate/);
    assert.throws(()=>encodeLocalFullView({epoch,tick:2n,entities:[entity(1n,Infinity)]}),/entity/);
    assert.throws(()=>encodeLocalFullView({epoch,tick:1n<<64n,entities:[entity(1n,0)]}),/values/);
});

test("bounded full-frame projection rejects stale/foreign/invalid views before membership mutation",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=9n,own=1n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,own,epoch);
    try {
        const entities=[entity(own,0,"player"),...Array.from({length:511},(_,i)=>entity(BigInt(i+2),i+1))];
        const frame=encodeLocalFullView({epoch,tick:1n,entities});
        assert.equal(frame.length,MAX_LOCAL_FULL_VIEW_BYTES);
        assert.equal(frame.length,12837);
        assert.deepEqual(syncLocalFullView(owner,frame,epoch),{selected:64,omitted:447,retired:0});
        for(let i=0;i<4;i++) await owner.step().settled;
        assert.deepEqual(owner.read(2n),bytes[0]);
        const before=owner.stats();
        assert.throws(()=>syncLocalFullView(owner,frame,epoch),/tick/);
        const fresh=encodeLocalFullView({epoch,tick:2n,entities});
        assert.throws(()=>syncLocalFullView(owner,fresh,epoch+1n),/epoch/);
        const badDimension=Buffer.from(fresh);badDimension.writeUInt32LE(1,37+511*25+9); // omitted entity
        assert.throws(()=>syncLocalFullView(owner,badDimension,epoch),/dimension/);
        const noOwn=encodeLocalFullView({epoch,tick:2n,entities:entities.slice(1)});
        assert.throws(()=>syncLocalFullView(owner,noOwn,epoch),/own/);
        assert.deepEqual(owner.stats(),before);
        assert.deepEqual(syncLocalFullView(owner,fresh,epoch),{selected:64,omitted:447,retired:0});
        assert.equal(owner.step().started,0);
        assert.equal(owner.stats().report.jobs.admitted,1);
    } finally {await owner.close();}
});

test("latest full-view mailbox coalesces only valid newer frames before resource admission",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=8n,own=1n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,own,epoch,1);
    const frame=(tick:bigint,remote:SyntheticEntity)=>encodeLocalFullView({epoch,tick,entities:[entity(own,0,"player"),remote]});
    try {
        assert.equal(owner.applyLatest(),null);
        assert.equal(offerLocalFullView(owner,frame(1n,entity(2n,1)),epoch),"queued");
        assert.equal(offerLocalFullView(owner,frame(2n,entity(3n,1,"vehicle")),epoch),"replaced");
        const latest=frame(3n,entity(4n,1,"object"));
        assert.equal(offerLocalFullView(owner,latest,epoch),"replaced");
        latest.fill(0); // the pending DTO owns its validated records
        const before=owner.stats();
        assert.deepEqual(before.mailbox,{offered:3,coalesced:2,applied:0,discarded:0,pending:1,pendingEntities:2});
        assert.equal(before.report.jobs.admitted,0);
        assert.throws(()=>offerLocalFullView(owner,frame(2n,entity(2n,1)),epoch),/pending tick/);
        assert.throws(()=>offerLocalFullView(owner,frame(3n,entity(2n,1)),epoch),/pending tick/);
        assert.throws(()=>offerLocalFullView(owner,frame(4n,entity(2n,1)),epoch+1n),/epoch/);
        assert.throws(()=>offerLocalFullView(owner,frame(4n,entity(2n,1,"npc",1)),epoch),/dimension/);
        assert.throws(()=>offerLocalFullView(owner,Buffer.alloc(62),epoch),/header/);
        assert.throws(()=>owner.step(),/pending view/);
        assert.throws(()=>syncLocalFullView(owner,frame(4n,entity(2n,1)),epoch),/pending view/);
        assert.throws(()=>owner.rearmFailed(3n,[4n]),/pending view/);
        assert.deepEqual(owner.stats(),before);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        assert.equal(owner.applyLatest(),null);
        assert.equal(owner.state(2n),undefined);assert.equal(owner.state(3n),undefined);
        assert.equal(owner.state(4n),"waiting");
        await owner.step().settled;
        assert.deepEqual(owner.read(4n),bytes[2]);
        assert.equal(owner.stats().report.jobs.admitted,1);
        assert.deepEqual(owner.mailboxStats(),{offered:3,coalesced:2,applied:1,discarded:0,pending:0,pendingEntities:0});
        assert.throws(()=>offerLocalFullView(owner,frame(3n,entity(2n,1)),epoch),/epoch\/tick/);
    } finally {await owner.close();}
});

test("latest-view application retires old pending memberships and keeps physical cancellation bounded",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=9n,own=1n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,own,epoch,1,1,300,9);
    const view=(tick:bigint,remote:bigint)=>({epoch,tick,entities:[entity(own,0,"player"),entity(remote,1)]});
    try {
        owner.sync(view(1n,2n));
        const old=owner.step();
        assert.equal(owner.state(2n),"pending");
        assert.equal(owner.offer(view(2n,3n)),"queued");
        assert.equal(owner.offer(view(3n,4n)),"replaced");
        assert.equal(owner.state(2n),"pending"); // staged is not yet applied
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:1});
        assert.equal(owner.state(2n),undefined);assert.equal(owner.state(3n),undefined);
        const deferred=owner.step();assert.equal(deferred.started,0);assert.equal(deferred.deferred,1);
        await old.settled;
        assert.equal(owner.state(4n),"waiting");
        await owner.settlePhysical();
        assert.equal(owner.stats().report.jobs.current.reservedBytes,0);
        await owner.step().settled;
        assert.deepEqual(owner.read(4n),bytes[0]);
        const report=owner.stats();
        assert.equal(report.report.jobs.admitted,2);
        assert.equal(report.report.jobs.cancelledActive,1);
        assert.equal(report.report.jobs.current.reservedBytes,0);
        assert.equal(report.mailbox.coalesced,1);
    } finally {await owner.close();}
});

test("typed latest-view mailbox captures caller data and discards one pending view on close",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,1n);
    const mutable={id:2n,kind:"npc" as const,dimension:0,x:1,y:0,z:0};
    const offered={epoch:1n,tick:1n,entities:[entity(1n,0,"player"),mutable]};
    assert.equal(owner.offer(offered),"queued");
    mutable.id=3n;mutable.dimension=1;offered.entities.length=1;offered.tick=9n;
    assert.equal(owner.applyLatest()?.selected,1);
    assert.equal(owner.state(2n),"waiting");assert.equal(owner.state(3n),undefined);
    assert.equal(owner.offer({epoch:1n,tick:2n,entities:[entity(1n,0,"player")]}),"queued");
    await owner.close();await owner.close();
    assert.deepEqual(owner.mailboxStats(),{offered:2,coalesced:0,applied:1,discarded:1,pending:0,pendingEntities:0});
    assert.equal(owner.stats().selected,0);
    assert.equal(owner.stats().report.jobs.admitted,0);
    assert.throws(()=>owner.offer({epoch:1n,tick:3n,entities:[entity(1n,0,"player")]}),/closed/);
    assert.throws(()=>owner.applyLatest(),/closed/);
});

test("local full-view record ingress accepts every split boundary and copies partial input",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const epoch=7n,record=encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick:1n,entities:[entity(1n,0,"player"),entity(2n,1)]}));
    assert.equal(record.length,91);assert.equal(record.readUInt32LE(0),87);
    for(let cut=0;cut<record.length;cut++) {
        const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
        const ingress=new LocalFullViewRecordIngress(owner,epoch);
        try {
            const part=Buffer.from(record.subarray(0,cut));
            assert.deepEqual(ingress.push(part),{consumed:cut,outcome:null});
            assert.equal(ingress.stats().bufferedBytes,cut);
            assert.equal(ingress.stats().payloadReservedBytes,cut<4?0:87);
            part.fill(0); // caller storage may be reused after consumed bytes are copied
            assert.deepEqual(ingress.push(record.subarray(cut)),{consumed:record.length-cut,outcome:"queued"});
            assert.equal(ingress.stats().bufferedBytes,0);
            assert.equal(ingress.stats().payloadReservedBytes,0);
            assert.equal(owner.stats().report.jobs.admitted,0);
            assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
            assert.equal(owner.state(2n),"waiting");
            ingress.finish();assert.ok(ingress.stats().closed);
        } finally {ingress.close();await owner.close();}
    }
});

test("local full-view ingress bounds maximum records and leaves coalesced input tails to the caller",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=10n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    const ingress=new LocalFullViewRecordIngress(owner,epoch);
    try {
        const first=encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick:1n,entities:[entity(1n,0,"player"),...Array.from({length:511},(_,i)=>entity(BigInt(i+2),i+1))]}));
        const latest=encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick:2n,entities:[entity(1n,0,"player"),entity(600n,1,"vehicle")]}));
        assert.equal(first.length,MAX_LOCAL_VIEW_RECORD_BYTES);assert.equal(first.length,12841);
        const coalesced=Buffer.concat([first,latest]);
        assert.deepEqual(ingress.push(coalesced.subarray(0,4)),{consumed:4,outcome:null});
        assert.equal(ingress.stats().payloadReservedBytes,MAX_LOCAL_FULL_VIEW_BYTES);
        const rest=coalesced.subarray(4),progress=ingress.push(rest);
        assert.deepEqual(progress,{consumed:first.length-4,outcome:"queued"});
        assert.equal(owner.mailboxStats().pendingEntities,512);
        assert.deepEqual(ingress.push(rest.subarray(progress.consumed)),{consumed:latest.length,outcome:"replaced"});
        assert.deepEqual(ingress.stats(),{closed:false,bufferedBytes:0,payloadReservedBytes:0,accepted:2,coalesced:1});
        ingress.finish();
        assert.throws(()=>ingress.push(latest),/closed/);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        assert.equal(owner.state(2n),undefined);
        await owner.step().settled;
        assert.deepEqual(owner.read(600n),bytes[1]);
        assert.equal(owner.stats().report.jobs.admitted,1);
    } finally {ingress.close();await owner.close();}
});

test("local full-view ingress rejects invalid lengths before allocation and truncated EOF is terminal",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,1n);
    const valid=encodeLocalFullViewRecord(encodeLocalFullView({epoch:1n,tick:1n,entities:[entity(1n,0,"player")]}));
    try {
        for(const length of [0,37,61,63,12838,0xffff_ffff]) {
            const ingress=new LocalFullViewRecordIngress(owner,1n),prefix=Buffer.alloc(4);
            prefix.writeUInt32LE(length,0);
            assert.throws(()=>ingress.push(prefix),/length/);
            assert.deepEqual(ingress.stats(),{closed:true,bufferedBytes:0,payloadReservedBytes:0,accepted:0,coalesced:0});
            assert.throws(()=>ingress.push(valid),/closed/);
        }
        for(const cut of [1,3,4,5,valid.length-1]) {
            const ingress=new LocalFullViewRecordIngress(owner,1n);
            assert.equal(ingress.push(valid.subarray(0,cut)).outcome,null);
            assert.throws(()=>ingress.finish(),/truncated/);
            assert.equal(ingress.stats().bufferedBytes,0);assert.equal(ingress.stats().payloadReservedBytes,0);
            assert.throws(()=>ingress.finish(),/closed/);
        }
        assert.throws(()=>encodeLocalFullViewRecord(Buffer.alloc(63)),/length/);
        assert.equal(owner.mailboxStats().offered,0);
    } finally {await owner.close();}
});

test("local full-view ingress terminates on invalid or stale complete records without replacing prior accepted view",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=3n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    const record=(tick:bigint,remote:SyntheticEntity)=>encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick,entities:[entity(1n,0,"player"),remote]}));
    try {
        const ingress=new LocalFullViewRecordIngress(owner,epoch);
        const good=record(1n,entity(2n,1));
        assert.equal(ingress.push(good).outcome,"queued");
        const before=owner.stats();
        const malformed=record(2n,entity(3n,1,"vehicle"));malformed[4]=0;
        assert.throws(()=>ingress.push(malformed),/header/);
        assert.equal(ingress.stats().accepted,1);
        assert.ok(ingress.stats().closed);
        for(const rejected of [record(2n,entity(3n,1,"vehicle",1)),good]) {
            const fresh=new LocalFullViewRecordIngress(owner,epoch);
            assert.throws(()=>fresh.push(rejected),/dimension|pending tick/);
            assert.equal(fresh.stats().payloadReservedBytes,0);assert.ok(fresh.stats().closed);
            assert.deepEqual(owner.stats(),before);
        }
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        await owner.step().settled;
        assert.deepEqual(owner.read(2n),bytes[0]);
    } finally {await owner.close();}
});

/** Fixed four-record fixture harness, shared by the local and strict native acceptance tests. */
async function stageFourFixedViews(owner:LocalEntityAssets,bytes:Buffer,epoch:bigint):Promise<void> {
    assert.equal(bytes.length,4*91);
    for(let index=0;index<4;index++) {
        const start=index*91;
        assert.equal(bytes.readUInt32LE(start),87);
        const view=decodeLocalFullView(bytes.subarray(start+4,start+91),epoch);
        assert.equal(view.tick,BigInt(index+1));
    }
    const source=Readable.from([bytes.subarray(0,2),bytes.subarray(2)],{objectMode:false});
    const result=await readLocalFullViewStream(source,owner,epoch,{maxRecords:4,maxBytes:364});
    assert.equal(result.records,4);assert.equal(result.coalesced,3);assert.equal(result.bytes,364);
    assert.ok(source.destroyed);
    assert.deepEqual(owner.mailboxStats(),{offered:4,coalesced:3,applied:0,discarded:0,pending:1,pendingEntities:2});
    assert.equal(owner.stats().report.jobs.admitted,0);
}

test("fixed four-view local acceptance harness stages only final record and verifies the resulting asset",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=77n,own=1n;
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,own,epoch);
    try {
        const batch=Buffer.concat(Array.from({length:4},(_,index)=>encodeLocalFullViewRecord(encodeLocalFullView({
            epoch,tick:BigInt(index+1),entities:[entity(own,0,"player"),entity(BigInt(index+2),1,index===3?"vehicle":"npc")],
        }))));
        await stageFourFixedViews(owner,batch,epoch);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        for(const id of [2n,3n,4n]) assert.equal(owner.state(id),undefined);
        await owner.step().settled;
        assert.deepEqual(owner.read(5n),bytes[1]);
        assert.equal(owner.stats().report.jobs.admitted,1);
        assert.equal(owner.stats().report.jobs.current.reservedBytes,0);
    } finally {await owner.close();}
});

test("async local view reader pulls split and coalesced bytes without admission until explicit apply",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=13n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    const source=new PassThrough();
    try {
        const frame=(tick:bigint,id:bigint,kind:SyntheticEntity["kind"])=>encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick,entities:[entity(1n,0,"player"),entity(id,1,kind)]}));
        const first=frame(1n,2n,"npc"),second=frame(2n,3n,"vehicle");
        const task=readLocalFullViewStream(source,owner,epoch,{maxRecords:2,maxBytes:first.length+second.length});
        source.write(first.subarray(0,2));await nextTurn();
        assert.equal(owner.mailboxStats().offered,0);
        source.write(first.subarray(2,9));await nextTurn();
        assert.equal(owner.mailboxStats().offered,0);
        source.end(Buffer.concat([first.subarray(9),second]));
        const report=await task;
        assert.equal(report.records,2);assert.equal(report.coalesced,1);assert.equal(report.bytes,182);
        assert.equal(report.peakPartialPayloadBytes,87);
        assert.ok(source.destroyed);
        assert.equal(owner.stats().report.jobs.admitted,0);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        await owner.step().settled;
        assert.deepEqual(owner.read(3n),bytes[1]);
        assert.equal(owner.state(2n),undefined);
    } finally {source.destroy();await owner.close();}
});

test("async local view reader enforces byte, chunk and record budgets and preserves accepted state",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=1n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    const frame=(tick:bigint,id:bigint)=>encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick,entities:[entity(1n,0,"player"),entity(id,1)]}));
    try {
        const first=frame(1n,2n),second=frame(2n,3n);
        const overRecords=Readable.from([Buffer.concat([first,second])],{objectMode:false});
        await assert.rejects(readLocalFullViewStream(overRecords,owner,epoch,{maxRecords:1}),/record budget/);
        assert.ok(overRecords.destroyed);assert.equal(owner.mailboxStats().offered,1);
        const before=owner.stats();
        const overBytes=Readable.from([second],{objectMode:false});
        await assert.rejects(readLocalFullViewStream(overBytes,owner,epoch,{maxBytes:second.length-1}),/byte\/chunk budget/);
        assert.ok(overBytes.destroyed);
        const oversized=Readable.from([Buffer.alloc(MAX_LOCAL_VIEW_CHUNK_BYTES+1)],{objectMode:false});
        await assert.rejects(readLocalFullViewStream(oversized,owner,epoch),/chunk rejected/);
        assert.ok(oversized.destroyed);
        const chunks=new PassThrough();
        const rejected=assert.rejects(readLocalFullViewStream(chunks,owner,epoch,{maxChunks:1}),/byte\/chunk budget/);
        chunks.write(second.subarray(0,2));await nextTurn();chunks.end(second.subarray(2));
        await rejected;assert.ok(chunks.destroyed);
        assert.deepEqual(owner.stats(),before);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        await owner.step().settled;
        assert.deepEqual(owner.read(2n),bytes[0]);
    } finally {await owner.close();}
});

test("async local view reader times out or cancels stalled input and retains prior valid pending view",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=1n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    try {
        const stalled=new PassThrough();
        await assert.rejects(readLocalFullViewStream(stalled,owner,epoch,{timeoutMs:20}),/timeout/);
        assert.ok(stalled.destroyed);assert.equal(owner.mailboxStats().offered,0);
        const source=new PassThrough(),controller=new AbortController();
        const record=encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick:1n,entities:[entity(1n,0,"player"),entity(2n,1)]}));
        const cancelled=assert.rejects(readLocalFullViewStream(source,owner,epoch,{signal:controller.signal}),/local cancellation/);
        source.write(record);await nextTurn();
        assert.equal(owner.mailboxStats().offered,1);
        controller.abort(new Error("local cancellation"));await cancelled;
        assert.ok(source.destroyed);
        const before=owner.stats();
        const partial=Readable.from([record.subarray(0,5)],{objectMode:false});
        await assert.rejects(readLocalFullViewStream(partial,owner,epoch),/truncated/);
        assert.ok(partial.destroyed);
        const failed=new PassThrough();
        const failure=assert.rejects(readLocalFullViewStream(failed,owner,epoch),/local read failure/);
        failed.destroy(new Error("local read failure"));await failure;
        assert.ok(failed.destroyed);
        assert.deepEqual(owner.stats(),before);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        await owner.step().settled;
        assert.deepEqual(owner.read(2n),bytes[0]);
    } finally {await owner.close();}
});

test("async local view reader rejects invalid policy and nonbinary source before taking ownership",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,1n);
    try {
        for(const policy of [{maxRecords:0},{maxRecords:301},{maxBytes:0},{maxChunks:4097},{timeoutMs:30_001}]) {
            const source=new PassThrough();
            await assert.rejects(readLocalFullViewStream(source,owner,1n,policy),/policy\/source/);
            assert.equal(source.destroyed,false);source.destroy();
        }
        const objectSource=Readable.from([{}]);
        await assert.rejects(readLocalFullViewStream(objectSource,owner,1n),/policy\/source/);
        assert.equal(objectSource.destroyed,false);objectSource.destroy();
        const preAborted=new AbortController();preAborted.abort(new Error("already cancelled"));
        const untouched=new PassThrough();
        await assert.rejects(readLocalFullViewStream(untouched,owner,1n,{signal:preAborted.signal}),/already cancelled/);
        assert.equal(untouched.destroyed,false);untouched.destroy();
    } finally {await owner.close();}
});

function fourOriginalPipeViews(epoch:bigint):Buffer {
    return Buffer.concat(Array.from({length:4},(_,index)=>encodeLocalFullViewRecord(encodeLocalFullView({
        epoch,tick:BigInt(index+1),entities:[entity(1n,0,"player"),entity(BigInt(index+2),1,"npc")],
    }))));
}

test("supervised local fixture stdout stages four views and waits for clean process close",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const epoch=77n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    const batch=fourOriginalPipeViews(epoch);
    const child=spawn(process.execPath,["-e","const b=Buffer.from(process.argv[1],'base64');process.stdout.write(b.subarray(0,2));setImmediate(()=>process.stdout.end(b.subarray(2)));",batch.toString("base64")],{stdio:["ignore","pipe","pipe"]});
    try {
        const {report,captured}=await readFourFixturePipe(child,owner,epoch);
        assert.equal(child.exitCode,0);assert.equal(report.records,4);assert.equal(report.coalesced,3);
        assert.deepEqual(captured,batch);assert.equal(owner.stats().report.jobs.admitted,0);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        await owner.step().settled;assert.deepEqual(owner.read(5n),bytes[0]);
        assert.equal(owner.stats().report.jobs.current.reservedBytes,0);
    } finally {await owner.close();}
});

test("supervised local fixture rejects incomplete output, excess bytes, stderr and nonzero exit",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const epoch=77n,batch=fourOriginalPipeViews(epoch);
    const cases=[
        ["process.stdout.end(Buffer.from(process.argv[1],'base64').subarray(0,91));",/incomplete batch/],
        ["process.stdout.end(Buffer.from(process.argv[1],'base64').subarray(0,5));",/truncated/],
        ["process.stdout.end(Buffer.alloc(365));",/byte budget/],
        ["process.stderr.end('unexpected fixture diagnostic');",/stderr/],
        ["process.stdout.end(Buffer.from(process.argv[1],'base64'));process.exitCode=2;",/unsuccessful exit/],
    ] as const;
    for(const [program,pattern] of cases) {
        const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
        const child=spawn(process.execPath,["-e",program,batch.toString("base64")],{stdio:["ignore","pipe","pipe"]});
        try {
            await assert.rejects(readFourFixturePipe(child,owner,epoch),pattern);
            assert.ok(child.exitCode!==null||child.signalCode!==null);
            assert.equal(owner.stats().report.jobs.admitted,0);
        } finally {await owner.close();}
    }
});

test("supervised local fixture reports a missing owned binary without admission",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,77n);
    const empty=await mkdtemp(join(tmpdir(),"flare-pipe-empty-"));
    try {
        const child=spawn(join(empty,"missing-fixture"),[],{stdio:["ignore","pipe","pipe"]});
        await assert.rejects(readFourFixturePipe(child,owner,77n),/failed to start/);
        assert.equal(owner.mailboxStats().offered,0);
        assert.equal(owner.stats().report.jobs.admitted,0);
    } finally {await owner.close();await rm(empty,{recursive:true,force:true});}
});

test("supervised local fixture deadline terminates child even after complete stdout EOF",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const epoch=77n,owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,1n,epoch);
    const child=spawn(process.execPath,["-e","process.stdout.end(Buffer.from(process.argv[1],'base64'));setInterval(()=>{},1000);",fourOriginalPipeViews(epoch).toString("base64")],{stdio:["ignore","pipe","pipe"]});
    try {
        await assert.rejects(readFourFixturePipe(child,owner,epoch,1000),/timeout/);
        assert.ok(child.exitCode!==null||child.signalCode!==null);
        assert.equal(owner.stats().report.jobs.admitted,0);
    } finally {await owner.close();}
});

function sessionRecord(epoch:bigint,tick:bigint,id:bigint,kind:SyntheticEntity["kind"]="npc"):Buffer {
    return encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick,entities:[entity(1n,0,"player"),entity(id,1,kind)]}));
}
function binarySource(...chunks:Buffer[]):Readable {return Readable.from(chunks,{objectMode:false});}

test("local presentation session serializes readers and explicitly applies only the latest accepted batch",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    const connection=session.connect(1n,77n);
    const source=new PassThrough(),rejectedSource=binarySource(sessionRecord(77n,3n,4n));
    try {
        const task=connection.ingest(source);
        source.write(sessionRecord(77n,1n,2n));await nextTurn();
        assert.equal(session.stats().reading,true);assert.equal(session.stats().owner?.mailbox.pending,1);
        await assert.rejects(connection.ingest(rejectedSource),/reader active/);
        assert.equal(rejectedSource.destroyed,false);
        assert.throws(()=>connection.applyLatest(),/reader active/);assert.throws(()=>connection.step(),/reader active/);
        source.end(sessionRecord(77n,2n,3n,"vehicle"));
        assert.equal((await task).records,2);
        assert.equal(session.stats().owner?.report.jobs.admitted,0);
        await connection.ingest(binarySource(sessionRecord(77n,3n,4n,"vehicle")));
        assert.equal(session.stats().owner?.mailbox.coalesced,2);
        assert.deepEqual(connection.applyLatest(),{selected:1,omitted:0,retired:0});
        await connection.step().settled;
        assert.equal(connection.state(2n),undefined);assert.equal(connection.state(3n),undefined);
        assert.deepEqual(connection.read(4n),bytes[1]);
    } finally {source.destroy();rejectedSource.destroy();await session.disconnect();}
});

test("failed local presentation batch fences reads and resource application until a fresh epoch",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    let connection=session.connect(1n,5n);
    try {
        await connection.ingest(binarySource(sessionRecord(5n,8n,2n)));
        connection.applyLatest();await connection.step().settled;assert.deepEqual(connection.read(2n),bytes[0]);
        await assert.rejects(connection.ingest(binarySource(sessionRecord(5n,9n,3n),Buffer.from([1,2]))),/truncated/);
        assert.equal(session.stats().state,"faulted");assert.equal(session.stats().owner?.mailbox.pending,1);
        assert.throws(()=>connection.applyLatest(),/not connected/);assert.throws(()=>connection.read(2n),/not connected/);
        assert.throws(()=>session.connect(1n,6n),/drain/);
        await session.disconnect();assert.equal(session.stats().owner,null);
        assert.throws(()=>session.connect(1n,5n),/epoch/);
        assert.throws(()=>session.connect(1n,4n),/epoch/);
        connection=session.connect(1n,6n);
        await connection.ingest(binarySource(sessionRecord(6n,0n,4n)));
        connection.applyLatest();await connection.step().settled;
        assert.equal(connection.state(2n),undefined);assert.equal(connection.state(3n),undefined);
        assert.deepEqual(connection.read(4n),bytes[0]);
        assert.equal(session.stats().owner?.report.jobs.cacheHits,1);
    } finally {await session.disconnect();}
});

test("local presentation disconnect cancels a stalled reader and waits before reconnect",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    let connection=session.connect(1n,1n);
    const source=new PassThrough();
    try {
        const task=connection.ingest(source);
        const rejected=assert.rejects(task,/disconnected/);
        source.write(sessionRecord(1n,1n,2n));await nextTurn();
        const draining=connection.disconnect();assert.equal(connection.disconnect(),draining);assert.equal(session.disconnect(),draining);
        assert.equal(session.stats().state,"draining");assert.throws(()=>session.connect(1n,2n),/drain/);
        await rejected;await draining;
        assert.ok(source.destroyed);assert.deepEqual(session.stats(),{state:"disconnected",epoch:1n,reading:false,owner:null});
        connection=session.connect(1n,2n);
        await connection.ingest(binarySource(sessionRecord(2n,1n,3n)));
        connection.applyLatest();const step=connection.step();assert.equal(step.started,1);
        await session.disconnect();await step.settled;
        assert.equal(session.stats().owner,null);
        connection=session.connect(1n,3n);assert.equal(connection.state(3n),undefined);
    } finally {source.destroy();await session.disconnect();}
});

test("local presentation requires a nonempty valid batch and keeps epoch high-water after rejection",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    try {
        assert.throws(()=>session.connect(0n,1n),/identity/);assert.equal(session.stats().epoch,0n);
        let connection=session.connect(1n,1n);
        await assert.rejects(connection.ingest(binarySource()),/empty batch/);
        assert.equal(session.stats().state,"faulted");await session.disconnect();
        connection=session.connect(1n,2n);
        const cancel=new AbortController();cancel.abort(new Error("operator cancellation"));
        const source=binarySource(sessionRecord(2n,1n,2n));
        await assert.rejects(connection.ingest(source,{signal:cancel.signal}),/operator cancellation/);
        assert.equal(source.destroyed,false);source.destroy();assert.equal(session.stats().state,"faulted");
        await session.disconnect();assert.throws(()=>session.connect(1n,2n),/epoch/);
    } finally {await session.disconnect();}
});

test("obsolete presentation handle cannot ingest, schedule, read or disconnect a replacement epoch",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    const old=session.connect(1n,1n);
    assert.ok(Object.isFrozen(old));assert.equal(old.epoch,1n);
    await old.disconnect();
    const current=session.connect(1n,2n);
    const stale=binarySource(sessionRecord(1n,99n,3n));
    try {
        await current.ingest(binarySource(sessionRecord(2n,0n,2n,"vehicle")));
        const prior=session.stats();
        await assert.rejects(old.ingest(stale),/obsolete connection/);
        assert.equal(stale.destroyed,false);
        for(const call of [()=>old.applyLatest(),()=>old.step(),()=>old.read(2n),()=>old.state(2n),()=>old.rearmFailed(0n,[2n])])
            assert.throws(call,/obsolete connection/);
        await old.disconnect();assert.deepEqual(session.stats(),prior);
        current.applyLatest();await current.step().settled;assert.deepEqual(current.read(2n),bytes[1]);
    } finally {stale.destroy();await session.disconnect();}
});

test("local presentation lifecycle report retains drained aggregate outcomes without identities",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    const initial=session.lifecycleReport();
    try {
        let connection=session.connect(1n,1n);
        await connection.ingest(binarySource(sessionRecord(1n,1n,2n)));
        connection.applyLatest();await connection.step().settled;
        assert.equal(session.lifecycleReport().totals.physicalJobs,0); // current owner not rolled up yet
        await connection.disconnect();
        connection=session.connect(1n,2n);
        await connection.ingest(binarySource(sessionRecord(2n,1n,2n)));
        connection.applyLatest();await connection.step().settled;
        await connection.ingest(binarySource(sessionRecord(2n,2n,3n)));
        await connection.disconnect();
        connection=session.connect(1n,3n);
        await assert.rejects(connection.ingest(binarySource(sessionRecord(3n,1n,2n),Buffer.from([1]))),/truncated/);
        await connection.disconnect();
        const report=session.lifecycleReport();
        assert.deepEqual(report.totals,{connections:3,drained:3,readCompleted:3,readFailed:1,readFailedWhileDraining:0,
            acceptedRecords:3,acceptedBytes:273,discardedPending:2,physicalJobs:2,cacheHits:1,failedJobs:0,cancelledJobs:0,deliveredBytes:200});
        assert.equal(report.state,"disconnected");assert.equal(report.readTime.samples,4);assert.equal(report.drainTime.samples,3);
        assert.ok(Object.isFrozen(report)&&Object.isFrozen(report.totals));
        assert.equal(initial.totals.connections,0);assert.equal(initial.readTime.samples,0);
        const json=JSON.stringify(report);assert.ok(!json.includes("epoch")&&!json.includes("owner")&&!json.includes(cache)&&!json.includes("truncated"));
    } finally {await session.disconnect();}
});

test("local presentation lifecycle report counts draining read once and bounds timing samples",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    const source=new PassThrough();
    try {
        const first=session.connect(1n,1n);
        const task=first.ingest(source),rejected=assert.rejects(task,/disconnected/);
        source.write(sessionRecord(1n,1n,2n));await nextTurn();
        const drain=first.disconnect();assert.equal(first.disconnect(),drain);await rejected;await drain;
        assert.equal(session.lifecycleReport().totals.readFailedWhileDraining,1);
        for(let epoch=2n;epoch<=130n;epoch++) {
            const connection=session.connect(1n,epoch);
            await connection.ingest(binarySource(sessionRecord(epoch,0n,2n)));
            await connection.disconnect();
        }
        const report=session.lifecycleReport();
        assert.equal(report.totals.connections,130);assert.equal(report.totals.drained,130);
        assert.equal(report.totals.readCompleted,129);assert.equal(report.totals.acceptedBytes,129*91);
        assert.equal(report.totals.discardedPending,130);assert.equal(report.totals.physicalJobs,0);
        assert.equal(report.readTime.samples,128);assert.equal(report.drainTime.samples,128);
        await first.disconnect();assert.deepEqual(session.lifecycleReport(),report);
    } finally {source.destroy();await session.disconnect();}
});

test("local presentation policy is fixed across framed reconnect and bounds selection and starts",async t=>{
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const policy={backend:"framed" as const,maxSelected:2,maxStarts:1,maxResidentBytes:200,maxKnownCacheBytes:200};
    const session=new LocalEntityAssetSession(cache,catalog,sources,entityBindings,policy);
    policy.maxSelected=64;policy.maxStarts=16;policy.maxResidentBytes=800;policy.maxKnownCacheBytes=800;
    try {
        for(const epoch of [1n,2n]) {
            const connection=session.connect(1n,epoch);
            const record=encodeLocalFullViewRecord(encodeLocalFullView({epoch,tick:0n,entities:[entity(1n,0,"player"),entity(2n,1),entity(3n,2,"vehicle"),entity(4n,3,"object")]}));
            await connection.ingest(binarySource(record));
            assert.deepEqual(connection.applyLatest(),{selected:2,omitted:1,retired:0});
            const first=connection.step();assert.equal(first.started,1);await first.settled;
            const second=connection.step();assert.equal(second.started,1);await second.settled;
            assert.deepEqual(connection.read(2n),bytes[0]);assert.deepEqual(connection.read(3n),bytes[1]);
            assert.equal(connection.state(4n),undefined);
            const report=session.stats().owner!.report;
            assert.equal(report.jobs.backend,"framed");assert.equal(report.residency.residentBytes,200);
            assert.equal(report.jobs.cacheHits,epoch===1n?0:2);
            assert.equal(report.jobs.frames?.acceptedFrames,epoch===1n?2:0);
            await connection.disconnect();
        }
        assert.equal(session.lifecycleReport().totals.cacheHits,2);
    } finally {await session.disconnect();}
});

test("local presentation policy rejects invalid bounds and framed epoch overflow without acquiring owner",async t=>{
    const {cache,sources,catalog}=await jobSetup(t);
    for(const policy of [{maxSelected:0},{maxSelected:65},{maxStarts:17},{maxResidentBytes:0},{maxKnownCacheBytes:-1},{maxKnownCacheBytes:MAX_CATALOG_BYTES+1}])
        assert.throws(()=>new LocalEntityAssetSession(cache,catalog,sources,entityBindings,policy),/policy rejected/);
    const framed=new LocalEntityAssetSession(cache,catalog,sources,entityBindings,{backend:"framed",maxKnownCacheBytes:0});
    const direct=new LocalEntityAssetSession(cache,catalog,sources,entityBindings);
    try {
        assert.throws(()=>framed.connect(1n,0x1_0000_0000n),/framed epoch exhausted/);
        assert.equal(framed.stats().epoch,0n);
        const handle=framed.connect(1n,0xffff_ffffn);
        await handle.ingest(binarySource(sessionRecord(0xffff_ffffn,0n,2n)));
        handle.applyLatest();await handle.step().settled;
        assert.equal(handle.state(2n),"failed");assert.equal(framed.stats().owner?.report.jobs.cacheCapacityDenied,1);
        await handle.disconnect();
        assert.equal(direct.connect(1n,0x1_0000_0000n).epoch,0x1_0000_0000n);
    } finally {await framed.disconnect();await direct.disconnect();}
});

const nativeClientFixtureBin=process.env.FLARE_CLIENT_FIXTURE_BIN;
const requireNativeClientFixture=process.env.FLARE_REQUIRE_NATIVE_CLIENT==="1";
test("native client accepted full-view export drives verified local resource readiness",{
    skip:!nativeClientFixtureBin&&!requireNativeClientFixture,
},async t=>{
    assert.ok(nativeClientFixtureBin,"FLARE_CLIENT_FIXTURE_BIN is required in native client verification");
    // Explicit path to the repo's own freshly built fixture, fixed option, no shell or external input.
    const result=spawnSync(resolve(nativeClientFixtureBin),["--asset-view"],{timeout:10000,maxBuffer:MAX_LOCAL_FULL_VIEW_BYTES});
    assert.equal(result.status,0,result.error?.message??result.stderr?.toString("utf8"));
    assert.equal(result.stderr.length,0);
    assert.equal(result.stdout.length,87);
    const epoch=77n,own=2n,remote=4n;
    const view=decodeLocalFullView(result.stdout,epoch);
    assert.equal(view.tick,4n);
    assert.deepEqual(view.entities.map(e=>[e.id,e.kind,e.dimension]),[[own,"player",0],[remote,"player",0]]);
    assert.ok(view.entities[0].x>0&&view.entities[1].x>10);
    const {cache,sources,catalog,bytes}=await jobSetup(t);
    const owner=new LocalEntityAssets(cache,catalog,sources,entityBindings,own,epoch);
    try {
        const child=spawn(resolve(nativeClientFixtureBin),["--asset-view-stream"],{stdio:["ignore","pipe","pipe"]});
        const {report:pipeReport,captured}=await readFourFixturePipe(child,owner,epoch);
        assert.equal(pipeReport.records,4);assert.equal(pipeReport.coalesced,3);
        for(let index=0;index<4;index++) {
            const start=index*91;
            assert.equal(captured.readUInt32LE(start),87);
            assert.equal(decodeLocalFullView(captured.subarray(start+4,start+91),epoch).tick,BigInt(index+1));
        }
        assert.deepEqual(captured.subarray(3*91+4),result.stdout);
        assert.equal(owner.stats().report.jobs.admitted,0);
        assert.deepEqual(owner.applyLatest(),{selected:1,omitted:0,retired:0});
        const step=owner.step();assert.equal(step.started,1);await step.settled;
        assert.deepEqual(owner.read(remote),bytes[0]);
        assert.throws(()=>owner.read(own),/not selected/);
        const report=owner.stats().report;
        assert.equal(report.visibility.ready,1);
        assert.equal(report.jobs.admitted,1);
        assert.equal(report.jobs.current.reservedBytes,0);
    } finally {await owner.close();}
});
