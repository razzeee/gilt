function check(x, max) {
    if (max === 1n ? typeof x !== "boolean" : typeof x !== "bigint" || x < 0n || x > max)
        throw new RangeError("argument outside its declared type");
}

function calc(op, max, x, y) {
    const result = op === 43 ? x + y : op === 45 ? x - y : op === 42 ? x * y : op === 47 ? x / y : x % y;
    if (max) check(result, max);
    return result;
}
