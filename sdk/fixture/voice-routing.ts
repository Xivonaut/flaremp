/** Original data-only local voice recipient model. No audio, network or game integration. */
export const MAX_VOICE_PARTICIPANTS=128;
export const MAX_VOICE_RECIPIENTS=32;
const MAX_U64=(1n<<64n)-1n;
const MAX_U32=0xffff_ffff;
const WORLD_LIMIT=20_000;
export interface VoiceIdentity {readonly id:bigint;readonly generation:bigint}
export interface VoiceParticipant extends VoiceIdentity {
    readonly dimension:number;readonly x:number;readonly y:number;readonly z:number;
    readonly canSpeak:boolean;readonly canListen:boolean;
    readonly radioChannel?:number;
    readonly phonePeer?:VoiceIdentity;
}
export type VoiceMode="proximity"|"radio"|"phone";
export interface LocalVoiceRecipientPlan {
    readonly recipientCount:number;
    /** One local consume attempt; caller-owned, never stored by the router. */
    consume():readonly VoiceIdentity[];
}
const u64=(value:unknown):value is bigint=>typeof value==="bigint"&&value>0n&&value<=MAX_U64;
const u32=(value:unknown):value is number=>typeof value==="number"&&Number.isInteger(value)&&value>=0&&value<=MAX_U32;
const identity=(value:VoiceIdentity|undefined):value is VoiceIdentity=>!!value&&u64(value.id)&&u64(value.generation);
const equal=(a:VoiceIdentity|undefined,b:VoiceIdentity):boolean=>!!a&&a.id===b.id&&a.generation===b.generation;
const order=(a:VoiceIdentity,b:VoiceIdentity)=>a.id<b.id?-1:a.id>b.id?1:0;

/** Trusted server-side fixture owner; complete snapshots are validated before atomic replacement. */
export class LocalVoiceRouter {
    #revision=0n;
    #participants=new Map<bigint,VoiceParticipant>();
    #radiusSquared:number;
    #maxRecipients:number;
    constructor(radius=30,maxRecipients=MAX_VOICE_RECIPIENTS) {
        if(!Number.isFinite(radius)||radius<1||radius>100||!Number.isInteger(maxRecipients)||maxRecipients<1||maxRecipients>MAX_VOICE_RECIPIENTS)
            throw new Error("local voice policy rejected");
        this.#radiusSquared=radius*radius;this.#maxRecipients=maxRecipients;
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
            next.set(p.id,Object.freeze({id:p.id,generation:p.generation,dimension:p.dimension,x:p.x,y:p.y,z:p.z,
                canSpeak:p.canSpeak,canListen:p.canListen,radioChannel:p.radioChannel,
                phonePeer:p.phonePeer?Object.freeze({id:p.phonePeer.id,generation:p.phonePeer.generation}):undefined}));
        }
        this.#participants=next;this.#revision=revision;
    }
    /** Request contains no client-selected recipient, position, membership or privilege. */
    route(sender:VoiceIdentity,mode:VoiceMode):readonly VoiceIdentity[] {
        if(!identity(sender)||(mode!=="proximity"&&mode!=="radio"&&mode!=="phone")) throw new Error("local voice request rejected");
        const actor=this.#participants.get(sender.id);
        if(!actor||!equal(actor,sender)||!actor.canSpeak) return Object.freeze([]);
        const eligible:{participant:VoiceParticipant;distance:number}[]=[];
        for(const p of this.#participants.values()) {
            if(p.id===actor.id||!p.canListen) continue;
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
        const original=this.route(sender,mode);
        const bound=Object.freeze({id:sender.id,generation:sender.generation});
        const actor=this.#participants.get(bound.id),revision=this.#revision;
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
}
