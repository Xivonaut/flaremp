/** Local semantic review of two independently validated original fixture sets. */
import {type FixtureProgram} from "./index.ts";
import {type FixtureBudget,type FixtureConfig,type FixtureManifest} from "./metadata.ts";
import {planFixturePrograms} from "./program-plan.ts";

export interface FixtureReviewInput {
    readonly config:FixtureConfig;
    readonly manifests:readonly FixtureManifest[];
    readonly programs:readonly FixtureProgram[];
}
const budget=(b:FixtureBudget)=>Object.freeze({cpuUsPerTick:b.cpuUsPerTick,memoryKiB:b.memoryKiB,eventsPerTick:b.eventsPerTick});
const sorted=(values:readonly string[])=>Object.freeze([...values].sort());
function difference(before:readonly string[],after:readonly string[]) {
    return Object.freeze({added:sorted(after.filter(v=>!before.includes(v))),removed:sorted(before.filter(v=>!after.includes(v)))});
}
function describe(input:FixtureReviewInput) {
    const {config,manifests,programs}=input,plan=planFixturePrograms(config,manifests,programs);
    const pins=new Map([config.gamemode,...config.resources].map(s=>[s.id,s]));
    const byId=new Map(manifests.map(m=>[m.id,m]));
    const packages=new Map(plan.ordered.map(entry=>{
        const m=byId.get(entry.id)!,pin=pins.get(entry.id)!;
        const summary=Object.freeze({version:entry.version,kind:m.kind,budget:budget(m.budget),
            dependencies:sorted(m.dependencies.map(d=>`${d.id}@${d.version}`)),permissions:sorted(m.permissions),grants:sorted(pin.grants),analysis:entry.analysis});
        return [entry.id,{summary,manifestText:entry.manifestText,programText:entry.programText}] as const;
    }));
    return {packages,plan,configText:plan.configText,summary:Object.freeze({name:config.name,maxPlayers:config.maxPlayers,
        gamemode:config.gamemode.id,budget:budget(config.budget),totalBudget:plan.totalBudget,phaseTotals:plan.phaseTotals})};
}

/** Internal capture for the local lock evidence helper; no raw plan is accepted for staging. */
export function captureFixtureChangeReview(before:FixtureReviewInput,after:FixtureReviewInput) {
    const old=describe(before),next=describe(after);
    // Each independently validated selection has at most 64 entries.
    const ids=[...new Set([...old.packages.keys(),...next.packages.keys()])].sort();
    const packages=ids.map(id=>{
        const a=old.packages.get(id),b=next.packages.get(id);
        const manifestChanged=a?.manifestText!==b?.manifestText,programChanged=a?.programText!==b?.programText;
        const dependencies=difference(a?.summary.dependencies??[],b?.summary.dependencies??[]);
        const permissions=difference(a?.summary.permissions??[],b?.summary.permissions??[]);
        const grants=difference(a?.summary.grants??[],b?.summary.grants??[]);
        const status=!a?"added":!b?"removed":manifestChanged||programChanged||grants.added.length||grants.removed.length?"changed":"unchanged";
        return Object.freeze({id,status,before:a?.summary??null,after:b?.summary??null,manifestChanged,programChanged,dependencies,permissions,grants});
    });
    const report=Object.freeze({format:1 as const,configChanged:old.configText!==next.configText,before:old.summary,after:next.summary,packages:Object.freeze(packages)});
    return Object.freeze({report,beforePlan:old.plan,afterPlan:next.plan});
}

/** Review only: no approval, signature validation, staging, activation or runtime measurement. */
export function reviewFixtureChanges(before:FixtureReviewInput,after:FixtureReviewInput) {
    return captureFixtureChangeReview(before,after).report;
}
