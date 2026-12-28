function formView(fields) {
  function writable(node, key) {
    for (let owner = node; owner; owner = Object.getPrototypeOf(owner)) {
      const descriptor = Object.getOwnPropertyDescriptor(owner, key);
      if (descriptor) return descriptor.set !== undefined ||
        (descriptor.writable && (owner === node || Object.isExtensible(node)));
    }
    return false;
  }

  return function (nodes, values) {
    if (arguments.length !== 1 && arguments.length !== 2)
      throw new TypeError('expected form targets and optional values');
    const write = arguments.length === 2;
    if (write && (!values || typeof values !== 'object' || Object.keys(values).length !== fields.length))
      throw new TypeError('expected one value per form field');
    const operations = fields.map(([field, kind]) => {
      const node = nodes?.[field];
      const tag = node?.localName;
      const key = kind === 'text' || kind === 'status' ? 'textContent' : kind;
      const valid = kind === 'value'
        ? tag === 'textarea' || (tag === 'input' && ['text', 'search', 'tel', 'url', 'email', 'password'].includes(node.type))
        : kind === 'disabled'
          ? ['input', 'textarea', 'button', 'select', 'fieldset', 'option', 'optgroup'].includes(tag)
          : ['span', 'div', 'p', 'output', 'label', 'li', 'strong', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6'].includes(tag);
      const current = node?.[key];
      const type = kind === 'disabled' ? 'boolean' : 'string';
      if (!valid || typeof current !== type ||
          (kind === 'status' && typeof node.setAttribute !== 'function') ||
          (write && !writable(node, key)))
        throw new TypeError(`invalid ${kind} target for ${field}`);
      const value = write ? values[field] : current;
      if ((write && !Object.hasOwn(values, field)) || typeof value !== type ||
          (type === 'string' && /[\uD800-\uDFFF]/u.test(value)))
        throw new TypeError(`invalid ${kind} value for ${field}`);
      return {field, node, key, kind, value};
    });
    if (!write) return Object.fromEntries(operations.map(({field, value}) => [field, value]));
    for (const op of operations) {
      for (const other of operations) {
        if (op === other) continue;
        if (op.node === other.node ? op.key === other.key
            : op.key === 'textContent' && op.node.contains?.(other.node))
          throw new TypeError(`overlapping form targets: ${op.field} and ${other.field}`);
      }
    }
    for (const {node, key, kind, value} of operations) {
      if (kind === 'status') node.setAttribute('role', 'status');
      node[key] = value;
    }
  };
}
