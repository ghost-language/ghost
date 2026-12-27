// The files in a folder, and in all that are in it. Say which one: `ghost files.gs src`.
import "ghost:os";
import "ghost:file";
import "ghost:path";
import { tree, style } from "ghost:terminal";

const strong = style({ color: 99, bold: true });

function branches(folder) {
    const found = {};
    for (let name in file.list(folder).sort()) {
        if (name.startsWith(".")) { continue; }
        const place = path.join(folder, name);
        found[strong(name)] = if (file.isDirectory(place)) { branches(place); } else { null; };
    }

    return found;
}

const folder = os.args()[1] ?? ".";
console.log(tree({ strong(folder): branches(folder) }, { color: 240 }));
