// Runs an app once, outside a browser, and returns its first screen as HTML.
// Needs a build with the `verify` feature: the mirror is the document.

const VOID = new Set(['area', 'base', 'br', 'col', 'embed', 'hr', 'img', 'input', 'link', 'meta', 'source', 'track', 'wbr']);
const RAW = new Set(['script', 'style', 'xmp', 'iframe', 'noembed', 'noframes']);
// A parser drops a newline right after these start tags.
const EATS_NEWLINE = new Set(['pre', 'textarea', 'listing']);

const escapeText = (s) => s.replace(/[&<>\u00a0]/g, (c) => ({ '&': '&amp;', '<': '&lt;', '>': '&gt;', '\u00a0': '&nbsp;' })[c]);
const escapeAttr = (s) => s.replace(/[&"<>\u00a0]/g, (c) => ({ '&': '&amp;', '"': '&quot;', '<': '&lt;', '>': '&gt;', '\u00a0': '&nbsp;' })[c]);

export async function prerender(wasm) {
  let memory;
  const text = (ptr, len) => new TextDecoder('utf-8', { ignoreBOM: true }).decode(new Uint8Array(memory.buffer, ptr, len));
  const { instance } = await WebAssembly.instantiate(wasm, {
    ww: {
      now: () => 0,
      timer_start() {},
      timer_stop() {},
      // There are no browser APIs here: every call fails with `undefined`,
      // which apps see as an "Unavailable" error.
      js_invoke(op, target, name, nameLen, args, argsLen, result) {
        new Uint32Array(memory.buffer, result, 4).fill(0);
        return 1;
      },
      js_copy() {},
      worker_start: () => 0,
      log(ptr, len, error) {
        if (error) console.error(text(ptr, len));
      },
    },
  });
  const api = instance.exports;
  memory = api.memory;
  api.ww_start();
  if (!api.ww_mirror()) throw new Error('prerender: the module was built without the `verify` feature');
  const [ptr, length, heapPtr, heapLength] = new Uint32Array(memory.buffer, api.ww_batch(), 4);
  return serialize(new Uint32Array(memory.buffer, ptr, length), text(heapPtr, heapLength));
}

function serialize(words, heap) {
  let at = 0;
  let pos = 0;
  const word = () => words[at++];
  const str = () => heap.substring(pos, (pos += word()));
  const pairs = (value) => {
    const map = new Map();
    for (let n = word(); n > 0; n--) map.set(str(), value());
    return map;
  };

  /**
   * Returns the markup. `raw` is set inside elements whose text is not parsed,
   * `chosen` is the value of the `<select>` around this node.
   */
  const visit = (raw, chosen) => {
    word(); // node id
    if (word() === 3) {
      const text = str();
      return raw ? text : escapeText(text);
    }
    word(); // namespace: implied by the tag when parsed
    let tag = str();
    const attrs = pairs(str);
    const strings = pairs(str);
    const styles = pairs(str);
    const bools = pairs(() => word() !== 0);
    pairs(word); // listeners

    // Properties have no markup. For form controls there is an equivalent.
    if (strings.has('value') && tag === 'input') attrs.set('value', strings.get('value'));
    if (bools.get('checked')) attrs.set('checked', '');
    if (styles.size) {
      const own = attrs.has('style') ? [attrs.get('style')] : [];
      attrs.set('style', [...own, ...[...styles].map(([k, v]) => `${k}:${v}`)].join(';'));
    }

    word(); // opaque
    let children = '';
    for (let n = word(); n > 0; n--) children += visit(RAW.has(tag), tag === 'select' ? strings.get('value') : chosen);
    if (tag === '') return children; // the root
    if (tag === 'option' && chosen !== undefined) {
      const value = attrs.get('value') ?? strings.get('value');
      if (value === undefined ? children === escapeText(chosen) : value === chosen) attrs.set('selected', '');
    }
    // Nothing can end a <plaintext>: the rest of the page would become its text.
    // Until the app starts, show the element that looks the same.
    if (tag === 'plaintext') tag = 'pre';
    // Likewise, unparsed text cannot contain its own end tag.
    if (RAW.has(tag) && children.toLowerCase().includes(`</${tag}`)) children = '';
    if (tag === 'textarea' && strings.has('value')) children = escapeText(strings.get('value'));
    if (EATS_NEWLINE.has(tag) && children.startsWith('\n')) children = `\n${children}`;
    const open = `<${tag}${[...attrs].map(([k, v]) => ` ${k}="${escapeAttr(v)}"`).join('')}>`;
    return VOID.has(tag) ? open : `${open}${children}</${tag}>`;
  };
  return visit(false, undefined);
}
