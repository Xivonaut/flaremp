/** Original data-only local voice recipient model. No audio, network or game integration. */
import { AssetTimingWindow as LocalTimingWindow, saturatingAdd } from "./asset-metrics.ts";
export const MAX_VOICE_PARTICIPANTS=128;
export const MAX_VOICE_RECIPIENTS=32;
export const MAX_VOICE_BLOCKED_SENDERS=16;
export const MAX_VOICE_PLANS_PER_SENDER=8;
export const MAX_VOICE_PLANS_PER_REVISION=1024;
export const MAX_VOICE_FRAME_BYTES=1200;
export const MAX_VOICE_FANOUT_BYTES_PER_REVISION=256*1024;
const MAX_U64=(1n<<64n)-1n;
const MAX_U32=0xffff_ffff;
const WORLD_LIMIT=20_000;
export interface VoiceIdentity {readonly id:bigint;readonly generation:bigint}
export interface VoiceParticipant extends VoiceIdentity {
    readonly dimension:number;readonly x:number;readonly y:number;readonly z:number;
    readonly canSpeak:boolean;readonly canListen:boolean;
    readonly radioChannel?:number;
    readonly phonePeer?:VoiceIdentity;
    /** Trusted recipient-side policy for exact current synthetic sender generations. */
    readonly blockedSenders?:readonly VoiceIdentity[];
}
export type VoiceMode="proximity"|"radio"|"phone";
export type VoiceAdmissionPolicy="individual"|"fair-batch";
export interface LocalVoiceFrameRequest {
    readonly sender:VoiceIdentity;readonly mode:VoiceMode;readonly encodedBytes:number;
}
export interface LocalVoiceFrameResult {
    readonly recipients:readonly VoiceIdentity[];readonly accountedBytes:number;
    readonly outcome:"admitted"|"empty"|"budget"|"consumed";
}
export interface LocalVoiceBatchResult extends LocalVoiceFrameResult {readonly sender:VoiceIdentity}
interface VoiceBatchCounts {
    readonly requests:number;readonly admitted:number;readonly budgetDenied:number;readonly empty:number;
    readonly recipientPairs:number;readonly accountedBytes:number;
}
const emptyBatchCounts=():VoiceBatchCounts=>({requests:0,admitted:0,budgetDenied:0,empty:0,recipientPairs:0,accountedBytes:0});
export interface LocalVoiceRecipientPlan {
    readonly recipientCount:number;
    /** One local consume attempt; caller-owned, never stored by the router. */
    consume():readonly VoiceIdentity[];
}
export interface LocalVoiceFramePlan {
    consume():Readonly<LocalVoiceFrameResult>;
}
const u64=(value:unknown):value is bigint=>typeof value==="bigint"&&value>0n&&value<=MAX_U64;
const u32=(value:unknown):value is number=>typeof value==="number"&&Number.isInteger(value)&&value>=0&&value<=MAX_U32;
const identity=(value:VoiceIdentity|undefined):value is VoiceIdentity=>!!value&&u64(value.id)&&u64(value.generation);
const equal=(a:VoiceIdentity|undefined,b:VoiceIdentity):boolean=>!!a&&a.id===b.id&&a.generation===b.generation;
const order=(a:VoiceIdentity,b:VoiceIdentity)=>a.id<b.id?-1:a.id>b.id?1:0;
const validMode=(mode:unknown):mode is VoiceMode=>mode==="proximity"||mode==="radio"||mode==="phone";
const validFrameSize=(size:unknown):size is number=>typeof size==="number"&&Number.isInteger(size)&&size>=1&&size<=MAX_VOICE_FRAME_BYTES;

/** Trusted server-side fixture owner; complete snapshots are validated before atomic replacement. */
export class LocalVoiceRouter {
    #revision=0n;
    #participants=new Map<bigint,VoiceParticipant>();
    #radiusSquared:number;
    #maxRecipients:number;
    #maxPlansPerSender:number;
    #maxPlansPerRevision:number;
    #planCounts=new Map<bigint,number>();
    #budget={admitted:0,senderDenied:0,revisionDenied:0,identityDenied:0};
    #maxFanoutBytes:number;
    #frameBudget={accountedBytes:0,admittedFrames:0,deniedFrames:0};
    #admissionPolicy:VoiceAdmissionPolicy;
    #batchUsed=false;
    #lastBatchStart:bigint|undefined;
    #lastBatch:VoiceBatchCounts|null=null;
    #batchTotals={...emptyBatchCounts(),batches:0};
    #batchTiming=new LocalTimingWindow();
    constructor(radius=30,maxRecipients=MAX_VOICE_RECIPIENTS,maxPlansPerSender=MAX_VOICE_PLANS_PER_SENDER,maxPlansPerRevision=MAX_VOICE_PLANS_PER_REVISION,maxFanoutBytes=MAX_VOICE_FANOUT_BYTES_PER_REVISION,admissionPolicy:VoiceAdmissionPolicy="individual") {
        if(!Number.isFinite(radius)||radius<1||radius>100||!Number.isInteger(maxRecipients)||maxRecipients<1||maxRecipients>MAX_VOICE_RECIPIENTS)
            throw new Error("local voice policy rejected");
        if(!Number.isInteger(maxPlansPerSender)||maxPlansPerSender<1||maxPlansPerSender>MAX_VOICE_PLANS_PER_SENDER||
            !Number.isInteger(maxPlansPerRevision)||maxPlansPerRevision<1||maxPlansPerRevision>MAX_VOICE_PLANS_PER_REVISION)
            throw new Error("local voice plan budget rejected");
        if(!Number.isInteger(maxFanoutBytes)||maxFanoutBytes<1||maxFanoutBytes>MAX_VOICE_FANOUT_BYTES_PER_REVISION)
            throw new Error("local voice frame budget rejected");
        if(admissionPolicy!=="individual"&&admissionPolicy!=="fair-batch") throw new Error("local voice admission policy rejected");
        this.#radiusSquared=radius*radius;this.#maxRecipients=maxRecipients;
        this.#maxPlansPerSender=maxPlansPerSender;this.#maxPlansPerRevision=maxPlansPerRevision;
        this.#maxFanoutBytes=maxFanoutBytes;
        this.#admissionPolicy=admissionPolicy;
    }
    replace(revision:bigint,participants:readonly VoiceParticipant[]):void {
        if(!u64(revision)||revision<=this.#revision||!Array.isArray(participants)||participants.length>MAX_VOICE_PARTICIPANTS)
            throw new Error("local voice snapshot rejected");
        const next=new Map<bigint,VoiceParticipant>();
        for(const p of participants) {
            if(!identity(p)||next.has(p.id)||!u32(p.dimension)||![p.x,p.y,p.z].every(v=>typeof v==="number"&&Number.isFinite(v)&&Math.abs(v)<=WORLD_LIMIT)||
                typeof p.canSpeak!=="boolean"||typeof p.canListen!=="boolean"||
                (p.radioChannel!==undefined&&(!u32(p.radioChannel)||p.radioChannel===0||p.radioChannel>4096))||
                (p.phonePeer!==undefined&&(!identity(p.phonePeer)||p.phonePeer.id===p.id))) throw new Error("local voice participant rejected");
            const blocked:VoiceIdentity[]=[];
            const blockedIds=new Set<bigint>();
            if(p.blockedSenders!==undefined) {
                if(!Array.isArray(p.blockedSenders)||p.blockedSenders.length>MAX_VOICE_BLOCKED_SENDERS) throw new Error("local voice block policy rejected");
                for(const b of p.blockedSenders) {
                    if(!identity(b)||b.id===p.id||blockedIds.has(b.id)) throw new Error("local voice block policy rejected");
                    blockedIds.add(b.id);blocked.push(Object.freeze({id:b.id,generation:b.generation}));
                }
            }
            next.set(p.id,Object.freeze({id:p.id,generation:p.generation,dimension:p.dimension,x:p.x,y:p.y,z:p.z,
                canSpeak:p.canSpeak,canListen:p.canListen,radioChannel:p.radioChannel,
                phonePeer:p.phonePeer?Object.freeze({id:p.phonePeer.id,generation:p.phonePeer.generation}):undefined,
                blockedSenders:Object.freeze(blocked)}));
        }
        this.#participants=next;this.#revision=revision;
        this.#planCounts.clear();this.#budget={admitted:0,senderDenied:0,revisionDenied:0,identityDenied:0};
        this.#frameBudget={accountedBytes:0,admittedFrames:0,deniedFrames:0};
        this.#batchUsed=false;
        this.#lastBatch=null;
    }
    /** Request contains no client-selected recipient, position, membership or privilege. */
    route(sender:VoiceIdentity,mode:VoiceMode):readonly VoiceIdentity[] {
        if(!identity(sender)||!validMode(mode)) throw new Error("local voice request rejected");
        const actor=this.#participants.get(sender.id);
        if(!actor||!equal(actor,sender)||!actor.canSpeak) return Object.freeze([]);
        const eligible:{participant:VoiceParticipant;distance:number}[]=[];
        for(const p of this.#participants.values()) {
            if(p.id===actor.id||!p.canListen||p.blockedSenders?.some(b=>equal(b,actor))) continue;
            const distance=(p.x-actor.x)**2+(p.y-actor.y)**2+(p.z-actor.z)**2;
            const allowed=mode==="proximity"?p.dimension===actor.dimension&&distance<=this.#radiusSquared:
                mode==="radio"?actor.radioChannel!==undefined&&p.radioChannel===actor.radioChannel:
                equal(actor.phonePeer,p)&&equal(p.phonePeer,actor);
            if(allowed) eligible.push({participant:p,distance:mode==="proximity"?distance:0});
        }
        eligible.sort((a,b)=>a.distance-b.distance||order(a.participant,b.participant));
        return Object.freeze(eligible.slice(0,this.#maxRecipients).map(({participant:p})=>Object.freeze({id:p.id,generation:p.generation})));
    }
    /** A finite one-use preview; never expand recipients or cross changed sender scope. */
    plan(sender:VoiceIdentity,mode:VoiceMode):LocalVoiceRecipientPlan {
        if(this.#admissionPolicy!=="individual") throw new Error("local voice individual admission disabled");
        return this.#plan(sender,mode);
    }
    #plan(sender:VoiceIdentity,mode:VoiceMode):LocalVoiceRecipientPlan {
        if(!identity(sender)||!validMode(mode)) throw new Error("local voice request rejected");
        const bound=Object.freeze({id:sender.id,generation:sender.generation});
        const actor=this.#participants.get(bound.id),revision=this.#revision;
        const deny=(reason:"senderDenied"|"revisionDenied"|"identityDenied"):LocalVoiceRecipientPlan=>{
            this.#budget[reason]=Math.min(Number.MAX_SAFE_INTEGER,this.#budget[reason]+1);
            return Object.freeze({recipientCount:0,consume:()=>Object.freeze([])});
        };
        if(!actor||!equal(actor,bound)||!actor.canSpeak) return deny("identityDenied");
        const count=this.#planCounts.get(bound.id)??0;
        if(count>=this.#maxPlansPerSender) return deny("senderDenied");
        if(this.#budget.admitted>=this.#maxPlansPerRevision) return deny("revisionDenied");
        this.#planCounts.set(bound.id,count+1);this.#budget.admitted++;
        const original=this.route(bound,mode);
        const dimension=actor?.dimension,channel=actor?.radioChannel,peer=actor?.phonePeer;
        let consumed=false;
        return Object.freeze({recipientCount:original.length,consume:()=>{
            if(consumed) return Object.freeze([]);
            consumed=true;
            if(original.length===0||this.#revision-revision>1n) return Object.freeze([]);
            const current=this.#participants.get(bound.id);
            if(!current||!equal(current,bound)||!current.canSpeak||
                (mode==="proximity"&&current.dimension!==dimension)||
                (mode==="radio"&&current.radioChannel!==channel)||
                (mode==="phone"&&(!peer||!equal(current.phonePeer,peer)))) return Object.freeze([]);
            // Recompute current bounded selection; only previously selected exact generations survive.
            const allowed=this.route(bound,mode);
            return Object.freeze(original.filter(p=>allowed.some(candidate=>equal(candidate,p))));
        }});
    }
    stats() {return Object.freeze({revision:this.#revision,participants:this.#participants.size});}
    planBudgetStats() {return Object.freeze({...this.#budget,trackedSenders:this.#planCounts.size});}
    /** Data-only estimate: a trusted encoded-size observation, charged after recipient revalidation. */
    planFrame(sender:VoiceIdentity,mode:VoiceMode,encodedBytes:number):LocalVoiceFramePlan {
        if(this.#admissionPolicy!=="individual") throw new Error("local voice individual admission disabled");
        return this.#planFrame(sender,mode,encodedBytes);
    }
    #planFrame(sender:VoiceIdentity,mode:VoiceMode,encodedBytes:number):LocalVoiceFramePlan {
        if(!validFrameSize(encodedBytes)) throw new Error("local voice frame size rejected");
        const plan=this.#plan(sender,mode);
        let consumed=false;
        const empty=(outcome:"empty"|"budget"|"consumed")=>Object.freeze({recipients:Object.freeze([]) as readonly VoiceIdentity[],accountedBytes:0,outcome});
        return Object.freeze({consume:()=>{
            if(consumed) return empty("consumed");
            consumed=true;
            const recipients=plan.consume();
            if(recipients.length===0) return empty("empty");
            const cost=recipients.length*encodedBytes;
            if(cost>this.#maxFanoutBytes-this.#frameBudget.accountedBytes) {
                this.#frameBudget.deniedFrames++;
                return empty("budget");
            }
            this.#frameBudget.accountedBytes+=cost;this.#frameBudget.admittedFrames++;
            return Object.freeze({recipients,accountedBytes:cost,outcome:"admitted" as const});
        }});
    }
    /** Trusted synchronous local batch, one current request per sender and one batch per snapshot. */
    admitFrameBatch(revision:bigint,requests:readonly LocalVoiceFrameRequest[]):readonly LocalVoiceBatchResult[] {
        if(this.#admissionPolicy!=="fair-batch") throw new Error("local voice batch admission disabled");
        if(!u64(revision)||revision!==this.#revision||this.#batchUsed||!Array.isArray(requests)||requests.length===0||requests.length>MAX_VOICE_PARTICIPANTS)
            throw new Error("local voice batch rejected");
        const started=performance.now();
        const copied:LocalVoiceFrameRequest[]=[];
        const seen=new Set<bigint>();
        for(const request of requests) {
            if(!request||!identity(request.sender)||!validMode(request.mode)||!validFrameSize(request.encodedBytes)||
                !equal(this.#participants.get(request.sender.id),request.sender)||seen.has(request.sender.id))
                throw new Error("local voice batch request rejected");
            seen.add(request.sender.id);
            copied.push({sender:Object.freeze({id:request.sender.id,generation:request.sender.generation}),mode:request.mode,encodedBytes:request.encodedBytes});
        }
        copied.sort((a,b)=>order(a.sender,b.sender));
        const last=this.#lastBatchStart;
        const next=last===undefined?0:copied.findIndex(r=>r.sender.id>last);
        const start=next<0?0:next;
        this.#batchUsed=true;this.#lastBatchStart=copied[start].sender.id;
        const results:LocalVoiceBatchResult[]=[];
        for(let i=0;i<copied.length;i++) {
            const request=copied[(start+i)%copied.length];
            const result=this.#planFrame(request.sender,request.mode,request.encodedBytes).consume();
            results.push(Object.freeze({sender:request.sender,...result}));
        }
        const batch=Object.freeze({requests:results.length,admitted:this.#frameBudget.admittedFrames,
            budgetDenied:this.#frameBudget.deniedFrames,empty:results.length-this.#frameBudget.admittedFrames-this.#frameBudget.deniedFrames,
            recipientPairs:results.reduce((sum,r)=>sum+r.recipients.length,0),accountedBytes:this.#frameBudget.accountedBytes});
        this.#lastBatch=batch;
        this.#batchTotals.batches=saturatingAdd(this.#batchTotals.batches,1);
        for(const key of Object.keys(batch) as (keyof VoiceBatchCounts)[]) this.#batchTotals[key]=saturatingAdd(this.#batchTotals[key],batch[key]);
        this.#batchTiming.record(performance.now()-started);
        return Object.freeze(results);
    }
    frameBudgetStats() {return Object.freeze({...this.#frameBudget,maxBytes:this.#maxFanoutBytes});}
    /** Read-only local aggregate; no sender/recipient IDs, positions, channels or payloads. */
    diagnostics() {
        return Object.freeze({schemaVersion:1 as const,scope:"local-synthetic" as const,policy:this.#admissionPolicy,
            revision:this.#revision.toString(),participants:this.#participants.size,
            plans:Object.freeze({...this.planBudgetStats(),maxPerSender:this.#maxPlansPerSender,maxPerRevision:this.#maxPlansPerRevision}),
            fanout:Object.freeze({...this.frameBudgetStats(),remainingBytes:this.#maxFanoutBytes-this.#frameBudget.accountedBytes}),
            batch:this.#admissionPolicy==="fair-batch"?Object.freeze({current:this.#lastBatch,lifetime:Object.freeze({...this.#batchTotals}),processing:this.#batchTiming.summary()}):null});
    }
}
export type LocalVoiceReport=ReturnType<LocalVoiceRouter["diagnostics"]>;
