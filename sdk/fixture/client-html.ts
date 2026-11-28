/** Self-contained, script-free local synthetic diagnostic display. No game/native UI integration. */
import type { LocalClientReport } from "./client-readout.ts";
import type { TimingSummary } from "./asset-metrics.ts";

export const MAX_LOCAL_CLIENT_HTML_BYTES=24*1024;
const htmlEntities:Record<string,string>={"&":"&amp;","<":"&lt;",">":"&gt;",'"':"&quot;","'":"&#39;"};
const escape=(value:string|number)=>String(value).replace(/[&<>"']/g,c=>htmlEntities[c]);
const count=(value:number)=>Number.isSafeInteger(value)&&value>=0?String(value):"n/a";
const ms=(value:number|null)=>typeof value==="number"&&Number.isFinite(value)&&value>=0?value.toFixed(3):"n/a";
const item=(label:string,value:string|number)=>`<div><dt>${escape(label)}</dt><dd>${escape(value)}</dd></div>`;
function meter(label:string,value:number,max:number):string {
    if(!Number.isSafeInteger(value)||!Number.isSafeInteger(max)||value<0||max<1||value>max) return `<p>${escape(label)}: n/a</p>`;
    return `<div class="gauge"><label>${escape(label)} <meter min="0" max="${max}" value="${value}">${value} / ${max}</meter></label><strong>${value} / ${max}</strong></div>`;
}
function timing(label:string,s:TimingSummary|null):string {
    return `<tr><th scope="row">${escape(label)}</th><td>${s?count(s.samples):"n/a"}</td><td>${ms(s?.p50Ms??null)}</td><td>${ms(s?.p95Ms??null)}</td><td>${ms(s?.p99Ms??null)}</td><td>${ms(s?.maxMs??null)}</td></tr>`;
}
const css=`
:root{color-scheme:dark;--bg:#10121c;--panel:#191e2c;--text:#f3f5fa;--muted:#bdc9da;--line:#3a4456;--accent:#64e1d7;--amber:#ffd19a;font:16px/1.5 system-ui,sans-serif}
*{box-sizing:border-box}body{margin:0;background:var(--bg);color:var(--text)}main{max-width:75rem;margin:auto;padding:clamp(1rem,4vw,3rem)}
header{border-bottom:1px solid var(--line);padding-bottom:1.5rem;margin-bottom:1.5rem}.eyebrow{color:var(--accent);font-size:.8rem;letter-spacing:.12em;text-transform:uppercase;font-weight:700}
h1{font-size:clamp(1.75rem,5vw,3rem);line-height:1.1;margin:.25rem 0}h2{font-size:1.2rem;margin:0 0 1rem}p{margin:.5rem 0}.notice{color:var(--amber)}.muted{color:var(--muted)}
.grid{display:grid;grid-template-columns:repeat(auto-fit,minmax(min(100%,23rem),1fr));gap:1rem}.panel{border:1px solid var(--line);border-radius:1rem;background:var(--panel);padding:1.25rem;min-width:0}
.lead{font-size:2rem;font-weight:700;font-variant-numeric:tabular-nums;overflow-wrap:anywhere}.gauge{margin:.75rem 0}.gauge label{display:block;color:var(--muted)}meter{display:block;width:100%;height:1rem;accent-color:var(--accent);margin:.4rem 0}meter::-webkit-meter-optimum-value{background:var(--accent)}meter::-moz-meter-bar{background:var(--accent)}
dl{margin:1rem 0 0;display:grid;grid-template-columns:repeat(2,minmax(0,1fr));gap:.75rem}dt{color:var(--muted);font-size:.83rem}dd{margin:0;font-variant-numeric:tabular-nums;font-weight:650;overflow-wrap:anywhere}
.wide{grid-column:1/-1}.table-wrap{overflow-x:auto}table{width:100%;border-collapse:collapse;font-variant-numeric:tabular-nums}caption{text-align:left;color:var(--muted);padding-bottom:.75rem}th,td{padding:.6rem;text-align:right;border-bottom:1px solid var(--line);white-space:nowrap}th:first-child{text-align:left}thead th{color:var(--muted);font-size:.85rem}footer{color:var(--muted);margin-top:1.5rem;font-size:.85rem}
@media(max-width:24rem){dl{grid-template-columns:1fr}.panel{padding:1rem}}@media(prefers-reduced-motion:reduce){*,*::before,*::after{animation:none!important;transition:none!important;scroll-behavior:auto!important}}
`;

/** Only trusted typed reports produced by captureLocalClientReport; no importer or execution path. */
export function renderLocalClientHtml(report:LocalClientReport):string {
    if(report.schemaVersion!==1||report.scope!=="local-synthetic"||report.resources.schemaVersion!==1||report.voice.schemaVersion!==1) throw new Error("local client report schema rejected");
    const {visibility:r,residency:s,jobs:j}=report.resources,v=report.voice,p=v.plans,f=v.fanout,b=v.batch;
    const html=`<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'"><meta name="robots" content="noindex,nofollow"><title>FLAREMP · Local client diagnostics</title><style>${css}</style></head>
<body><main><header><div class="eyebrow">FLAREMP / developer tools</div><h1>Client diagnostics</h1><p class="notice">Local synthetic fixture · read-only snapshot · not connected to a game or server</p><p class="muted">Independent resource and voice revisions; not a synchronized simulation tick.</p></header>
<div class="grid"><section class="panel" aria-labelledby="resources"><h2 id="resources">Resource streaming</h2><div class="lead">${count(r.ready)} ready slots</div>${meter("Ready / desired slots",r.ready,r.desired)}<dl>${item("View revision",count(r.revision))}${item("Lifecycle",s.closed?"closed":"open")}${item("Waiting",count(r.waiting))}${item("Pending",count(r.pending))}${item("Failed",count(r.failed))}${item("Unique contents",count(s.uniqueContents))}${item("Logical resident bytes",count(s.residentBytes))}${item("Logical reserved bytes",count(s.reservedBytes))}</dl></section>
<section class="panel" aria-labelledby="jobs"><h2 id="jobs">Asset work &amp; cache</h2><div class="lead">${count(j.deliveredBytes)} payload bytes</div><p class="muted">Local physical jobs · ${escape(j.backend)}</p><dl>${item("Active jobs",count(j.current.active))}${item("Queued jobs",count(j.current.queued))}${item("Verified cache hits",count(j.cacheHits))}${item("Local loads",count(j.localLoads))}${item("Failed jobs",count(j.failed))}${item("Cache capacity denials",count(j.cacheCapacityDenied))}${item("Backpressure",count(j.backpressure))}${item("Encoded local frame bytes",j.frames?count(j.frames.encodedBytes):"n/a")}</dl></section>
<section class="panel" aria-labelledby="voice"><h2 id="voice">Voice routing</h2><div class="lead">${count(v.participants)} participants</div>${meter("Logical fanout bytes",f.accountedBytes,f.maxBytes)}<p class="muted">${escape(v.policy)} · revision ${escape(v.revision)}</p><dl>${item("Logical remaining bytes",count(f.remainingBytes))}${item("Frames admitted",count(f.admittedFrames))}${item("Byte-budget refusals",count(f.deniedFrames))}${item("Plan work admitted",`${count(p.admitted)} / ${count(p.maxPerRevision)}`)}${item("Sender cap refusals",count(p.senderDenied))}${item("Revision cap refusals",count(p.revisionDenied))}${item("Identity refusals",count(p.identityDenied))}${item("Current recipient pairs",b?.current?count(b.current.recipientPairs):"n/a")}</dl></section>
<section class="panel" aria-labelledby="batch"><h2 id="batch">Voice lifetime summary</h2>${b?`<div class="lead">${count(b.lifetime.batches)} completed batches</div><dl>${item("Requests",count(b.lifetime.requests))}${item("Admitted",count(b.lifetime.admitted))}${item("Byte-budget refusals",count(b.lifetime.budgetDenied))}${item("Empty results",count(b.lifetime.empty))}${item("Recipient pairs",count(b.lifetime.recipientPairs))}${item("Logical accounted bytes",count(b.lifetime.accountedBytes))}</dl>`:"<p>Not available in individual admission mode.</p>"}</section>
<section class="panel wide" aria-labelledby="timings"><h2 id="timings">Local processing time</h2><div class="table-wrap" role="region" aria-label="Local wall time table" tabindex="0"><table><caption>Wall-clock milliseconds · bounded sample windows · n/a means no sample</caption><thead><tr><th scope="col">Stage</th><th scope="col">Samples</th><th scope="col">P50</th><th scope="col">P95</th><th scope="col">P99</th><th scope="col">Max</th></tr></thead><tbody>${timing("Asset queue",j.queueWait)}${timing("Asset service",j.service)}${timing("Voice batch",b?.processing??null)}</tbody></table></div></section></div>
<footer>Logical bytes and local wall-clock timings only. No measured network latency, audio throughput, real wire bandwidth, CPU/RSS, server tick time or native rendering FPS. Original synthetic data. Report schema 1.</footer></main></body></html>`;
    if(Buffer.byteLength(html,"utf8")>MAX_LOCAL_CLIENT_HTML_BYTES) throw new Error("local client HTML exceeds bound");
    return html;
}
