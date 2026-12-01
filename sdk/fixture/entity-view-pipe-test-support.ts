/** Test-only supervisor for one explicitly spawned, owned original fixture child. */
import type { ChildProcessByStdio } from "node:child_process";
import { Readable } from "node:stream";
import type { LocalEntityAssets } from "./entity-assets.ts";
import { readLocalFullViewStream } from "./entity-view-stream.ts";

const RECORDS=4;
const BYTES=4*91;

/** No command selection, shell, stdin, network, background process or resource application. */
export async function readFourFixturePipe(child:ChildProcessByStdio<null,Readable,Readable>,
    owner:LocalEntityAssets,epoch:bigint,timeoutMs=10_000) {
    const controller=new AbortController();
    const abort=(reason:unknown)=>{if(!controller.signal.aborted) controller.abort(reason);};
    let closed=false;
    const completion=new Promise<void>(resolve=>{
        child.once("close",(code,signal)=>{
            closed=true;
            if(code!==0||signal!==null) abort(new Error("local fixture child unsuccessful exit"));
            resolve();
        });
    });
    child.on("error",()=>abort(new Error("local fixture child failed to start or stop")));
    child.stderr.on("error",()=>abort(new Error("local fixture stderr failed")));
    // Drain but never retain or expose diagnostics; binary fixture must be silent on stderr.
    child.stderr.on("data",()=>abort(new Error("local fixture stderr must be empty")));
    const timer=setTimeout(()=>abort(new Error("local fixture pipe timeout")),timeoutMs);
    const stopped=new Promise<never>((_,reject)=>controller.signal.addEventListener("abort",()=>{
        if(!closed) child.kill("SIGKILL");
        child.stdout.destroy();child.stderr.destroy();
        reject(controller.signal.reason);
    },{once:true}));
    const captured=Buffer.alloc(BYTES);
    let offset=0;
    const source=Readable.from((async function*(){
        for await(const chunk of child.stdout) {
            if(!(chunk instanceof Uint8Array)||offset+chunk.byteLength>BYTES)
                throw new Error("local fixture pipe byte budget exceeded");
            captured.set(chunk,offset);offset+=chunk.byteLength;
            yield chunk;
        }
    })(),{objectMode:false});
    const ingestion=readLocalFullViewStream(source,owner,epoch,{maxRecords:RECORDS,maxBytes:BYTES,timeoutMs,signal:controller.signal});
    try {
        const [report]=await Promise.race([Promise.all([ingestion,completion]),stopped]);
        controller.signal.throwIfAborted();
        if(report.records!==RECORDS||offset!==BYTES) throw new Error("local fixture pipe incomplete batch");
        return {report,captured};
    } catch(error) {
        abort(error);
        // Wait for reader cleanup; the owned stdout has already been destroyed.
        await ingestion.catch(()=>{});
        // Bound shutdown wait even if a broken local OS/child never reports close.
        let grace:ReturnType<typeof setTimeout>|undefined;
        try {await Promise.race([completion,new Promise<void>(resolve=>{grace=setTimeout(resolve,1_000);})]);}
        finally {clearTimeout(grace);}
        if(!closed) {child.unref();throw new Error("local fixture child did not close after termination");}
        throw controller.signal.reason;
    } finally {clearTimeout(timer);source.destroy();child.stdout.destroy();child.stderr.destroy();}
}
