/** Strict authoring-time planning of original fixed-operation data; not a script interpreter. */
import { encodeFixtureProgram,validateResourceId,validatePackageVersion,type FixtureProgram,type Operation } from "./index.ts";
import { planFixtureMetadata,MAX_FIXTURE_RESOURCES,type FixtureConfig,type FixtureManifest,type FixturePermission } from "./metadata.ts";

const PHASES=["start","tick","stop"] as const;
type FixturePhase=typeof PHASES[number];
export interface FixturePhaseWork {readonly operations:number;readonly outputs:number}
const required=(op:Operation):FixturePermission|undefined=>op.op==="read-count"?"world.read":op.op==="emit"?"events.publish":op.op==="ui"?"ui.publish":undefined;

function analyze(program:FixtureProgram,manifest:FixtureManifest) {
    const permissions=new Set<FixturePermission>();
    const phase=(name:FixturePhase):FixturePhaseWork=>{
        const operations=program[name];
        // The encoder has already validated the complete bounded operation data.
        let outputs=0;
        for(const op of operations) {
            const permission=required(op);
            if(permission) permissions.add(permission);
            if(op.op==="emit"||op.op==="ui") outputs++;
        }
        if(operations.length>program.fuel) throw new RangeError(`fixture program ${name} exceeds fuel`);
        if(outputs>manifest.budget.eventsPerTick) throw new RangeError(`fixture program ${name} exceeds output budget`);
        return Object.freeze({operations:operations.length,outputs});
    };
    const phases=Object.freeze({start:phase("start"),tick:phase("tick"),stop:phase("stop")});
    const requiredPermissions=[...permissions].sort();
    if(requiredPermissions.some(p=>!manifest.permissions.includes(p))) throw new RangeError("fixture program permission not declared");
    return Object.freeze({fuel:program.fuel,phases,requiredPermissions:Object.freeze(requiredPermissions),
        instructionCount:PHASES.reduce((sum,p)=>sum+phases[p].operations,0),registerBytes:128,
        declaredMemoryBytes:manifest.budget.memoryKiB*1024,nativeResidentCheck:"required" as const});
}

/** The authoring guard deliberately rejects deterministic phase quota faults; runtime tests may still author raw fault fixtures. */
export function planFixturePrograms(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[]) {
    const metadata=planFixtureMetadata(config,manifests);
    if(!Array.isArray(programs)||programs.length!==metadata.ordered.length||programs.length>MAX_FIXTURE_RESOURCES) throw new RangeError("fixture program set rejected");
    const byId=new Map(manifests.map(m=>[m.id,m]));
    const candidates=new Map<string,Readonly<{programText:string;analysis:ReturnType<typeof analyze>}>>();
    for(const program of programs) {
        if(!program) throw new RangeError("fixture program rejected");
        validateResourceId(program.id);validatePackageVersion(program.version);
        if(candidates.has(program.id)) throw new RangeError("duplicate fixture program");
        const manifest=byId.get(program.id);
        if(!manifest||program.version!==manifest.version) throw new RangeError("fixture program pin mismatch");
        const programText=encodeFixtureProgram(program),analysis=analyze(program,manifest);
        candidates.set(program.id,Object.freeze({programText,analysis}));
    }
    const total={start:{operations:0,outputs:0},tick:{operations:0,outputs:0},stop:{operations:0,outputs:0}};
    const ordered=metadata.ordered.map(entry=>{
        const candidate=candidates.get(entry.id);
        if(!candidate) throw new RangeError("fixture program missing");
        for(const phase of PHASES) {
            total[phase].operations+=candidate.analysis.phases[phase].operations;
            total[phase].outputs+=candidate.analysis.phases[phase].outputs;
        }
        return Object.freeze({...entry,...candidate});
    });
    return Object.freeze({configText:metadata.configText,totalBudget:metadata.totalBudget,ordered:Object.freeze(ordered),
        phaseTotals:Object.freeze({start:Object.freeze(total.start),tick:Object.freeze(total.tick),stop:Object.freeze(total.stop)})});
}
