function jsonDecoder(fields) {
  const schema = new Map(fields);
  return function decode(text) {
    if (arguments.length !== 1 || typeof text !== 'string')
      throw new TypeError('expected JSON text');
    let at = 0;
    function space() {
      while (/[ \t\r\n]/.test(text[at])) at++;
    }
    function take(token) {
      space();
      if (!text.startsWith(token, at)) return false;
      at += token.length;
      return true;
    }
    function string() {
      space();
      const token = /"(?:[^"\\\x00-\x1f]|\\(?:["\\/bfnrt]|u[\da-fA-F]{4}))*"/y;
      token.lastIndex = at;
      const match = token.exec(text);
      if (!match) throw new TypeError('expected JSON string');
      at = token.lastIndex;
      const value = JSON.parse(match[0]);
      if (/[\uD800-\uDFFF]/u.test(value)) throw new TypeError('invalid Unicode scalar');
      return value;
    }
    function value(type) {
      if (type === 'string') return string();
      if (type === 'bool') {
        if (take('true')) return true;
        if (take('false')) return false;
      }
      if (type === 'u8') {
        space();
        const token = /0|[1-9]\d{0,2}/y;
        token.lastIndex = at;
        const match = token.exec(text);
        if (match && BigInt(match[0]) <= 255n) {
          at = token.lastIndex;
          return BigInt(match[0]);
        }
      }
      if (type === 'u64') {
        const digits = string();
        if (/^(0|[1-9]\d{0,19})$/.test(digits) && BigInt(digits) <= 18446744073709551615n)
          return BigInt(digits);
      }
      throw new TypeError(`expected ${type}`);
    }
    const record = new Map();
    if (!take('{')) throw new TypeError('expected JSON object');
    do {
      const key = string();
      if (!schema.has(key)) throw new TypeError('unknown field');
      if (record.has(key)) throw new TypeError(`duplicate field: ${key}`);
      if (!take(':')) throw new TypeError('expected colon');
      record.set(key, value(schema.get(key)));
    } while (take(','));
    if (!take('}')) throw new TypeError('expected end of object');
    space();
    if (at !== text.length) throw new TypeError('trailing input');
    for (const key of schema.keys())
      if (!record.has(key)) throw new TypeError(`missing field: ${key}`);
    return Object.freeze(Object.fromEntries(record));
  };
}
