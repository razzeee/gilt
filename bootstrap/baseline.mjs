import {readFileSync} from "node:fs";
import {isDeepStrictEqual} from "node:util";

function contracts(path) {
    const text = new TextDecoder("utf-8", {fatal: true}).decode(readFileSync(path));
    const parsed = JSON.parse(text);
    let keys = 0;
    for (const [token] of text.matchAll(/"(?:[^"\\]|\\.)*"|:|[-+0-9.eE]+/g)) {
        if (token === ":") keys++;
        else if (!token.startsWith('"') && token !== "1")
            throw new Error("expected contract schema version 1");
    }
    let distinct = 0;
    JSON.stringify(parsed, (_, value) => {
        if (value && typeof value === "object" && !Array.isArray(value))
            distinct += Object.keys(value).length;
        return value;
    });
    if (keys !== distinct) throw new Error("duplicate contract key");
    return parsed;
}

try {
    if (!isDeepStrictEqual(contracts(process.argv[2]), contracts(process.argv[3])))
        throw new Error("contract changed");
} catch (error) {
    console.error(`gilt: ${error.message}`);
    process.exitCode = 2;
}
