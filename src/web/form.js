function formView(fields) {
  const controls = {
    input: 'HTMLInputElement',
    textarea: 'HTMLTextAreaElement',
    button: 'HTMLButtonElement',
    select: 'HTMLSelectElement',
    fieldset: 'HTMLFieldSetElement',
    option: 'HTMLOptionElement',
    optgroup: 'HTMLOptGroupElement'
  };

  function writable(node, key, tag) {
    const realm = node.ownerDocument?.defaultView ?? globalThis;
    const expected = key === 'textContent' ? realm.Node : realm[controls[tag]];
    for (let owner = node; owner; owner = Object.getPrototypeOf(owner)) {
      const descriptor = Object.getOwnPropertyDescriptor(owner, key);
      if (!descriptor) continue;
      return owner === expected?.prototype && !!descriptor.set;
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
      let tag, inputType;
      try {
        tag = Object.getOwnPropertyDescriptor(Element.prototype, 'localName').get.call(node);
        if (kind === 'value' && tag === 'input')
          inputType = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'type').get.call(node);
      } catch {
        throw new TypeError(`invalid ${kind} target for ${field}`);
      }
      const key = kind === 'text' || kind === 'status' ? 'textContent' : kind;
      const valid = kind === 'value'
        ? tag === 'textarea' || ['text', 'search', 'tel', 'url', 'email', 'password'].includes(inputType)
        : kind === 'disabled'
          ? Object.hasOwn(controls, tag)
          : ['span', 'div', 'p', 'output', 'label', 'li', 'strong', 'h1', 'h2', 'h3', 'h4', 'h5', 'h6'].includes(tag);
      const current = node?.[key];
      const type = kind === 'disabled' ? 'boolean' : 'string';
      if (!valid || typeof current !== type ||
          (kind === 'status' && node.setAttribute !==
            (node.ownerDocument?.defaultView?.Element ?? Element).prototype.setAttribute) ||
          (write && !writable(node, key, tag)))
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
