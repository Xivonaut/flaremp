/** Trusted synthetic local presentation diagnostics; no remote service or native overlay. */
import type { LocalAssetVisibility } from "./asset-visibility.ts";
import { captureResourceReport,formatResourceReport } from "./asset-readout.ts";
import type { LocalVoiceRouter } from "./voice-routing.ts";

export function captureLocalClientReport(resources:LocalAssetVisibility,voice:LocalVoiceRouter) {
    return Object.freeze({schemaVersion:1 as const,scope:"local-synthetic" as const,
        resources:captureResourceReport(resources),voice:voice.diagnostics()});
}
export type LocalClientReport=ReturnType<typeof captureLocalClientReport>;

export function formatLocalClientReport(report:LocalClientReport):string {
    const v=report.voice,p=v.plans,f=v.fanout,b=v.batch;
    const ms=(value:number|null)=>value===null?"n/a":value.toFixed(3);
    return ["FLAREMP CLIENT DIAGNOSTICS — LOCAL SYNTHETIC FIXTURE",formatResourceReport(report.resources),
        `Voice (${v.policy}): revision ${v.revision}; ${v.participants} participants`,
        `Voice plan work: ${p.admitted}/${p.maxPerRevision} admitted; sender cap denied ${p.senderDenied}, revision cap denied ${p.revisionDenied}, identity denied ${p.identityDenied}`,
        `Voice logical fanout: ${f.accountedBytes}/${f.maxBytes} bytes; ${f.remainingBytes} remaining; ${f.admittedFrames} admitted, ${f.deniedFrames} budget denied`,
        b===null?"Voice batch: n/a (individual policy)":b.current===null?"Voice batch: no current batch":`Voice batch: ${b.current.requests} requests, ${b.current.recipientPairs} admitted recipient pairs, ${b.current.empty} empty results`,
        ...(b===null?[]:[`Voice lifetime batches: ${b.lifetime.batches}; ${b.lifetime.admitted} admitted, ${b.lifetime.budgetDenied} budget denied, ${b.lifetime.empty} empty; ${b.lifetime.accountedBytes} logical bytes`,
            `Local batch wall time (${b.processing.samples} samples): P50 ${ms(b.processing.p50Ms)} ms | P95 ${ms(b.processing.p95Ms)} ms | P99 ${ms(b.processing.p99Ms)} ms`]),
        "Voice metadata only; not measured audio/wire bandwidth, network latency, CPU/RSS or a native client overlay.",
    ].join("\n");
}

export function encodeLocalClientReport(report:LocalClientReport):string {return JSON.stringify(report);}
