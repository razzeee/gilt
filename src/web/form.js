function nativeProperty(node, type, key) {
  return Object.getOwnPropertyDescriptor(type.prototype, key).get.call(node);
}

const prepareForm = new WeakMap();
const latestFormWrite = new WeakMap();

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
    return nativeProperty(node, Element, 'namespaceURI') === htmlNamespace;
  }

  prepareForm.set(view, (nodes, values) => prepare(nodes, values, true));
  return view;

  function view(nodes, values) {
    if (arguments.length !== 1 && arguments.length !== 2)
      throw new TypeError('expected form targets and optional values');
    if (arguments.length === 1) return prepare(nodes, values, false);
    prepare(nodes, values, true)();
  }

  function prepare(nodes, values, write) {
    if (write && (!values || typeof values !== 'object' || Object.keys(values).length !== fields.length))
      throw new TypeError('expected one value per form field');
    const operations = fields.map(([field, kind, list]) => {
      const node = nodes?.[field];
      let tag, inputType;
      try {
        tag = nativeProperty(node, Element, 'localName');
        if (kind === 'value' && tag === 'input')
          inputType = nativeProperty(node, HTMLInputElement, 'type');
      } catch {
        throw new TypeError(`invalid ${kind} target for ${field}`);
      }
      if (kind === 'list') {
        const {decoder, label, limit, labelLimit} = list;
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
            if (!isHtml(item) || nativeProperty(item, Element, 'localName') !== 'li' ||
                !isScalarString(text))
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
      if ((write && !Object.hasOwn(values, field)) ||
          (type === 'string' ? !isScalarString(value) : typeof value !== 'boolean'))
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
    return (beforeWrite, signal) => {
      const version = Symbol();
      for (const {node, key} of operations) {
        if (!latestFormWrite.has(node)) latestFormWrite.set(node, Object.create(null));
        latestFormWrite.get(node)[key] = version;
      }
      beforeWrite?.();
      for (const {node, key, kind, value} of operations) {
        if (signal?.aborted) return;
        const latest = latestFormWrite.get(node);
        if (latest[key] !== version) continue;
        if (kind === 'status') {
          node.setAttribute('role', 'status');
          if (signal?.aborted || latest[key] !== version) continue;
        }
        if (kind === 'list') node.replaceChildren(value);
        else node[key] = value;
      }
    };
  }
}
