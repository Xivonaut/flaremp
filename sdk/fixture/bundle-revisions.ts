/** Local signed data-only fixture selection. No runtime activation or persistent update service. */
import { KeyObject } from "node:crypto";
import { join } from "node:path";
import { stageSignedFixture, verifySignedFixture, type FixtureBundlePin } from "./bundle.ts";
import { validateResourceId } from "./index.ts";

export const MAX_STAGED_REVISIONS = 16;
export interface FixtureSelection { readonly revision: number; readonly directory: string }
export interface FixtureRevisionEvent { readonly action: "prepare"|"promote"|"abort"|"rollback"; readonly revision: number }
interface Stage {
    readonly selection: FixtureSelection;
    readonly signature: Buffer;
}

/** One trusted operator bundle, one candidate, current and one previous selection. */
export class LocalFixtureRevisions {
    #parent: string;
    #id: string;
    #key: KeyObject;
    #limit: number;
    #staged = 0;
    #highest = 0;
    #pending?: Stage;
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

    /** Capture and verify a higher explicitly approved revision; no current selection change. */
    prepare(root: string, lockPath: string, signature: Uint8Array, revision: number): FixtureSelection {
        if (this.#pending) throw new Error("fixture candidate already pending");
        if (!Number.isSafeInteger(revision) || revision <= this.#highest || revision > 0xffff_ffff) throw new Error("fixture revision is not a newer approved revision");
        if (this.#staged >= this.#limit) throw new Error("fixture stage budget exhausted");
        if (!(signature instanceof Uint8Array) || signature.byteLength !== 64) throw new Error("fixture signature bounds rejected");
        const captured = Buffer.from(signature);
        const directory = stageSignedFixture(root,lockPath,this.#parent,captured,this.#key,this.#pin(revision));
        const selection = Object.freeze({revision,directory});
        this.#pending={selection,signature:captured};
        this.#staged++;
        this.#event("prepare",revision);
        return selection;
    }

    /** Reverify the exact candidate before changing the in-memory selected revision. */
    promote(ticket: FixtureSelection): FixtureSelection {
        const candidate = this.#pending;
        if (!candidate || candidate.selection !== ticket) throw new Error("fixture candidate ticket rejected");
        this.#verify(candidate);
        this.#previous=this.#current;
        this.#current=candidate;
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

    #pin(revision: number): FixtureBundlePin { return {id:this.#id,revision}; }
    #verify(stage: Stage): void {
        verifySignedFixture(stage.selection.directory,join(stage.selection.directory,"fixture.fll"),
            stage.signature,this.#key,this.#pin(stage.selection.revision));
    }
    #event(action: FixtureRevisionEvent["action"],revision: number): void {
        this.#events.push(Object.freeze({action,revision}));
    }
}
