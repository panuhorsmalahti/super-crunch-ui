// Generates crates/super-crunch-ui-api and the coverage tables in docs/BROWSER_APIS.md
// from the WebIDL of all web standards (@webref/idl).
//
//   npm run bindings
import { execFileSync } from 'node:child_process';
import { mkdir, readFile, rm, writeFile } from 'node:fs/promises';
import { join, resolve } from 'node:path';
import idl from '@webref/idl';
import { HANDLER, KEEP, SPECS, TYPES, skipMember } from './skip.mjs';

const ROOT = resolve(import.meta.dirname, '..');
const CRATE = join(ROOT, 'crates', 'super-crunch-ui-api');
const MAX_ARGS = 16;

// ---- read ----------------------------------------------------------------

// Plain objects: the parser's own have getters, which a spread would lose.
const parsed = JSON.parse(JSON.stringify(await idl.parseAll()));
const types = new Map(); // name -> { kind, spec, def }
const groups = []; // members of interfaces and dictionaries: { target, spec, members }
const mixins = new Map(); // name -> [{ spec, members }]
const includes = [];
const skipped = []; // { spec, what, why }
const stats = new Map(); // spec -> { types, members, skipped }

const stat = (spec) => {
  if (!stats.has(spec)) stats.set(spec, { types: 0, members: 0, skipped: 0 });
  return stats.get(spec);
};
const skip = (spec, what, why, count = 1) => {
  skipped.push({ spec, what, why });
  stat(spec).skipped += count;
};
const memberCount = (def) => (def.members ?? def.values ?? []).length;

for (const [spec, defs] of Object.entries(parsed)) {
  for (const def of defs) {
    const why = (!KEEP.has(def.name) && SPECS[spec]) || TYPES[def.name];
    if (why && def.name) {
      if (TYPES[def.name] || !SPECS[spec]) skip(spec, def.name, why, 1 + memberCount(def));
      else stat(spec).skipped += 1 + memberCount(def);
      continue;
    }
    if (def.type === 'includes') includes.push({ spec, target: def.target, mixin: def.includes });
    else if (def.type === 'interface mixin') {
      if (!mixins.has(def.name)) mixins.set(def.name, []);
      mixins.get(def.name).push({ spec, members: def.members });
    } else {
      if (!def.partial && !types.has(def.name)) {
        types.set(def.name, { kind: def.type, spec, def });
        stat(spec).types++;
      } else if (!def.partial) continue; // a copy in another draft
      if (def.members && def.type !== 'callback interface') groups.push({ target: def.name, spec, members: def.members });
    }
  }
}
for (const { spec, target, mixin } of includes) {
  // Extensions of a mixin live in the specification that makes them.
  for (const [i, part] of (mixins.get(mixin) ?? []).entries()) {
    groups.push({ target, spec: i === 0 ? spec : part.spec, members: part.members });
  }
}

// ---- names ---------------------------------------------------------------

const KEYWORDS = new Set('as async await break const continue crate dyn else enum extern false fn for gen if impl in let loop match mod move mut pub ref return self Self static struct super trait true try type union unsafe use where while yield abstract become box do final macro override priv typeof unsized virtual'.split(' '));
const snake = (name) => {
  let s = name.replace(/[^A-Za-z0-9]+/g, '_').replace(/([a-z0-9])([A-Z])/g, (m, a, b, i, all) => (/\d/.test(a) ? a + b : `${a}_${b}`)).replace(/([A-Z]+)([A-Z][a-z])/g, '$1_$2').toLowerCase();
  if (/^\d/.test(s) || s === '') s = `_${s}`;
  return s;
};
const ident = (name) => {
  const s = snake(name).replace(/^_+(?=[a-z])/, '');
  return KEYWORDS.has(s) ? `${s}_` : s;
};
const pascal = (text) => {
  const s = text.split(/[^A-Za-z0-9]+/).filter(Boolean).map((p) => p[0].toUpperCase() + p.slice(1)).join('');
  if (s === '') return 'Empty';
  return /^\d/.test(s) ? `_${s}` : s === 'Self' ? 'Self_' : s === 'Unknown' ? 'Unknown_' : s;
};
const feature = (spec) => spec.toLowerCase();
const file = (spec) => `spec_${feature(spec).replaceAll('-', '_')}`;
const RESERVED = new Set(['Option', 'Result', 'Vec', 'String', 'Box', 'Some', 'None', 'Ok', 'Err', 'Interface', 'Fields', 'Callback', 'Promise', 'Opt', 'Spread', 'Typed', 'Fallible', 'Encoder', 'Args', 'Clone', 'Default']);
const typeName = (name) => {
  const s = name[0] === '_' ? name.slice(1) : name;
  return RESERVED.has(s) ? `${s}_` : /^[a-z]/.test(s) ? pascal(s) : s;
};

// ---- types ---------------------------------------------------------------

const STRINGS = new Set(['DOMString', 'USVString', 'ByteString', 'CSSOMString']);
const NUMBERS = {
  byte: 'i8', octet: 'u8', short: 'i16', 'unsigned short': 'u16', long: 'i32', 'unsigned long': 'u32', 'long long': 'i64',
  'unsigned long long': 'u64', float: 'f32', 'unrestricted float': 'f32', double: 'f64', 'unrestricted double': 'f64',
};
const BUFFERS = new Set(['ArrayBuffer', 'SharedArrayBuffer', 'DataView', 'Int8Array', 'Int16Array', 'Int32Array', 'Uint8Array', 'Uint16Array', 'Uint32Array', 'Uint8ClampedArray', 'BigInt64Array', 'BigUint64Array', 'Float16Array', 'Float32Array', 'Float64Array', 'ArrayBufferView', 'BufferSource', 'AllowSharedBufferSource']);

/** `owned` is the type of a result or stored value, `arg` that of a parameter. */
function convert(type, uses, depth = 0) {
  const any = { owned: 'JsValue', arg: '&dyn ToJs' };
  if (depth > 8) return any;
  if (type.nullable) {
    const inner = convert({ ...type, nullable: false }, uses, depth + 1);
    if (inner.owned === 'JsValue') return inner;
    return { owned: `Option<${inner.owned}>`, arg: `Option<${inner.arg}>`, nullable: true };
  }
  if (type.union) return any;
  if (type.generic) {
    const [first] = type.idlType;
    switch (type.generic) {
      case 'Promise': return { owned: `Promise<${convert(first, uses, depth + 1).owned}>`, arg: '&dyn ToJs' };
      case 'sequence': case 'FrozenArray': case 'ObservableArray': case 'async_sequence': {
        const item = convert(first, uses, depth + 1);
        if (item.owned === 'JsValue') return { owned: 'Vec<JsValue>', arg: '&dyn ToJs' };
        return { owned: `Vec<${item.owned}>`, arg: `&[${item.arg === '&str' ? '&str' : item.owned}]` };
      }
      default: return { owned: 'JsObject', arg: '&dyn ToJs' };
    }
  }
  const name = type.idlType;
  if (STRINGS.has(name)) return { owned: 'String', arg: '&str' };
  if (NUMBERS[name]) return { owned: NUMBERS[name], arg: NUMBERS[name] };
  if (name === 'boolean') return { owned: 'bool', arg: 'bool' };
  if (name === 'undefined') return { owned: '()', arg: '()' };
  if (BUFFERS.has(name)) return { owned: 'JsObject', arg: '&dyn ToJs' };
  const known = types.get(name);
  switch (known?.kind) {
    case 'typedef': return convert({ ...known.def.idlType, nullable: known.def.idlType.nullable }, uses, depth + 1);
    case 'callback': case 'callback interface': return { owned: 'JsValue', arg: '&Callback', callback: true };
    case 'interface': case 'dictionary':
      uses.add(known.spec);
      return { owned: typeName(name), arg: `&${typeName(name)}` };
    case 'enum':
      uses.add(known.spec);
      return { owned: typeName(name), arg: typeName(name) };
    default: return any; // `any`, `object`, `bigint`, or something left out
  }
}

// ---- write ---------------------------------------------------------------

const output = new Map(); // spec -> [lines]
const needs = new Map(); // spec -> Set of specs
const line = (spec, text) => {
  if (!output.has(spec)) output.set(spec, []);
  output.get(spec).push(text);
};
const need = (spec, others) => {
  if (!needs.has(spec)) needs.set(spec, new Set());
  for (const o of others) if (o !== spec) needs.get(spec).add(o);
};

const taken = new Map(); // type -> Set of Rust method names
const claim = (type, name) => {
  if (!taken.has(type)) taken.set(type, new Set(['js', 'wrap', 'cast', 'deref', 'clone', 'to_js', 'from_js']));
  const names = taken.get(type);
  if (names.has(name)) return false;
  names.add(name);
  return true;
};

/** Parameters and the tuple that passes them on. */
function parameters(args, uses) {
  const params = [];
  const values = [];
  const names = new Set();
  for (const arg of args) {
    let name = ident(arg.name);
    while (names.has(name)) name += '_';
    names.add(name);
    const type = convert(arg.idlType, uses);
    if (arg.variadic) {
      params.push(`${name}: &[${type.arg}]`);
      values.push(`Spread(${name})`);
    } else if (arg.optional) {
      const optional = type.arg.startsWith('Option<') ? type.arg : `Option<${type.arg}>`;
      params.push(`${name}: ${optional}`);
      values.push(`Opt(${name})`);
    } else {
      params.push(`${name}: ${type.arg}`);
      values.push(name);
    }
  }
  return { params: params.join(', '), tuple: values.length === 1 ? `(${values[0]},)` : `(${values.join(', ')})` };
}

/** `draw_image`, then `draw_image_with_dw_and_dh` for another signature. */
function overloadName(type, base, args, first) {
  if (claim(type, base)) return base;
  const fresh = args.filter((a) => !first?.some((f) => f.name === a.name)).map((a) => snake(a.name));
  const long = fresh.length && fresh.length <= 3 ? `${base}_with_${fresh.join('_and_')}` : `${base}_with_${args.length}_args`;
  for (let name = long, i = 2; ; name = `${long}_${i++}`) if (claim(type, name)) return name;
}

const seen = new Set();

function interfaceGroup({ target, spec, members }) {
  const info = types.get(target);
  if (!info) {
    stat(spec).skipped += members.length; // an extension of something left out
    return;
  }
  const rust = typeName(target);
  const isNamespace = info.kind === 'namespace';
  const isGlobal = info.def.extAttrs.some((a) => a.name === 'Global');
  const uses = new Set([info.spec]);
  const body = [];
  const emit = (text) => {
    body.push(`    ${text}`);
    stat(spec).members++;
  };
  const firsts = new Map();

  for (const member of members) {
    const key = `${target}.${member.type}.${member.name}.${JSON.stringify(member.arguments?.map((a) => [a.name, a.idlType.idlType, a.optional]) ?? '')}`;
    if (member.type !== 'iterable' && seen.has(key)) continue; // repeated in a later draft
    seen.add(key);
    const reasons = member.name || member.type === 'constructor' ? skipMember(target, member) : {};
    if (reasons.all) {
      skip(spec, `${target}.${member.name}`, reasons.all);
      continue;
    }
    const js = JSON.stringify(member.name ?? '');
    const isStatic = isNamespace || member.special === 'static';
    const self = isStatic ? `named("${target}")?` : 'self.js()';
    const receiver = isStatic ? '' : '&self';
    const list = (params) => [receiver, params].filter(Boolean).join(', ');

    switch (member.type) {
      case 'const': {
        const type = convert(member.idlType, uses).owned;
        const { value } = member.value;
        if (claim(target, member.name)) emit(`pub const ${member.name}: ${type} = ${type[0] === 'f' && !/[.e]/.test(value) ? `${value}.0` : value};`);
        break;
      }
      case 'attribute': {
        const type = convert(member.idlType, uses);
        if (type.callback && member.name.startsWith('on')) {
          stat(spec).skipped++;
          break;
        }
        const name = ident(member.name);
        if (claim(target, name)) emit(`pub fn ${name}(${receiver}) -> Fallible<${type.owned}> { ${self}.get_as(${js}) }`);
        if (member.special === 'inherit' || member.readonly) break;
        if (reasons.setter) skip(spec, `${target}.${member.name} =`, reasons.setter);
        else if (claim(target, `set_${snake(member.name)}`)) {
          body.push(`    pub fn set_${snake(member.name)}(${list(`value: ${type.arg}`)}) -> Fallible<()> { ${self}.set(${js}, value) }`);
        }
        break;
      }
      case 'constructor':
      case 'operation': {
        const args = member.arguments;
        if (args.length > MAX_ARGS) {
          skip(spec, `${target}.${member.name}`, 'obsolete; it has more arguments than the bindings support');
          break;
        }
        const { params, tuple } = parameters(args, uses);
        if (member.type === 'constructor') {
          const name = overloadName(target, 'new', args, firsts.get('new'));
          if (name === 'new') firsts.set('new', args);
          emit(`pub fn ${name}(${params}) -> Fallible<Self> { js::global().construct("${target}", ${tuple}).map(Self::wrap) }`);
          break;
        }
        const result = member.idlType ? convert(member.idlType, uses).owned : '()';
        if (!member.name) {
          // Unnamed: `list[0]`, `storage["key"]`.
          const byIndex = args[0]?.idlType.idlType === 'unsigned long';
          const key = ident(args[0]?.name ?? '');
          if (member.special === 'getter' && claim(target, byIndex ? 'at' : 'named')) {
            const optional = result.startsWith('Option<') || result === 'JsValue' ? result : `Option<${result}>`;
            emit(`pub fn ${byIndex ? 'at' : 'named'}(&self, ${key}: ${byIndex ? 'u32' : '&str'}) -> Fallible<${optional}> { self.js().get_key(${key})?.to() }`);
          } else if (member.special === 'setter' && claim(target, byIndex ? 'set_at' : 'set_named')) {
            emit(`pub fn ${byIndex ? 'set_at' : 'set_named'}(&self, ${params}) -> Fallible<()> { self.js().set_key(${ident(args[0].name)}, ${ident(args[1].name)}) }`);
          } else if (member.special === 'deleter' && claim(target, 'delete_named')) {
            emit(`pub fn delete_named(&self, ${params}) -> Fallible<()> { self.js().delete_key(${key}) }`);
          } else if (member.special === 'stringifier' && claim(target, 'to_js_string')) {
            emit('pub fn to_js_string(&self) -> Fallible<String> { self.js().call_as("toString", ()) }');
          }
          break;
        }
        const name = overloadName(target, ident(member.name), args, firsts.get(member.name));
        if (!firsts.has(member.name)) firsts.set(member.name, args);
        const call = result === '()' ? 'run' : 'call_as';
        emit(`pub fn ${name}(${list(params)}) -> Fallible<${result}> { ${self}.${call}(${js}, ${tuple}) }`);
        break;
      }
      case 'iterable': {
        const pair = member.idlType.length === 2;
        const item = pair || member.async ? 'JsValue' : convert(member.idlType[0], uses).owned;
        if (!member.async && claim(target, 'to_vec')) emit(`pub fn to_vec(&self) -> Fallible<Vec<${item}>> { named("Array")?.call_as("from", (self.js(),)) }`);
        else if (member.async && claim(target, 'values')) emit('pub fn values(&self) -> Fallible<JsObject> { self.js().call_as("values", ()) }');
        break;
      }
      case 'maplike':
      case 'setlike': {
        const [k, v] = member.idlType.map((t) => convert(t, uses));
        if (claim(target, 'size')) emit('pub fn size(&self) -> Fallible<u32> { self.js().get_as("size") }');
        if (claim(target, 'has')) emit(`pub fn has(&self, key: ${k.arg}) -> Fallible<bool> { self.js().call_as("has", (key,)) }`);
        if (v && claim(target, 'get')) emit(`pub fn get(&self, key: ${k.arg}) -> Fallible<Option<${v.owned}>> { self.js().call_as("get", (key,)) }`);
        if (claim(target, 'to_vec')) emit(`pub fn to_vec(&self) -> Fallible<Vec<${v ? 'JsValue' : k.owned}>> { named("Array")?.call_as("from", (self.js(),)) }`);
        if (!member.readonly) {
          if (v && claim(target, 'set')) emit(`pub fn set(&self, key: ${k.arg}, value: ${v.arg}) -> Fallible<()> { self.js().run("set", (key, value)) }`);
          if (!v && claim(target, 'add')) emit(`pub fn add(&self, value: ${k.arg}) -> Fallible<()> { self.js().run("add", (value,)) }`);
          if (claim(target, 'delete')) emit(`pub fn delete(&self, key: ${k.arg}) -> Fallible<bool> { self.js().call_as("delete", (key,)) }`);
          if (claim(target, 'clear')) emit('pub fn clear(&self) -> Fallible<()> { self.js().run("clear", ()) }');
        }
        break;
      }
    }
  }
  if (isGlobal && !isNamespace && claim(target, 'current')) {
    body.push('    /// The global object, if this is the kind of page or worker it is.');
    body.push('    pub fn current() -> Option<Self> { Self::cast(&js::global()) }');
  }
  if (body.length) line(spec, `impl ${rust} {\n${body.join('\n')}\n}`);
  need(spec, uses);
}

// Definitions.
for (const [name, { kind, spec, def }] of types) {
  const rust = typeName(name);
  if (kind === 'interface') {
    const parent = types.get(def.inheritance);
    if (parent) need(spec, [parent.spec]);
    line(spec, `interface!(${rust}, "${name}"${parent ? `, ${typeName(def.inheritance)}` : ''});`);
  } else if (kind === 'namespace') line(spec, `pub struct ${rust};`);
  else if (kind === 'dictionary') line(spec, `dictionary!(${rust});`);
  else if (kind === 'enum') {
    const used = new Set();
    const variants = def.values.map(({ value }) => {
      let v = pascal(value);
      while (used.has(v)) v += '_';
      used.add(v);
      return `${v} = ${JSON.stringify(value)}`;
    });
    line(spec, `enumeration!(${rust} { ${variants.join(', ')} });`);
  }
}

// Members. Dictionaries repeat those of their ancestors.
const dictionaries = new Map();
const extensions = new Set(); // specifications that add to dictionaries of others
for (const group of groups) {
  const kind = types.get(group.target)?.kind;
  if (kind === 'dictionary') {
    if (!dictionaries.has(group.target)) dictionaries.set(group.target, []);
    dictionaries.get(group.target).push(group);
  } else interfaceGroup(group);
}
for (const name of [...types.keys()].filter((n) => types.get(n).kind === 'dictionary')) {
  const { spec: home } = types.get(name);
  const chain = [];
  for (let n = name; n && types.has(n); n = types.get(n).def.inheritance) chain.push(n);
  const done = new Set();
  const required = [];
  const byspec = new Map();
  const names = new Set(chain.flatMap((a) => (dictionaries.get(a) ?? []).flatMap((g) => g.members.map((m) => ident(m.name)))));
  for (const ancestor of chain) {
    for (const { spec, members } of dictionaries.get(ancestor) ?? []) {
      for (const member of members) {
        if (done.has(member.name)) continue;
        done.add(member.name);
        // Only what belongs to the home of an ancestor is always available.
        const where = spec === types.get(ancestor).spec ? home : spec;
        if (!byspec.has(where)) byspec.set(where, []);
        const uses = new Set();
        const type = convert(member.idlType, uses);
        need(where, uses);
        const field = ident(member.name);
        const key = JSON.stringify(member.name);
        const stored = type.owned === 'String' ? ['impl Into<String>', 'value.into()']
          : type.callback ? ['&Callback', 'value.clone()']
          : type.owned === 'JsValue' || type.arg === '&dyn ToJs' ? ["impl ToJs + 'static", 'value']
          : [type.owned.replace(/^Option<(.*)>$/, '$1'), 'value'];
        if (member.required && where === home) required.push({ field, stored });
        byspec.get(where).push(`    pub fn ${field}(mut self, value: ${stored[0]}) -> Self { self.0.set(${key}, ${stored[1]}); self }`);
        // `credBlob` is read by `get_cred_blob`, unless there is a `getCredBlob`.
        const getter = names.has(`get_${snake(member.name)}`) ? `read_${snake(member.name)}` : `get_${snake(member.name)}`;
        byspec.get(where).push(`    pub fn ${getter}(&self) -> Fallible<Option<${type.owned.replace(/^Option<(.*)>$/, '$1')}>> { self.0.get(${key}) }`);
        if (ancestor === name) stat(spec).members++;
      }
    }
  }
  const rust = typeName(name);
  const params = required.map(({ field, stored }) => `${field}: ${stored[0]}`).join(', ');
  // `new` is also a possible field name, but no standard uses it.
  line(home, `impl ${rust} {\n    pub fn new(${params}) -> Self { ${rust}(Fields::default())${required.map(({ field }) => `.${field}(${field})`).join('')} }\n${(byspec.get(home) ?? []).join('\n')}\n}`);
  byspec.delete(home);
  for (const spec of byspec.keys()) extensions.add(spec);
  for (const [spec, lines] of byspec) line(home, `#[cfg(feature = "${feature(spec)}")]\nimpl ${rust} {\n${lines.join('\n')}\n}`);
}

// ---- files ---------------------------------------------------------------

const specs = [...output.keys()].sort((a, b) => feature(a).localeCompare(feature(b)));
const dir = join(CRATE, 'src', 'generated');
await rm(dir, { recursive: true, force: true });
await mkdir(dir, { recursive: true });
const HEADER = '// Generated by tools/bindings.mjs. Do not edit.\n';
await writeFile(join(dir, 'mod.rs'), HEADER + specs.map((s) => `#[cfg(feature = "${feature(s)}")] mod ${file(s)};\n#[cfg(feature = "${feature(s)}")] pub use ${file(s)}::*;`).join('\n') + '\n');
for (const spec of specs) await writeFile(join(dir, `${file(spec)}.rs`), `${HEADER}use super::*;\nuse crate::support::*;\n\n${output.get(spec).join('\n')}\n`);

const named = [...new Set([...specs, ...extensions])].sort((a, b) => feature(a).localeCompare(feature(b)));
const available = new Set(named);
const features = named.map((s) => `${JSON.stringify(feature(s))} = [${[...(needs.get(s) ?? [])].filter((n) => available.has(n)).map(feature).sort().map((n) => JSON.stringify(n)).join(', ')}]`);
await writeFile(join(CRATE, 'Cargo.toml'), `# Generated by tools/bindings.mjs. Do not edit.
[package]
name = "super-crunch-ui-api"
description = "Typed bindings for browser APIs, generated from WebIDL, for super-crunch-ui"
version.workspace = true
edition.workspace = true

[dependencies]
super-crunch-ui.workspace = true

[features]
# One per web standard, named as in https://github.com/w3c/webref. Each enables
# the others whose types it uses.
all = [${named.map((s) => JSON.stringify(feature(s))).join(', ')}]
${features.join('\n')}
`);

// ---- report --------------------------------------------------------------

const total = { types: 0, members: 0, skipped: 0 };
for (const s of stats.values()) for (const k of Object.keys(total)) total[k] += s[k];
const reasons = new Map();
for (const { what, why } of skipped) {
  if (!reasons.has(why)) reasons.set(why, new Set());
  reasons.get(why).add(what);
}
const short = (set) => {
  const list = [...set].map((w) => `\`${w}\``);
  return list.length > 12 ? `${list.slice(0, 12).join(', ')} and ${list.length - 12} more` : list.join(', ');
};
const covered = [...stats].filter(([spec]) => !SPECS[spec]).sort(([a], [b]) => feature(a).localeCompare(feature(b)));
const report = `Generated from ${stats.size} web standards. The bindings have **${total.types} types and ${total.members} members**; ${total.skipped} definitions are left out on purpose.

### Left out, and what to use instead

| standard | instead |
|---|---|
${Object.entries(SPECS).filter(([s]) => stats.has(s)).map(([s, why]) => `| ${s} | ${why} |`).join('\n')}

| types and members | instead |
|---|---|
${[...reasons].map(([why, set]) => `| ${short(set)} | ${why} |`).join('\n')}
| \`onclick\` and all other \`on...\` attributes | ${HANDLER} |

### Covered

Every line is a Cargo feature of \`super-crunch-ui-api\`. Being listed says that the bindings exist, not that all browsers implement the standard: check with \`has("...")\`.

| feature | types | members | left out |
|---|--:|--:|--:|
${covered.map(([s, n]) => `| ${feature(s)} | ${n.types} | ${n.members} | ${n.skipped} |`).join('\n')}
`;
const doc = join(ROOT, 'docs', 'BROWSER_APIS.md');
const marker = '<!-- coverage: generated by `npm run bindings`, do not edit below -->';
const text = await readFile(doc, 'utf8').catch(() => `${marker}\n`);
await mkdir(join(ROOT, 'docs'), { recursive: true });
await writeFile(doc, `${text.slice(0, text.indexOf(marker))}${marker}\n\n${report}`);
const lines = [...output.values()].flat().join('\n').split('\n').length;
console.log(`${named.length} features, ${total.types} types, ${total.members} members, ${total.skipped} left out, ${lines} lines`);
