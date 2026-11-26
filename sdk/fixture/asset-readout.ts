/** Local synthetic resource inspector readout, not a remote endpoint or native overlay. */
import type { LocalAssetVisibility } from "./asset-visibility.ts";
import type { TimingSummary } from "./asset-metrics.ts";

export const RESOURCE_REPORT_VERSION=1 as const;
export function captureResourceReport(owner:LocalAssetVisibility) {
    const {scene,...visibility}=owner.stats();
    // One synchronous observation on the local JS owner; no await, identity or history.
    return Object.freeze({
        schemaVersion:RESOURCE_REPORT_VERSION,
        scope:"local-synthetic" as const,
        visibility:Object.freeze(visibility),
        residency:Object.freeze(scene),
        jobs:owner.diagnostics(),
    });
}
export type ResourceReport=ReturnType<typeof captureResourceReport>;

function timing(label:string,s:TimingSummary):string {
    const value=(ms:number|null)=>ms===null?"n/a":ms.toFixed(3);
    return `${label} (${s.samples} samples): P50 ${value(s.p50Ms)} ms | P95 ${value(s.p95Ms)} ms | P99 ${value(s.p99Ms)} ms | max ${value(s.maxMs)} ms`;
}

/** Fixed local terminal readout; only synthetic aggregate metrics, explicitly labelled units. */
export function formatResourceReport(report:ResourceReport):string {
    const {visibility:v,residency:r,jobs:j}=report;
    const f=j.frames;
    return [
        "FLAREMP RESOURCE INSPECTOR — LOCAL SYNTHETIC FIXTURE",
        `View revision ${v.revision}: desired ${v.desired}, waiting ${v.waiting}, pending ${v.pending}, ready ${v.ready}, failed ${v.failed}`,
        `Failed memberships: ${v.retryEligible} eligible for explicit re-arm; ${v.rearmedSlots} re-armed in this local owner`,
        `Residency: ${r.resident} slots, ${r.uniqueContents} unique contents; ${r.residentBytes} logical resident bytes / ${r.reservedBytes} reserved bytes`,
        `Physical jobs (${j.backend}): active ${j.current.active}, queued ${j.current.queued}, ${j.current.reservedBytes} reserved bytes; peak ${j.peakJobs} jobs / ${j.peakReservedBytes} bytes`,
        `Outcomes: admitted ${j.admitted}, local loads ${j.localLoads}, cache hits ${j.cacheHits}, failed ${j.failed} (cache capacity denied ${j.cacheCapacityDenied}), cancelled queued ${j.cancelledQueued}, cancelled active ${j.cancelledActive}, backpressure ${j.backpressure}`,
        `Delivered physical payload: ${j.deliveredBytes} bytes`,
        timing("Queue wait",j.queueWait),timing("Active service",j.service),
        f===null?"Local encoded frames: n/a (direct backend)":`Local encoded frames: ${f.acceptedFrames} accepted, ${f.duplicateFrames} duplicates, ${f.encodedBytes} encoded bytes`,
        `Lifecycle: ${r.closed?"closed":"open"}; queue ${j.current.closed?"closed":"open"}`,
        "Local wall-clock timing and logical bytes only; no CPU/RSS, wire bandwidth or native rendering measurement.",
    ].join("\n");
}

/** Versioned JSON for owned local tools; neither an event stream nor an externally callable service. */
export function encodeResourceReport(report:ResourceReport):string {
    return JSON.stringify(report);
}
