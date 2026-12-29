function isScalarString(value) {
  return typeof value === 'string' && !/[\uD800-\uDFFF]/u.test(value);
}

function scalarCount(text) {
  let count = 0;
  for (const scalar of text) count++;
  return BigInt(count);
}

function utf8Bytes(text) {
  let bytes = 0;
  for (const scalar of text) {
    const code = scalar.codePointAt(0);
    bytes += code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
  }
  return BigInt(bytes);
}

function scalarSlice(text, start, count) {
  const end = start + count;
  if (start < 0n || count < 0n || end > text.length)
    throw new RangeError('invalid scalar range');
  const from = Number(start), to = Number(end);
  let index = 0, offset = 0, first = 0;
  for (const scalar of text) {
    if (index === to) break;
    offset += scalar.length;
    index++;
    if (index === from) first = offset;
  }
  if (index !== to) throw new RangeError('invalid scalar range');
  return text.slice(first, offset);
}
