function check(x, max) {
    if (max === 1n ? typeof x !== "boolean" : typeof x !== "bigint" || x < 0n || x > max)
        throw new RangeError("argument outside its declared type");
}

function pair(x, left, right) {
    if (!Array.isArray(x) || x.length !== 2) throw new RangeError("expected a tagged pair");
    const tag = x[0], payload = x[1];
    if (tag !== 0 && tag !== 1) throw new RangeError("invalid tag");
    check(payload, tag ? right : left);
    return [tag, payload];
}

function calc(op, max, x, y) {
    const result = op === 43 ? x + y : op === 45 ? x - y : op === 42 ? x * y : op === 47 ? x / y : x % y;
    if (max) check(result, max);
    return result;
}
