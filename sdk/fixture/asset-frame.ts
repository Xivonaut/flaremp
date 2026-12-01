/** Original local data-only chunk envelope. No sockets, peer admission or authenticated transport. */
import { AssetCatalog, AssetReceiver, CHUNK_BYTES, MAX_ASSET_BYTES, MAX_TRANSFERS, MAX_TRANSFER_BYTES,
    type TransferTicket, type VerifiedAsset } from "./assets.ts";
import { validateResourceId } from "./index.ts";

export const ASSET_CHUNK_HEADER_BYTES=24;
export const MAX_ASSET_FRAME_BYTES=ASSET_CHUNK_HEADER_BYTES+48+CHUNK_BYTES;
export const MAX_ASSET_BATCH_BYTES=256*1024;
const MAGIC=Buffer.from("FAC1","ascii");
export interface AssetChunkFrame {
    readonly epoch:number;
    readonly generation:number;
    readonly id:string;
    readonly offset:number;
    readonly bytes:Uint8Array;
}
function validate(frame:AssetChunkFrame): void {
    validateResourceId(frame.id);
    if(!Number.isSafeInteger(frame.epoch) || frame.epoch<1 || frame.epoch>0xffff_ffff ||
        !Number.isSafeInteger(frame.generation) || frame.generation<1 ||
        !Number.isSafeInteger(frame.offset) || frame.offset<0 || frame.offset%CHUNK_BYTES!==0 ||
        !(frame.bytes instanceof Uint8Array) || frame.bytes.byteLength<1 || frame.bytes.byteLength>CHUNK_BYTES ||
        frame.offset+frame.bytes.byteLength>MAX_ASSET_BYTES) throw new Error("asset frame bounds rejected");
}

export function encodeAssetChunkFrame(frame:AssetChunkFrame): Buffer {
    validate(frame);
    const id=Buffer.from(frame.id,"ascii");
    const bytes=Buffer.from(frame.bytes);
    const header=Buffer.alloc(ASSET_CHUNK_HEADER_BYTES);
    MAGIC.copy(header);
    header.writeUInt32LE(frame.epoch,4);
    header.writeBigUInt64LE(BigInt(frame.generation),8);
    header.writeUInt32LE(frame.offset,16);
    header.writeUInt16LE(bytes.length,20);
    header[22]=id.length;
    // Byte 23 is reserved and must be zero.
    return Buffer.concat([header,id,bytes]);
}

export function decodeAssetChunkFrame(encoded:Uint8Array): AssetChunkFrame {
    if(!(encoded instanceof Uint8Array) || encoded.byteLength<ASSET_CHUNK_HEADER_BYTES+2 ||
        encoded.byteLength>MAX_ASSET_FRAME_BYTES) throw new Error("asset frame length rejected");
    const bytes=Buffer.from(encoded);
    if(!bytes.subarray(0,4).equals(MAGIC) || bytes[23]!==0) throw new Error("asset frame version or reserved field rejected");
    const length=bytes.readUInt16LE(20),idLength=bytes[22];
    if(idLength<1 || idLength>48 || length<1 || length>CHUNK_BYTES ||
        encoded.byteLength!==ASSET_CHUNK_HEADER_BYTES+idLength+length) throw new Error("asset frame length rejected");
    const generation=bytes.readBigUInt64LE(8);
    if(generation>BigInt(Number.MAX_SAFE_INTEGER)) throw new Error("asset frame generation rejected");
    const idBytes=bytes.subarray(ASSET_CHUNK_HEADER_BYTES,ASSET_CHUNK_HEADER_BYTES+idLength);
    if(idBytes.some(b=>b>127)) throw new Error("asset frame ID encoding rejected");
    const result={epoch:bytes.readUInt32LE(4),generation:Number(generation),id:idBytes.toString("ascii"),
        offset:bytes.readUInt32LE(16),bytes:Buffer.from(bytes.subarray(ASSET_CHUNK_HEADER_BYTES+idLength))};
    validate(result);
    return result;
}

/** Caller binds a trusted local epoch and exact outstanding ticket; frames cannot admit work. */
export class LocalFramedAssetReceiver {
    #epoch:number;
    #receiver:AssetReceiver;
    constructor(catalog:AssetCatalog,epoch:number,maxTransfers=MAX_TRANSFERS,maxBytes=MAX_TRANSFER_BYTES) {
        if(!Number.isSafeInteger(epoch) || epoch<1 || epoch>0xffff_ffff) throw new Error("asset frame epoch rejected");
        this.#epoch=epoch;
        this.#receiver=new AssetReceiver(catalog,maxTransfers,maxBytes);
    }
    get epoch():number {return this.#epoch;}
    begin(id:string):TransferTicket {return this.#receiver.begin(id);}
    stats():ReturnType<AssetReceiver["stats"]> {return this.#receiver.stats();}
    receive(ticket:TransferTicket,encoded:Uint8Array):"accepted"|"duplicate" {
        const frame=decodeAssetChunkFrame(encoded);
        if(frame.epoch!==this.epoch || frame.id!==ticket.id || frame.generation!==ticket.generation) {
            throw new Error("asset frame scope rejected");
        }
        return this.#receiver.receive(ticket,frame.offset,frame.bytes);
    }
    finish(ticket:TransferTicket):VerifiedAsset {return this.#receiver.finish(ticket);}
    missingOffsets(ticket:TransferTicket):readonly number[] {return this.#receiver.missingOffsets(ticket);}
    cancel(ticket:TransferTicket):boolean {return this.#receiver.cancel(ticket);}
}

export interface AssetFrameBatch {
    readonly frames:readonly Buffer[];
    readonly encodedBytes:number;
}

/** One trusted local verified source; caller explicitly budgets each batch and chooses retries. */
export class LocalAssetFrameSource {
    #epoch:number;
    #generation:number;
    #id:string;
    #bytes:Buffer;
    constructor(asset:VerifiedAsset,epoch:number,ticket:TransferTicket) {
        if(!Number.isSafeInteger(epoch) || epoch<1 || epoch>0xffff_ffff ||
            !Number.isSafeInteger(ticket.generation) || ticket.generation<1 || asset.spec.id!==ticket.id) {
            throw new Error("asset source scope rejected");
        }
        validateResourceId(ticket.id);
        this.#epoch=epoch;
        this.#generation=ticket.generation;
        this.#id=ticket.id;
        this.#bytes=asset.bytes();
    }
    batch(offsets:readonly number[],byteBudget:number):AssetFrameBatch {
        const chunkCount=Math.ceil(this.#bytes.length/CHUNK_BYTES);
        if(!Number.isSafeInteger(byteBudget) || byteBudget<1 || byteBudget>MAX_ASSET_BATCH_BYTES ||
            !Array.isArray(offsets) || offsets.length>chunkCount) throw new Error("asset batch bounds rejected");
        // Validate the entire request before encoding, including any suffix beyond the budget.
        let previous=-1;
        for(const offset of offsets) {
            if(!Number.isSafeInteger(offset) || offset<=previous || offset<0 ||
                offset>=this.#bytes.length || offset%CHUNK_BYTES!==0) throw new Error("asset batch offsets rejected");
            previous=offset;
        }
        const frames:Buffer[]=[];
        let encodedBytes=0;
        for(const offset of offsets) {
            const bytes=this.#bytes.subarray(offset,offset+CHUNK_BYTES);
            const cost=ASSET_CHUNK_HEADER_BYTES+this.#id.length+bytes.length;
            if(encodedBytes+cost>byteBudget) break;
            frames.push(encodeAssetChunkFrame({epoch:this.#epoch,generation:this.#generation,id:this.#id,offset,bytes}));
            encodedBytes+=cost;
        }
        return Object.freeze({frames:Object.freeze(frames),encodedBytes});
    }
}
