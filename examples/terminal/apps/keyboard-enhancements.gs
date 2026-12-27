// Some terminals also tell when a key is let go, and keys apart that were the same before.
import { App, run } from "ghost:terminal";

class Keys extends App {
    canRelease = false;

    key(key) { console.log(`  press: ${key}`); }

    release(key) {
        this.canRelease = true;
        console.log(`  release: ${key}`);
    }

    view() {
        const told = if (this.canRelease) { "This terminal tells when keys are released."; } else { "No key has been released yet."; };

        return `${told}\n\nPress any key to see its name. Press ctrl+c to quit.`;
    }
}

await run(new Keys(), { releases: true });
