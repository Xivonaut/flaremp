/** Fixed local HTML presentation adapter; not a DOM, game engine, browser bridge or command API. */
import type { LocalClientConsumer,LocalClientUpdate } from "./client-channel.ts";
import { renderLocalClientHtml } from "./client-html.ts";

export interface LocalClientRenderTicket {readonly epoch:string;readonly sequence:number}
export type LocalClientPrepareResult=Readonly<{kind:"prepared";ticket:LocalClientRenderTicket}>|Readonly<{kind:"empty"|"busy"|"unbound"|"unavailable"}>;
export interface LocalClientPanelFrame {readonly epoch:string;readonly sequence:number;readonly html:string}

/** The UI lifecycle owner binds one trusted channel consumer; a prepare/finish pair may be delayed. */
export class LocalClientPanel {
    #consumer:LocalClientConsumer|null=null;
    #pending:{ticket:LocalClientRenderTicket;update:LocalClientUpdate}|null=null;
    #displayed:{update:LocalClientUpdate;frame:LocalClientPanelFrame}|null=null;
    bind(consumer:LocalClientConsumer):void {
        if(this.#consumer) throw new Error("local client panel must detach before bind");
        this.#consumer=consumer;
    }
    detach():void {this.#consumer=null;this.#pending=null;this.#displayed=null;}
    prepare():LocalClientPrepareResult {
        if(!this.#consumer) return Object.freeze({kind:"unbound"});
        if(this.#pending) return Object.freeze({kind:"busy"});
        let update:LocalClientUpdate|null;
        try {update=this.#consumer.take();} catch {this.detach();return Object.freeze({kind:"unavailable"});}
        if(!update) return Object.freeze({kind:"empty"});
        const ticket=Object.freeze({epoch:update.epoch,sequence:update.sequence});
        this.#displayed=null;this.#pending={ticket,update};
        return Object.freeze({kind:"prepared",ticket});
    }
    /** Complete only the exact current ticket, using the fixed script-free renderer. */
    finish(ticket:LocalClientRenderTicket):"rendered"|"stale"|"failed" {
        const pending=this.#pending,consumer=this.#consumer;
        if(!pending||!consumer||pending.ticket!==ticket) return "stale";
        this.#pending=null;
        if(!consumer.isCurrent(pending.update)) return "stale";
        let html:string;
        try {html=renderLocalClientHtml(pending.update.report);} catch {return "failed";}
        if(!consumer.isCurrent(pending.update)) return "stale";
        this.#displayed={update:pending.update,frame:Object.freeze({epoch:ticket.epoch,sequence:ticket.sequence,html})};
        return "rendered";
    }
    cancel(ticket:LocalClientRenderTicket):boolean {
        if(this.#pending?.ticket!==ticket) return false;
        this.#pending=null;return true;
    }
    /** A published newer revision or a closed channel makes the previous display unavailable. */
    display():LocalClientPanelFrame|null {
        if(!this.#displayed||!this.#consumer||!this.#consumer.isCurrent(this.#displayed.update)) {this.#displayed=null;return null;}
        return this.#displayed.frame;
    }
}
