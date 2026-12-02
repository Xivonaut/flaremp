// Shared saved-evidence rules. No readiness or public access is inferred.
function observedFoundationGate(data){
  const g=data.foundationGate;
  if(!g||g.milestone!=='M01'||g.sourceCommit!=='063b241e9c192d16085a0358258b612e9b2e6a75'||g.mergeCommit!=='fca7b59e1706a9db755f20c48812a6aea6a28acb'||g.pr!==1||g.merged!==true||!Array.isArray(g.runs)||g.runs.length!==2)return null;
  const names=['flare-sim','flare-server-local','flare-client-fixture'].flatMap(x=>['linux','windows'].map(os=>x+'-'+os+'-x86_64'));
  if(!g.runs.every((r,i)=>r?.kind===['pull_request','push'][i]&&r.runId===['46542814281','46542807800'][i]&&Array.isArray(r.jobs)&&r.jobs.length===4&&new Set(r.jobs.map(j=>j?.id)).size===4&&new Set(r.jobs.map(j=>j?.suite+'/'+j?.os)).size===4&&r.jobs.every(j=>j?.status==='completed'&&j.conclusion==='success'&&['native','node'].includes(j.suite)&&['linux','windows'].includes(j.os)&&/^\d+$/.test(j.id)&&j.stepsReturned>0)&&Array.isArray(r.artifacts)&&r.artifacts.length===6&&new Set(r.artifacts.map(a=>a?.id)).size===6&&new Set(r.artifacts.map(a=>a?.name)).size===6&&r.artifacts.every(a=>a&&names.includes(a.name)&&a.expired===false&&/^\d+$/.test(a.id)&&Number.isSafeInteger(a.bytes)&&a.bytes>0&&/^sha256:[a-f0-9]{64}$/.test(a.digest))))return null;
  return g;
}

function validCoreObservation(observation) {
  return observation && /^[a-f0-9]{40}$/.test(observation.sourceCommit) &&
    /^[a-f0-9]{40}$/.test(observation.roadmapBlob) &&
    /^\d+$/.test(observation.runId) && Number.isFinite(Date.parse(observation.observedAt));
}

function showcaseStatusText(data, language='en'){
  if(!/^[a-f0-9]{40}$/.test(data?.coreCommit||'')||!Array.isArray(data?.milestones)||!Number.isFinite(Date.parse(data.updated)))return;
  const observation = data.latestCoreObservation;
  const observedAt = validCoreObservation(observation) &&
    Date.parse(observation.observedAt) >= Date.parse(data.updated) ? observation.observedAt : data.updated;
  const observed=new Date(observedAt).toISOString().slice(0,10);
  const foundation=observedFoundationGate(data)&&data.milestones.some(x=>x.id==='M01'&&x.status==='verified');
  if(language==='de')return 'Öffentliche Entwicklung · '+(foundation?'Grundlage verifiziert · ':'')+'Status beobachtet am '+observed+' · keine Veröffentlichung verfügbar.';
  return 'Public development · '+(foundation?'foundation verified · ':'')+'status observed '+observed+' · release not available.';
}
