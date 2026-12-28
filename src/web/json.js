function jsonDecoder(fields) {
  function prepare(fields) {
    const schema = new Map(fields);
    for (const field of schema.values())
      if (field.type === 'list') field.fields = prepare(field.fields);
    return schema;
  }
  const schema = prepare(fields);
  function fail(path, expected, reason) {
    throw Object.assign(new TypeError(`${path}: ${reason} (expected ${expected})`),
      {path, expected, reason});
  }
  return function decode(text) {
    if (arguments.length !== 1 || typeof text !== 'string')
      fail('$', 'record', 'expected JSON text');
    if (text.length > 1048576 || new TextEncoder().encode(text).length > 1048576)
      fail('$', 'record', 'input byte limit exceeded');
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
    function string(path, expected) {
      space();
      const token = /"(?:[^"\\\x00-\x1f]|\\(?:["\\/bfnrt]|u[\da-fA-F]{4}))*"/y;
      token.lastIndex = at;
      const match = token.exec(text);
      if (!match) fail(path, expected, 'expected JSON string');
      at = token.lastIndex;
      const value = JSON.parse(match[0]);
      if (/[\uD800-\uDFFF]/u.test(value)) fail(path, expected, 'invalid Unicode scalar');
      return value;
    }
    function value({type, nullable, fields, limit}, path) {
      if (nullable && take('null')) return null;
      if (type === 'list') {
        if (!take('[')) fail(path, type, 'expected list');
        const items = [];
        if (!take(']')) {
          do {
            const item = `${path}[${items.length}]`;
            if (items.length >= limit) fail(item, 'record', 'item limit exceeded');
            items.push(record(fields, item));
          } while (take(','));
          if (!take(']')) fail(path, type, 'expected end of list');
        }
        return Object.freeze(items);
      }
      if (type === 'string') {
        const result = string(path, type);
        if (limit !== undefined) {
          let count = 0;
          for (const scalar of result)
            if (++count > limit) fail(path, type, 'scalar limit exceeded');
        }
        return result;
      }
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
        const digits = string(path, type);
        if (/^(0|[1-9]\d{0,19})$/.test(digits) && BigInt(digits) <= 18446744073709551615n)
          return BigInt(digits);
      }
      fail(path, type, 'invalid value');
    }
    function record(schema, path) {
      const entries = new Map();
      if (!take('{')) fail(path, 'record', 'expected JSON object');
      if (!take('}')) {
        do {
          const key = string(path, 'field name');
          const field = schema.get(key);
          if (!field) fail(`${path}[${JSON.stringify(key.slice(0, 64))}]`, 'declared field', 'unknown field');
          const child = `${path}.${key}`;
          if (entries.has(key)) fail(child, field.type, 'duplicate field');
          if (!take(':')) fail(child, field.type, 'expected colon');
          entries.set(key, value(field, child));
          space();
          if (text[at] !== ',' && text[at] !== '}') fail(child, field.type, 'invalid field terminator');
        } while (take(','));
        take('}');
      }
      for (const [key, field] of schema)
        if (!field.optional && !entries.has(key)) fail(`${path}.${key}`, field.type, 'missing field');
      return Object.freeze(Object.fromEntries(entries));
    }
    const result = record(schema, '$');
    space();
    if (at !== text.length) fail('$', 'record', 'trailing input');
    return result;
  };
}
