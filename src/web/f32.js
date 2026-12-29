const round32 = Math.fround;
if (typeof round32 !== 'function' ||
    round32(16777217) !== 16777216 ||
    round32(16777219) !== 16777220 ||
    round32(1 / 3) !== 0.3333333432674408 ||
    round32(2**-148 / 2) !== 2**-149 ||
    !Object.is(round32(-0), -0) ||
    !Object.is(round32(-(2**-149) / 2), -0) ||
    round32(2**128) !== Infinity || !Number.isNaN(round32(NaN))) {
  throw new Error('unsupported binary32 rounding');
}
