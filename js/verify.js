// Development only. Compares the real DOM with the mirror kept inside wasm,
// after every batch, and watches for changes made by anything else.

const NONE = 0xffffffff;
const HANDLER = '$ww:';
const MAX_REPORTED = 20;

export function createVerifier({ root, nodes, readMirror, namespaces, onMismatch }) {
  const report = onMismatch ?? ((mismatches, when) => {
    console.error(
      `super-crunch-ui: the DOM does not match the app's state (${when})\n` +
        mismatches.map((m) => `  ${m.path}: ${m.what}: expected ${show(m.expected)}, found ${show(m.actual)}`).join('\n'),
    );
  });

  // Our own changes are taken out of the queue right after each batch, so
  // whatever is left was done by somebody else.
  const foreign = (records) => {
    const found = records.filter((r) => !isOpaque(r.type === 'attributes' ? r.target.parentNode : r.target)).slice(0, MAX_REPORTED).map((r) => ({
      path: pathOf(r.target, root),
      what: `changed by other code (${r.type}${r.attributeName ? ` ${r.attributeName}` : ''})`,
      expected: 'no change',
      actual: r.type === 'childList'
        ? `+${r.addedNodes.length} -${r.removedNodes.length} nodes`
        : r.type === 'attributes' ? r.target.getAttribute(r.attributeName) : r.target.data,
    }));
    if (found.length) report(found, 'outside interference');
  };
  const observer = new MutationObserver(foreign);

  const isOpaque = (node) => {
    // Attributes of an opaque element itself are still ours.
    for (; node && node !== root; node = node.parentNode) if (node.$wwOpaque) return true;
    return false;
  };

  // A click flips a checkbox or radio button before anyone hears of it: `input`
  // comes after `click`. A batch in between, from another click handler, finds
  // an edit that the app does not know about yet.
  let toggling = false;
  const settled = () => { toggling = false; };
  const clicked = (event) => {
    const type = event.target.type;
    if (type !== 'checkbox' && type !== 'radio') return;
    toggling = true;
    setTimeout(settled); // there is no `input` if the click is cancelled
  };

  function check() {
    const { words, heap } = readMirror();
    return compare({ root, nodes, words, heap, namespaces, toggling });
  }

  return {
    check,
    start() {
      observer.observe(root, { subtree: true, childList: true, characterData: true, attributes: true });
      window.addEventListener('click', clicked, true);
      window.addEventListener('input', settled, true);
    },
    before: () => foreign(observer.takeRecords()),
    after() {
      observer.takeRecords();
      const mismatches = check();
      if (mismatches.length) report(mismatches, 'after an update');
    },
    stop() {
      observer.disconnect();
      window.removeEventListener('click', clicked, true);
      window.removeEventListener('input', settled, true);
    },
  };
}

const show = (v) => (v === undefined ? 'nothing' : JSON.stringify(v));

function pathOf(node, root) {
  const parts = [];
  for (; node && node !== root; node = node.parentNode) {
    const index = node.parentNode ? [...node.parentNode.childNodes].indexOf(node) : 0;
    parts.unshift(`${node.nodeName.toLowerCase()}${node.id ? `#${node.id}` : ''}[${index}]`);
  }
  return ['root', ...parts].join(' > ');
}

function compare({ root, nodes, words, heap, namespaces, toggling }) {
  const mismatches = [];
  let at = 0;
  let pos = 0;
  const word = () => words[at++];
  const str = () => heap.substring(pos, (pos += word()));
  const pairs = (value) => {
    const map = new Map();
    for (let n = word(); n > 0; n--) map.set(str(), value());
    return map;
  };

  const expect = (node, what, expected, actual) => {
    if (expected !== actual && mismatches.length < MAX_REPORTED) {
      mismatches.push({ path: pathOf(node, root), what, expected, actual });
    }
  };

  // `node` is null when the DOM has fewer nodes; the mirror is still read.
  const visit = (node, parent) => {
    const id = word();
    const type = word();
    if (node === null) expect(parent, 'missing child', type === 3 ? '#text' : 'element', undefined);
    else if (id !== NONE && nodes[id] !== node) expect(node, `identity of node ${id}`, true, false);

    if (type === 3) {
      const text = str();
      if (!node) return;
      expect(node, 'node type', 3, node.nodeType);
      expect(node, 'text', text, node.data);
      return;
    }

    const ns = word();
    const tag = str();
    const attrs = pairs(str);
    const strings = pairs(str);
    const styles = pairs(str);
    const bools = pairs(() => word() !== 0);
    const listeners = pairs(word);
    const opaque = word() !== 0;
    const childCount = word();

    const isElement = node?.nodeType === 1;
    if (node && !isElement) expect(node, 'node type', 1, node.nodeType);
    if (isElement) {
      // Attributes that the page put on the root itself are not ours to check.
      if (node !== root) {
        expect(node, 'tag', tag, node.localName);
        expect(node, 'namespace', namespaces[ns], node.namespaceURI);
        for (const [name, value] of attrs) {
          if (name !== 'style') expect(node, `attribute ${name}`, value, node.getAttribute(name) ?? undefined);
        }
        for (const { name, value } of node.attributes) {
          if (name !== 'style' && !attrs.has(name)) expect(node, `attribute ${name}`, undefined, value);
        }
        if (attrs.has('style') || styles.size || node.hasAttribute('style')) {
          // Browsers rewrite CSS, so let this one do the same to our copy.
          const copy = document.createElement('div');
          copy.style.cssText = attrs.get('style') ?? '';
          for (const [name, value] of styles) copy.style.setProperty(name, value);
          const sorted = (style) => [...style].map((n) => `${n}: ${style.getPropertyValue(n)}`).sort().join('; ');
          expect(node, 'style', sorted(copy.style), sorted(node.style));
        }
      }
      for (const [name, value] of strings) expect(node, `property ${name}`, value, node[name]);
      for (const [name, value] of bools) if (!(toggling && name === 'checked')) expect(node, `property ${name}`, value, node[name]);
      for (const [name, value] of listeners) expect(node, `${name} handler`, value, node[HANDLER + name]);
      for (const key of Object.keys(node)) {
        if (key.startsWith(HANDLER) && !listeners.has(key.slice(HANDLER.length))) {
          expect(node, `${key.slice(HANDLER.length)} handler`, undefined, node[key]);
        }
      }
    }

    if (opaque) return; // whatever is in there is not ours
    let child = isElement ? node.firstChild : null;
    for (let k = 0; k < childCount; k++) {
      visit(child, node ?? parent);
      child = child?.nextSibling ?? null;
    }
    for (; child; child = child.nextSibling) expect(child, 'unexpected node', undefined, child.nodeName);
  };
  visit(root, root);
  return mismatches;
}
