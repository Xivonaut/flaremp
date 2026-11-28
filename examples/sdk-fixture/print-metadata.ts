/** Read-only original example; emits reviewed authoring output, never changes files or activates a host. */
import { metadataPlan } from "./author.ts";
process.stdout.write(JSON.stringify(metadataPlan)+"\n");
