function isScalarString(value) {
  return typeof value === 'string' && !/[\uD800-\uDFFF]/u.test(value);
}

function scalarCount(text) {
  let count = 0;
  for (let i = 0; i < text.length; count++)
    i += text.codePointAt(i) > 0xffff ? 2 : 1;
  return BigInt(count);
}

function scalarBytes(code) {
  return code < 0x80 ? 1 : code < 0x800 ? 2 : code < 0x10000 ? 3 : 4;
}

function utf8Bytes(text) {
  let bytes = 0;
  for (let i = 0; i < text.length;) {
    const code = text.codePointAt(i);
    bytes += scalarBytes(code);
    i += code > 0xffff ? 2 : 1;
  }
  return BigInt(bytes);
}

function stringBudget() {
  let remaining = 1048576n;
  return bytes => {
    if (bytes > remaining) throw new RangeError('string allocation limit exceeded');
    remaining -= bytes;
  };
}

function concatStrings(reserve, left, right) {
  reserve(utf8Bytes(left) + utf8Bytes(right));
  return left + right;
}

function scalarSlice(reserve, text, start, count) {
  const end = start + count;
  if (start < 0n || count < 0n || end > text.length)
    throw new RangeError('invalid scalar range');
  const from = Number(start), to = Number(end);
  let index = 0, offset = 0, first = 0, bytes = 0;
  while (index < to && offset < text.length) {
    const code = text.codePointAt(offset);
    if (index >= from) bytes += scalarBytes(code);
    offset += code > 0xffff ? 2 : 1;
    index++;
    if (index === from) first = offset;
  }
  if (index !== to) throw new RangeError('invalid scalar range');
  reserve(BigInt(bytes));
  return text.slice(first, offset);
}
