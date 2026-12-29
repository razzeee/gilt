import {accepts, config, reading, report} from "./program.mjs";

function decode(bytes, max, parse, name) {
    if (!(bytes instanceof Uint8Array) || bytes.byteLength > max) {
        throw new TypeError(`Invalid ${name}`);
    }
    const decoder = new TextDecoder("utf-8", {fatal: true, ignoreBOM: true});
    try {
        return parse(decoder.decode(bytes));
    } catch (cause) {
        throw new TypeError(`Invalid ${name}`, {cause});
    }
}

export function makeReport(settings, body) {
    const {limit} = decode(settings, 64, config, "configuration");
    const {label, value} = decode(body, 512, reading, "reading");
    if (!label.length) throw new TypeError("Invalid reading: empty label");
    return report.encode({accepted: accepts(value, limit), label, value});
}
