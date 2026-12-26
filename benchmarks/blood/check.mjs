import {readFileSync} from "node:fs";
const {instance} = await WebAssembly.instantiate(readFileSync(process.argv[2]), {});
const api = instance.exports;
api.__wasm_call_ctors?.();
let search = 0;
for (let active of [0, 1]) for (let retry of [0, 1]) for (let failed of [0, 1]) {
    for (let epoch = 0; epoch < 256; epoch++) for (let ticket = 0; ticket < 256; ticket++) {
        const expected = active && (failed ? epoch !== ticket || retry : epoch === ticket);
        if (api.search(active, epoch, ticket, retry, failed) !== Number(expected))
            throw Error(JSON.stringify({active, epoch, ticket, retry, failed}));
        search++;
    }
}
const rows = JSON.parse(readFileSync(0, "utf8"));
for (const [s,r,a,auth,field,expected] of rows) {
    const result = api.balances(BigInt(s), BigInt(r), BigInt(a), Number(auth), Number(field));
    if (BigInt.asUintN(64, result) !== BigInt(expected)) throw Error(JSON.stringify([s,r,a,auth,field]));
}
console.log("wasm", {search, balances: rows.length});
