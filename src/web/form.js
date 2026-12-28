function formView(fields) {
  const htmlNamespace = 'http://www.w3.org/1999/xhtml';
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

  function isHtml(node) {
    return Object.getOwnPropertyDescriptor(Element.prototype, 'namespaceURI').get.call(node)
      === htmlNamespace;
  }

  return function (nodes, values) {
    if (arguments.length !== 1 && arguments.length !== 2)
      throw new TypeError('expected form targets and optional values');
    const write = arguments.length === 2;
    if (write && (!values || typeof values !== 'object' || Object.keys(values).length !== fields.length))
      throw new TypeError('expected one value per form field');
    const operations = fields.map(([field, kind, decoder, label, limit, labelLimit]) => {
      const node = nodes?.[field];
      let tag, inputType;
      try {
        tag = Object.getOwnPropertyDescriptor(Element.prototype, 'localName').get.call(node);
        if (kind === 'value' && tag === 'input')
          inputType = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'type').get.call(node);
      } catch {
        throw new TypeError(`invalid ${kind} target for ${field}`);
      }
      if (kind === 'list') {
        const doc = node.ownerDocument;
        const prototype = (doc?.defaultView?.Element ?? Element).prototype;
        if (!doc || !isHtml(node) || (tag !== 'ul' && tag !== 'ol') ||
            typeof prototype.replaceChildren !== 'function' ||
            node.replaceChildren !== prototype.replaceChildren)
          throw new TypeError(`invalid list target for ${field}`);
        if (!write) {
          const children = node.children;
          if (children.length > limit)
            throw new TypeError(`list limit exceeded for ${field}`);
          const value = Array.from(children, (item, index) => {
            const text = item.textContent;
            if (!isHtml(item) || item.localName !== 'li' ||
                typeof text !== 'string' || /[\uD800-\uDFFF]/u.test(text))
              throw new TypeError(`invalid list item for ${field}[${index}]`);
            if (labelLimit != null) {
              let count = 0;
              for (const scalar of text)
                if (++count > labelLimit)
                  throw new TypeError(`scalar limit exceeded for ${field}[${index}]`);
            }
            return text;
          });
          return {field, value};
        }
        const items = Object.hasOwn(values, field) && values[field];
        if (decodedLists.get(items) !== `${decoder}.${field}`)
          throw new TypeError(`expected decoded ${decoder}.${field} list`);
        const value = doc.createDocumentFragment();
        for (const item of items) {
          const li = doc.createElementNS(htmlNamespace, 'li');
          li.append(doc.createTextNode(item[label]));
          value.append(li);
        }
        return {field, node, key: 'textContent', kind, value};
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
      if (kind === 'list') node.replaceChildren(value);
      else node[key] = value;
    }
  };
}
