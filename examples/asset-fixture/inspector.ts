/** Original local readout demonstration; no external sources or server. */
import { createHash } from "node:crypto";
import { mkdir,mkdtemp,rm,writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { AssetCatalog,MAX_TRANSFER_BYTES } from "../../sdk/fixture/assets.ts";
import { LocalAssetVisibility } from "../../sdk/fixture/asset-visibility.ts";
import { captureResourceReport,encodeResourceReport,formatResourceReport } from "../../sdk/fixture/asset-readout.ts";
import assert from "node:assert/strict";

const args=process.argv.slice(2);
if(args.length>1||(args.length===1&&args[0]!=="--json")) throw new Error("usage: node examples/asset-fixture/inspector.ts [--json]");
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
        owner.setDesired(1,[{slot:1,id:"original",priority:255},{slot:2,id:"original",priority:1}]);
        await owner.step().settled;
        assert.deepEqual(owner.read(1),bytes);
        assert.deepEqual(owner.read(2),bytes);
        const report=captureResourceReport(owner);
        assert.equal(report.visibility.ready,2);
        assert.equal(report.jobs.localLoads,1);
        console.log(args[0]==="--json"?encodeResourceReport(report):formatResourceReport(report));
    } finally {await owner.close();}
} finally {await rm(root,{recursive:true,force:true});}
