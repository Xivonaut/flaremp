import assert from "node:assert/strict";
import { generateKeyPairSync, sign } from "node:crypto";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { spawnSync } from "node:child_process";
import { test, type TestContext } from "node:test";
import { createFixtureLock, stageVerifiedFixture, verifyFixture, encodeSignedFixtureLock, verifySignedFixture, stageSignedFixture } from "./bundle.ts";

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
