/** Local signed data-only fixture selection. No runtime activation or automatic update service. */
import { createHash, KeyObject } from "node:crypto";
import { closeSync, fstatSync, linkSync, lstatSync, mkdtempSync, openSync, readSync, rmSync, writeFileSync } from "node:fs";
import { basename, dirname, join } from "node:path";
import { stageSignedFixture, stageSignedAuthoredFixture, stageReviewedAuthoredFixture, verifySignedFixture, type FixtureBundlePin } from "./bundle.ts";
import { validateResourceId,type FixtureProgram } from "./index.ts";
import type { FixtureConfig,FixtureManifest } from "./metadata.ts";
import type { FixtureReviewInput } from "./program-review.ts";

export const MAX_STAGED_REVISIONS = 16;
export const MAX_REVISION_CHECKPOINT_BYTES = 8192;
export interface FixtureSelection { readonly revision: number; readonly directory: string }
export interface FixtureRevisionReview {readonly baselineRevision:number;readonly digest:string}
export interface FixtureRevisionEvent { readonly action: "prepare"|"promote"|"abort"|"rollback"; readonly revision: number;readonly review?:FixtureRevisionReview }
export interface FixtureReviewAuditEntry extends FixtureRevisionReview {
    readonly prepareIndex:number;readonly revision:number;readonly outcome:"pending"|"promoted"|"aborted";
}
interface Stage {
    readonly selection: FixtureSelection;
    readonly signature: Buffer;
}
interface PendingStage extends Stage { readonly baseline?:Stage }
interface CheckpointStage { readonly revision:number; readonly stage:string; readonly signature:string }
interface Checkpoint {
    readonly format:1; readonly id:string; readonly limit:number;
    readonly current:CheckpointStage|null; readonly previous:CheckpointStage|null;
    readonly events:readonly FixtureRevisionEvent[];
}
function revision(value:unknown): value is number {
    return typeof value==="number" && Number.isSafeInteger(value) && value>=1 && value<=0xffff_ffff;
}
function stageName(value:unknown): value is string {
    return typeof value==="string" && /^flare-verified-[A-Za-z0-9]{6,32}$/u.test(value) && !/[^A-Za-z0-9-]/u.test(value);
}
function digest(bytes:Uint8Array): string { return createHash("sha256").update(bytes).digest("hex"); }
function digestPin(value:unknown):value is string {
    return typeof value==="string"&&value.length===64&&/^[0-9a-f]{64}$/u.test(value);
}
function encodeCheckpoint(checkpoint:Checkpoint): Buffer {
    const bytes=Buffer.from(JSON.stringify(checkpoint)+"\n","utf8");
    if(bytes.length>MAX_REVISION_CHECKPOINT_BYTES) throw new Error("revision checkpoint byte limit");
    return bytes;
}
function readCheckpoint(path:string): Buffer {
    if(!lstatSync(path).isFile()) throw new Error("expected regular revision checkpoint");
    const handle=openSync(path,"r");
    try {
        const stat=fstatSync(handle);
        if(!stat.isFile() || stat.size>MAX_REVISION_CHECKPOINT_BYTES) throw new Error("revision checkpoint byte limit or type");
        const bytes=Buffer.alloc(MAX_REVISION_CHECKPOINT_BYTES+1);
        let offset=0;
        while(offset<bytes.length) {
            const read=readSync(handle,bytes,offset,bytes.length-offset,null);
            if(read===0) break;
            offset+=read;
        }
        if(offset>MAX_REVISION_CHECKPOINT_BYTES) throw new Error("revision checkpoint byte limit");
        return bytes.subarray(0,offset);
    } finally { closeSync(handle); }
}

/** One trusted operator bundle, one candidate, current and one previous selection. */
export class LocalFixtureRevisions {
    #parent: string;
    #id: string;
    #key: KeyObject;
    #limit: number;
    #staged = 0;
    #highest = 0;
    #pending?: PendingStage;
    #current?: Stage;
    #previous?: Stage;
    #events: FixtureRevisionEvent[] = [];

    constructor(destinationParent: string, id: string, trustedKey: KeyObject, maxStages = MAX_STAGED_REVISIONS) {
        validateResourceId(id);
        if (!(trustedKey instanceof KeyObject) || trustedKey.type !== "public" || trustedKey.asymmetricKeyType !== "ed25519") {
            throw new Error("expected trusted Ed25519 public key");
        }
        if (!Number.isSafeInteger(maxStages) || maxStages < 1 || maxStages > MAX_STAGED_REVISIONS) throw new Error("fixture stage budget rejected");
        this.#parent=destinationParent;
        this.#id=id;
        this.#key=trustedKey;
        this.#limit=maxStages;
    }

    stats(): { current:number|null; previous:number|null; pending:number|null; highestPromoted:number; staged:number } {
        return {current:this.#current?.selection.revision??null,previous:this.#previous?.selection.revision??null,
            pending:this.#pending?.selection.revision??null,highestPromoted:this.#highest,staged:this.#staged};
    }

    history(): readonly FixtureRevisionEvent[] { return Object.freeze([...this.#events]); }

    /** Bounded review receipts by exact preparation event, including repeated revision attempts after abort. */
    reviewHistory():readonly FixtureReviewAuditEntry[] {
        const entries:FixtureReviewAuditEntry[]=[];
        for(let index=0;index<this.#events.length;index++) {
            const event=this.#events[index];
            if(event.action!=="prepare"||!event.review) continue;
            const next=this.#events[index+1];
            const outcome=next?.action==="promote"?"promoted":next?.action==="abort"?"aborted":"pending";
            entries.push(Object.freeze({prepareIndex:index,revision:event.revision,...event.review,outcome}));
        }
        return Object.freeze(entries);
    }

    /** Capture and verify a higher explicitly approved revision; no current selection change. */
    prepare(root: string, lockPath: string, signature: Uint8Array, revision: number): FixtureSelection {
        return this.#prepare(signature,revision,(captured,pin)=>stageSignedFixture(root,lockPath,this.#parent,captured,this.#key,pin));
    }

    /** Typed authored candidate uses the same revision guard, signed stage and selection state. */
    prepareAuthored(config:FixtureConfig,manifests:readonly FixtureManifest[],programs:readonly FixtureProgram[],
        lockPath:string,signature:Uint8Array,revision:number):FixtureSelection {
        return this.#prepare(signature,revision,(captured,pin)=>stageSignedAuthoredFixture(config,manifests,programs,lockPath,this.#parent,captured,this.#key,pin));
    }

    /** Explicit reviewed upgrade from the exact currently selected verified authored bytes. */
    prepareReviewedAuthored(expectedCurrent:FixtureSelection,before:FixtureReviewInput,after:FixtureReviewInput,
        expectedReviewDigest:string,lockPath:string,signature:Uint8Array,revision:number):FixtureSelection {
        const baseline=this.#current;
        if(!baseline||baseline.selection!==expectedCurrent) throw new Error("fixture review current ticket rejected");
        return this.#prepare(signature,revision,(captured,pin)=>stageReviewedAuthoredFixture(before,after,pin,expectedReviewDigest,
            lockPath,captured,this.#key,this.#parent,baseline.selection.directory,baseline.signature,this.#pin(baseline.selection.revision)),baseline,
            Object.freeze({baselineRevision:baseline.selection.revision,digest:expectedReviewDigest}));
    }

    // Only fixed internal capture paths can call this transition; no external callback interface.
    #prepare(signature:Uint8Array,revision:number,stage:(captured:Buffer,pin:FixtureBundlePin)=>string,baseline?:Stage,review?:FixtureRevisionReview):FixtureSelection {
        if (this.#pending) throw new Error("fixture candidate already pending");
        if (!Number.isSafeInteger(revision) || revision <= this.#highest || revision > 0xffff_ffff) throw new Error("fixture revision is not a newer approved revision");
        if (this.#staged >= this.#limit) throw new Error("fixture stage budget exhausted");
        if (!(signature instanceof Uint8Array) || signature.byteLength !== 64) throw new Error("fixture signature bounds rejected");
        const captured = Buffer.from(signature);
        const directory = stage(captured,this.#pin(revision));
        const selection = Object.freeze({revision,directory});
        this.#pending={selection,signature:captured,baseline};
        this.#staged++;
        this.#event("prepare",revision,review);
        return selection;
    }

    /** Reverify the exact candidate before changing the in-memory selected revision. */
    promote(ticket: FixtureSelection): FixtureSelection {
        const candidate = this.#pending;
        if (!candidate || candidate.selection !== ticket) throw new Error("fixture candidate ticket rejected");
        if(candidate.baseline) {
            if(this.#current!==candidate.baseline) throw new Error("fixture review current baseline changed");
            this.#verify(candidate.baseline);
        }
        this.#verify(candidate);
        this.#previous=this.#current;
        // Do not retain the pending-only baseline reference across promotions/checkpoints.
        this.#current={selection:candidate.selection,signature:candidate.signature};
        this.#pending=undefined;
        this.#highest=candidate.selection.revision;
        this.#event("promote",this.#highest);
        return candidate.selection;
    }

    abort(ticket: FixtureSelection): boolean {
        if (!this.#pending || this.#pending.selection !== ticket) return false;
        this.#pending=undefined;
        this.#event("abort",ticket.revision);
        // Stage artifacts stay untouched for operator inspection; the lifetime cap still counts them.
        return true;
    }

    /** One explicit rollback to the previous verified stage, not a downgrade to arbitrary content. */
    rollback(expectedCurrentRevision: number): FixtureSelection {
        if (this.#pending) throw new Error("abort pending fixture candidate before rollback");
        if (!this.#current || this.#current.selection.revision !== expectedCurrentRevision) throw new Error("current fixture revision mismatch");
        const previous=this.#previous;
        if (!previous) throw new Error("no previous fixture revision");
        this.#verify(previous);
        this.#current=previous;
        this.#previous=undefined;
        this.#event("rollback",previous.selection.revision);
        // Highest promotion remains unchanged, even after selecting an older approved stage.
        return previous.selection;
    }

    /** Revalidate before handing the current local stage to a trusted operator. No process is started. */
    selection(): FixtureSelection | undefined {
        if (!this.#current) return undefined;
        this.#verify(this.#current);
        return this.#current.selection;
    }

    /** Explicitly publish a settled checkpoint to a new path; return its independently retainable digest. */
    saveCheckpoint(path:string): string {
        if(this.#pending) throw new Error("settle pending fixture candidate before checkpoint");
        const capture=(stage:Stage|undefined): CheckpointStage|null=>{
            if(!stage) return null;
            this.#verify(stage);
            const name=basename(stage.selection.directory);
            if(!stageName(name)) throw new Error("revision stage name rejected");
            return {revision:stage.selection.revision,stage:name,signature:stage.signature.toString("hex")};
        };
        const bytes=encodeCheckpoint({format:1,id:this.#id,limit:this.#limit,current:capture(this.#current),
            previous:capture(this.#previous),events:this.#events});
        const parent=dirname(path);
        if(!lstatSync(parent).isDirectory()) throw new Error("expected trusted checkpoint parent");
        const temp=mkdtempSync(join(parent,"flare-revision-checkpoint-"));
        try {
            const staged=join(temp,"checkpoint");
            writeFileSync(staged,bytes,{flag:"wx",mode:0o600,flush:true});
            linkSync(staged,path); // exclusive publication, never replace a prior checkpoint
            return digest(bytes);
        } finally { rmSync(temp,{recursive:true,force:true}); }
    }

    /** Restore only an explicitly digest-pinned checkpoint and reverify referenced signed stages. */
    static restoreCheckpoint(path:string, expectedDigest:string, destinationParent:string, id:string, trustedKey:KeyObject): LocalFixtureRevisions {
        if(!digestPin(expectedDigest)) throw new Error("checkpoint digest pin rejected");
        const bytes=readCheckpoint(path);
        if(digest(bytes)!==expectedDigest) throw new Error("revision checkpoint digest mismatch");
        const parsed=JSON.parse(new TextDecoder("utf-8",{fatal:true}).decode(bytes)) as Checkpoint;
        if(!parsed || parsed.format!==1 || parsed.id!==id || !Array.isArray(parsed.events) ||
            parsed.events.length>MAX_STAGED_REVISIONS*3) throw new Error("revision checkpoint metadata rejected");
        const owner=new LocalFixtureRevisions(destinationParent,id,trustedKey,parsed.limit);
        // Derive selection, stage count and high-water from the complete bounded audit, not redundant untrusted counters.
        let pending:number|null=null,current:number|null=null,previous:number|null=null,highest=0,staged=0;
        const events: FixtureRevisionEvent[]=[];
        for(const event of parsed.events) {
            if(!event || !revision(event.revision)) throw new Error("revision checkpoint event rejected");
            const r=event.revision;
            let review:FixtureRevisionReview|undefined;
            if(event.review!==undefined) {
                if(event.action!=="prepare"||!event.review||current===null||event.review.baselineRevision!==current||
                    !digestPin(event.review.digest)) throw new Error("revision checkpoint reviewed baseline or digest rejected");
                review=Object.freeze({baselineRevision:current,digest:event.review.digest});
            }
            switch(event.action) {
                case "prepare":
                    if(pending!==null || r<=highest || staged>=parsed.limit) throw new Error("revision checkpoint prepare rejected");
                    pending=r; staged++; break;
                case "promote":
                    if(pending!==r) throw new Error("revision checkpoint promotion rejected");
                    previous=current; current=r; highest=r; pending=null; break;
                case "abort":
                    if(pending!==r) throw new Error("revision checkpoint abort rejected");
                    pending=null; break;
                case "rollback":
                    if(pending!==null || previous!==r || current===null) throw new Error("revision checkpoint rollback rejected");
                    current=previous; previous=null; break;
                default: throw new Error("revision checkpoint action rejected");
            }
            events.push(Object.freeze({action:event.action,revision:r,...(review?{review}:{})}));
        }
        if(pending!==null) throw new Error("revision checkpoint has pending candidate");
        const recover=(entry:CheckpointStage|null,wanted:number|null): Stage|undefined=>{
            if(wanted===null) {
                if(entry!==null) throw new Error("revision checkpoint selection rejected");
                return undefined;
            }
            if(!entry || entry.revision!==wanted || !stageName(entry.stage) ||
                typeof entry.signature!=="string" || !/^[0-9a-f]{128}$/u.test(entry.signature)) throw new Error("revision checkpoint stage rejected");
            const stage={selection:Object.freeze({revision:wanted,directory:join(destinationParent,entry.stage)}),
                signature:Buffer.from(entry.signature,"hex")};
            owner.#verify(stage);
            return stage;
        };
        if(!lstatSync(destinationParent).isDirectory()) throw new Error("expected trusted stage parent");
        const loadedCurrent=recover(parsed.current,current),loadedPrevious=recover(parsed.previous,previous);
        const canonicalStage=(stage:Stage|undefined): CheckpointStage|null=>stage?{
            revision:stage.selection.revision,stage:basename(stage.selection.directory),signature:stage.signature.toString("hex")
        }:null;
        const canonical=encodeCheckpoint({format:1,id,limit:parsed.limit,current:canonicalStage(loadedCurrent),
            previous:canonicalStage(loadedPrevious),events});
        if(!canonical.equals(bytes)) throw new Error("noncanonical revision checkpoint rejected");
        owner.#current=loadedCurrent;
        owner.#previous=loadedPrevious;
        owner.#highest=highest;
        owner.#staged=staged;
        owner.#events=events;
        return owner;
    }

    #pin(revision: number): FixtureBundlePin { return {id:this.#id,revision}; }
    #verify(stage: Stage): void {
        verifySignedFixture(stage.selection.directory,join(stage.selection.directory,"fixture.fll"),
            stage.signature,this.#key,this.#pin(stage.selection.revision));
    }
    #event(action: FixtureRevisionEvent["action"],revision: number,review?:FixtureRevisionReview): void {
        this.#events.push(Object.freeze({action,revision,...(review?{review}:{})}));
    }
}
