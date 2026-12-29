function check(x, max) {
    const signed = max === 127n || max === 32767n || max === 2147483647n || max === 9223372036854775807n;
    const min = signed ? -max - 1n : 0n;
    if (max === 1n ? typeof x !== "boolean" : typeof x !== "bigint" || x < min || x > max)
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

function expose(fn, inputs, left, right) {
    function usesNumber(max) {
        return max > 1n && max <= 4294967295n;
    }

    function input(x, max, other) {
        if (other) {
            if (!Array.isArray(x) || x.length !== 2) throw new RangeError("expected a tagged pair");
            const tag = x[0];
            return [tag, input(x[1], tag ? other : max)];
        }
        if (!usesNumber(max)) return x;
        if (!Number.isSafeInteger(x)) throw new RangeError("expected an integer");
        return BigInt(x);
    }
    return (...args) => {
        if (args.length !== inputs.length) throw new RangeError("wrong argument count");
        const result = fn(...args.map((x, i) => input(x, ...inputs[i])));
        if (!right) return usesNumber(left) ? Number(result) : result;
        const [tag, value] = result;
        return [tag, usesNumber(tag ? right : left) ? Number(value) : value];
    };
}
