const decodedLists = new WeakMap();
function jsonDecoder(name, fields) {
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
  function decode(text) {
    if (arguments.length !== 1 || typeof text !== 'string')
      fail('$', 'record', 'expected JSON text');
    let bytes = text.length;
    if (bytes > 1048576) fail('$', 'record', 'input byte limit exceeded');
    if (bytes * 3 > 1048576) {
      for (const scalar of text) {
        const code = scalar.codePointAt(0);
        bytes += code < 128 ? 0 : code < 2048 ? 1 : 2;
        if (bytes > 1048576) fail('$', 'record', 'input byte limit exceeded');
      }
    }
    let at = 0;
    let remaining = 64 * 1048576;
    function space() {
      while (/[ \t\r\n]/.test(text[at])) at++;
    }
    function take(token) {
      space();
      if (!text.startsWith(token, at)) return false;
      at += token.length;
      return true;
    }
    function string(path, expected, limit = Infinity) {
      if (!take('"')) fail(path, expected, 'expected JSON string');
      const start = at - 1;
      const escape = /["\\/bfnrt]|u([\da-fA-F]{4})/y;
      let count = 0;
      let high = false;
      let escapedHigh = false;
      while (at < text.length && text[at] !== '"') {
        let unit = text.charCodeAt(at++);
        if (unit < 32) fail(path, expected, 'expected JSON string');
        const escaped = unit === 92;
        if (escaped) {
          escape.lastIndex = at;
          const match = escape.exec(text);
          if (!match) fail(path, expected, 'expected JSON string');
          at = escape.lastIndex;
          if (match[1]) unit = parseInt(match[1], 16);
        }
        const low = unit >= 0xdc00 && unit <= 0xdfff;
        if (high !== low || (low && escapedHigh !== escaped))
          fail(path, expected, 'invalid Unicode scalar');
        high = unit >= 0xd800 && unit <= 0xdbff;
        escapedHigh = escaped;
        if (!high && ++count > limit) fail(path, expected, 'scalar limit exceeded');
      }
      if (high) fail(path, expected, 'invalid Unicode scalar');
      if (at === text.length) fail(path, expected, 'expected JSON string');
      return JSON.parse(text.slice(start, ++at));
    }
    function value({type, nullable, fields, limit}, path) {
      if (nullable && take('null')) return null;
      if (type === 'list') {
        if (!take('[')) fail(path, type, 'expected list');
        const items = [];
        let capacity = 0;
        if (!take(']')) {
          do {
            const item = `${path}[${items.length}]`;
            if (items.length >= limit) fail(item, 'record', 'item limit exceeded');
            if (items.length === capacity) {
              const next = Math.min(limit, capacity ? 2 * capacity : 1);
              remaining -= (capacity ? 0 : 16) + (next - capacity) * fields.size * 48;
              if (remaining < 0) fail(item, 'record', 'allocation limit');
              capacity = next;
            }
            items.push(record(fields, item));
          } while (take(','));
          if (!take(']')) fail(path, type, 'expected end of list');
        }
        return Object.freeze(items);
      }
      if (type === 'string') return string(path, type, limit);
      if (type === 'bool') {
        if (take('true')) return true;
        if (take('false')) return false;
      }
      if (type === 'u8') {
        space();
        const token = /0|[1-9]\d{0,2}/y;
        token.lastIndex = at;
        const match = token.exec(text);
        if (match) {
          const byte = Number(match[0]);
          if (byte <= 255) {
            at = token.lastIndex;
            return byte;
          }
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
          space();
          const start = at;
          const key = string(path, 'field name');
          const field = schema.get(key);
          if (!field) {
            fail(`${path}[@${start}:${at}]`, 'declared field', 'unknown field');
          }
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
    for (const [key, items] of Object.entries(result))
      if (Array.isArray(items)) decodedLists.set(items, `${name}.${key}`);
    return result;
  }
  decode.encode = function encode(record) {
    if (arguments.length !== 1) fail('$', 'record', 'expected record');
    let text = '';
    let bytes = 0;
    function append(chunk, path) {
      for (const scalar of chunk) {
        const code = scalar.codePointAt(0);
        bytes += code < 128 ? 1 : code < 2048 ? 2 : code < 65536 ? 3 : 4;
        if (bytes > 1048576) fail(path, 'record', 'output byte limit exceeded');
      }
      text += chunk;
    }
    function write(schema, record, parent) {
      if (!record || typeof record !== 'object' || Array.isArray(record))
        fail(parent, 'record', 'expected record');
      for (const [index, key] of Reflect.ownKeys(record).entries()) {
        if (schema.has(key)) continue;
        if (typeof key !== 'string') fail(parent, 'declared field', 'unknown field');
        let hash = 0x811c9dc5;
        for (let i = 0; i < key.length; i++)
          hash = Math.imul(hash ^ key.charCodeAt(i), 0x01000193);
        const tag = (hash >>> 0).toString(16).padStart(8, '0');
        fail(`${parent}[@${index}#${tag}]`, 'declared field', 'unknown field');
      }
      append('{', parent);
      const start = text.length;
      for (const [key, {type, optional, nullable, fields, limit}] of schema) {
        const path = `${parent}.${key}`;
        const property = Object.getOwnPropertyDescriptor(record, key);
        if (!property) {
          if (optional) continue;
          fail(path, type, 'missing field');
        }
        let value = property.value;
        append((text.length === start ? '' : ',') + JSON.stringify(key) + ':', path);
        if (value !== null || !nullable) {
          if (type === 'list') {
            if (!Array.isArray(value)) fail(path, type, 'expected list');
            const length = value.length;
            if (length > limit) fail(`${path}[${limit}]`, 'record', 'item limit exceeded');
            append('[', path);
            for (let i = 0; i < length; i++) {
              if (i) append(',', path);
              write(fields, Object.getOwnPropertyDescriptor(value, i)?.value, `${path}[${i}]`);
            }
            append(']', path);
            continue;
          }
          if (type === 'u64' && typeof value === 'bigint' && value >= 0n && value <= 18446744073709551615n)
            value = String(value);
          else if (!(type === 'u8' && Number.isInteger(value) && value >= 0 && value <= 255)
                && !(type === 'bool' && typeof value === 'boolean')
                && !(type === 'string' && typeof value === 'string'))
            fail(path, type, 'invalid value');
        }
        if (typeof value === 'string') {
          if (value.length > 1048576) fail(path, type, 'output byte limit exceeded');
          let count = 0;
          for (const scalar of value) {
            const code = scalar.codePointAt(0);
            if (code >= 0xd800 && code <= 0xdfff) fail(path, type, 'invalid Unicode scalar');
            if (++count > limit) fail(path, type, 'scalar limit exceeded');
          }
        }
        append(JSON.stringify(value), path);
      }
      append('}', parent);
    }
    write(schema, record, '$');
    return text;
  };
  return decode;
}
