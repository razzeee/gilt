function isInfinite(x) {
  return x === Infinity || x === -Infinity;
}
if (9007199254740992 + 1 !== 9007199254740992 ||
    9007199254740994 + 1 !== 9007199254740996 ||
    1 / 3 !== 0.3333333333333333 ||
    1e-323 / 2 !== 5e-324 ||
    !Object.is(-5e-324 / 2, -0) ||
    1 / -0 !== -Infinity || !Number.isNaN(0 / 0)) {
  throw new Error('unsupported binary64 arithmetic');
}
function readingByte(x, min, max) {
  if (!(x > min - 1 && x < max + 1)) throw new RangeError('reading outside byte range');
  return BigInt(Math.trunc(x));
}
