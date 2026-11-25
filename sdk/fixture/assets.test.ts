import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { mkdtemp, mkdir, readFile, readdir, rm, symlink, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test, type TestContext } from "node:test";
import { AssetCatalog, AssetReceiver, LocalAssetCache, VerifiedAsset, loadLocalAsset, CHUNK_BYTES, MAX_ASSET_BYTES, MAX_ASSETS, MAX_CATALOG_BYTES, MAX_TRANSFERS } from "./assets.ts";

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
