/** Read-only original authoring report, no execution, activation or file changes. */
import { programPlan } from "./author.ts";
process.stdout.write(JSON.stringify(programPlan)+"\n");
