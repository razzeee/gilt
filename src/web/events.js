function formEvents(fields) {
  const mounted = new WeakMap();
  const read = formView([['input', 'value']]);
  function bind(nodes, handlers) {
    if (arguments.length !== 2) throw new TypeError('expected one handler per event');
    return install(nodes, handlers);
  }
  bind.withView = function (nodes, handlers, view, values) {
    return install(nodes, handlers, prepareForm.get(view)(nodes, values));
  };
  return bind;

  function install(nodes, handlers, initialize) {
    if (!handlers || typeof handlers !== 'object' ||
        Object.keys(handlers).length !== fields.length)
      throw new TypeError('expected one handler per event');
    const targets = new Set();
    const bindings = fields.map(([field, kind, action]) => {
      const handler = handlers[field];
      if (!Object.hasOwn(handlers, field) || typeof handler !== 'function')
        throw new TypeError(`invalid handler for ${field}`);
      const node = nodes?.[field];
      try {
        let type = kind === 'submit' ? HTMLFormElement : HTMLButtonElement;
        if (kind === 'input') {
          read({input: node});
          type = nativeProperty(node, Element, 'localName') === 'textarea' ? HTMLTextAreaElement : HTMLInputElement;
        }
        nativeProperty(node, type, 'name');
      } catch {
        throw new TypeError(`invalid ${kind} target for ${field}`);
      }
      if (targets.has(node)) throw new TypeError(`duplicate event target for ${field}`);
      targets.add(node);
      return {node, handler, kind, action};
    });
    const controller = new AbortController();
    const {signal} = controller;
    try {
      for (const {node, handler, kind, action} of bindings) {
        const event = kind === 'cancel' ? 'click' : kind;
        EventTarget.prototype.addEventListener.call(node, event, e => {
          if (mounted.get(node) !== dispose) return;
          if (action === 'prevent') e.preventDefault();
          if (kind === 'input') handler(read({input: node}).input, signal);
          else handler(signal);
        }, {signal});
      }
    } catch (error) {
      controller.abort();
      throw error;
    }
    const previous = new Set();
    for (const node of targets) {
      if (mounted.has(node)) previous.add(mounted.get(node));
      mounted.set(node, dispose);
    }
    function retirePrevious() {
      for (const remove of previous) remove();
    }
    if (initialize) initialize(retirePrevious, signal);
    else retirePrevious();
    function dispose() {
      for (const node of targets) {
        if (mounted.get(node) === dispose) mounted.delete(node);
      }
      controller.abort();
    }
    return dispose;
  };
}
