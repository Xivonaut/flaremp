import { createFixtureLock, verifyFixture, stageVerifiedFixture } from "./bundle.ts";

const [command, root, lock, destination, ...extra] = process.argv.slice(2);
try {
    if (command === "lock" && root && lock === undefined) {
        process.stdout.write(createFixtureLock(root));
    } else if (command === "verify" && root && lock && destination === undefined) {
        const result = verifyFixture(root, lock);
        console.log(`verified SHA-256 fixture files=${result.files} bytes=${result.bytes}`);
    } else if (command === "stage" && root && lock && destination && extra.length === 0) {
        console.log(stageVerifiedFixture(root, lock, destination));
    } else {
        throw new Error("usage: bundle-cli.ts lock ROOT | verify ROOT LOCK | stage ROOT LOCK EXISTING_DEST_PARENT");
    }
} catch (error) {
    console.error(error instanceof Error ? error.message : "fixture integrity check failed");
    process.exitCode = 1;
}
