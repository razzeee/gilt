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

function expose(fn, inputs, left, right) {
    function usesNumber(max) {
        return max === 255n || max === 65535n;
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
