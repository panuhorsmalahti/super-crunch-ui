//! Development only: the DOM as wasm believes it to be.
//!
//! The mirror interprets the same op stream as the JS runtime, independently of
//! it. JS then compares the two node by node, which catches runtime bugs,
//! outside interference, and places where a browser does not do what the ops
//! literally say.

use crate::proto::{self, op, tmpl};
use std::collections::BTreeMap;

type Id = usize;

#[derive(Clone, Default)]
enum Content {
    #[default]
    Fragment,
    Text(String),
    Element {
        ns: u32,
        tag: String,
        attrs: BTreeMap<String, String>,
    },
}

#[derive(Clone, Default)]
struct MNode {
    content: Content,
    /// The framework id, if the node is bound.
    id: Option<u32>,
    parent: Option<Id>,
    children: Vec<Id>,
    strings: BTreeMap<String, String>,
    bools: BTreeMap<String, bool>,
    styles: BTreeMap<String, String>,
    listeners: BTreeMap<String, u32>,
    opaque: bool,
    /// On the free list.
    unused: bool,
}

struct MTemplate {
    root: Id,
    bound: Vec<Id>,
}

pub(crate) struct Mirror {
    nodes: Vec<MNode>,
    free: Vec<Id>,
    by_id: Vec<Option<Id>>,
    names: Vec<String>,
    templates: Vec<Option<MTemplate>>,
}

struct Reader<'a> {
    ops: &'a [u32],
    at: usize,
    strings: &'a str,
}

impl<'a> Reader<'a> {
    fn word(&mut self) -> u32 {
        self.at += 1;
        self.ops[self.at - 1]
    }
    fn text(&mut self) -> &'a str {
        let units = self.word() as usize;
        let mut seen = 0;
        let end = self
            .strings
            .char_indices()
            .find(|&(_, c)| {
                let done = seen >= units;
                seen += c.len_utf16();
                done
            })
            .map_or(self.strings.len(), |(i, _)| i);
        let (text, rest) = self.strings.split_at(end);
        self.strings = rest;
        text
    }
}

/// Step over one queued value.
fn skip_value(r: &mut Reader) {
    use proto::value::*;
    match r.word() {
        INT | OBJECT | CALLBACK | NODE => r.at += 1,
        NUMBER | BIGINT | STATIC => r.at += 2,
        STRING => {
            r.text();
        }
        TYPED => {
            r.at += 1;
            r.at += (r.word() as usize).div_ceil(4);
        }
        // Their elements follow as values of their own.
        ARRAY | RECORD => r.at += 1,
        _ => {}
    }
}

impl Mirror {
    pub(crate) const fn new() -> Self {
        Mirror { nodes: Vec::new(), free: Vec::new(), by_id: Vec::new(), names: Vec::new(), templates: Vec::new() }
    }

    fn add(&mut self, node: MNode) -> Id {
        if let Some(id) = self.free.pop() {
            self.nodes[id] = node;
            return id;
        }
        self.nodes.push(node);
        self.nodes.len() - 1
    }

    fn bind(&mut self, id: u32, node: Id) {
        let i = id as usize;
        if self.by_id.len() <= i {
            self.by_id.resize(i + 1, None);
        }
        assert!(self.by_id[i].is_none(), "mirror: node id {id} is already in use");
        self.by_id[i] = Some(node);
        self.nodes[node].id = Some(id);
    }

    fn get(&self, id: u32) -> Id {
        self.by_id.get(id as usize).copied().flatten().unwrap_or_else(|| panic!("mirror: op refers to unknown node {id}"))
    }

    fn node(&mut self, id: u32) -> &mut MNode {
        let i = self.get(id);
        &mut self.nodes[i]
    }

    fn attrs(&mut self, id: u32) -> &mut BTreeMap<String, String> {
        match &mut self.node(id).content {
            Content::Element { attrs, .. } => attrs,
            _ => panic!("mirror: node {id} is not an element"),
        }
    }

    fn position(&self, node: Id) -> (Id, usize) {
        let parent = self.nodes[node].parent.expect("mirror: node has no parent");
        let at = self.nodes[parent].children.iter().position(|&c| c == node);
        (parent, at.expect("mirror: broken parent link"))
    }

    fn unlink(&mut self, node: Id) {
        if self.nodes[node].parent.is_some() {
            let (parent, at) = self.position(node);
            self.nodes[parent].children.remove(at);
            self.nodes[node].parent = None;
        }
    }

    fn insert(&mut self, node: Id, before: Id) {
        let moved = if matches!(self.nodes[node].content, Content::Fragment) {
            std::mem::take(&mut self.nodes[node].children)
        } else {
            self.unlink(node);
            vec![node]
        };
        let (parent, at) = self.position(before);
        for &child in &moved {
            self.nodes[child].parent = Some(parent);
        }
        self.nodes[parent].children.splice(at..at, moved);
    }

    fn range(&self, first: u32, last: u32) -> Vec<Id> {
        let (parent, from) = self.position(self.get(first));
        let (last_parent, to) = self.position(self.get(last));
        assert!(parent == last_parent && from <= to, "mirror: bad range {first}..{last}");
        self.nodes[parent].children[from..=to].to_vec()
    }

    fn copy(&mut self, node: Id, parent: Option<Id>, map: &mut Vec<(Id, Id)>) -> Id {
        let mut new = self.nodes[node].clone();
        let children = std::mem::take(&mut new.children);
        new.parent = parent;
        new.id = None;
        let id = self.add(new);
        map.push((node, id));
        let children = children.into_iter().map(|c| self.copy(c, Some(id), map)).collect();
        self.nodes[id].children = children;
        id
    }

    /// Drop a detached tree, unless some node in it is still referred to.
    fn collect(&mut self, node: Id) {
        let mut top = node;
        while let Some(parent) = self.nodes[top].parent {
            top = parent;
        }
        let mut all = vec![top];
        let mut i = 0;
        while i < all.len() {
            let n = &self.nodes[all[i]];
            if n.id.is_some() {
                return;
            }
            all.extend(&n.children);
            i += 1;
        }
        for id in all {
            self.nodes[id] = MNode { unused: true, ..Default::default() };
            self.free.push(id);
        }
    }

    fn define(&mut self, r: &mut Reader) -> MTemplate {
        let words = r.word() as usize;
        let end = r.at + words;
        let mut stack: Vec<Id> = Vec::new();
        let mut bound = Vec::new();
        let mut root = None;
        while r.at < end {
            let content = match r.word() {
                tmpl::OPEN => {
                    let ns = r.word();
                    Content::Element { ns, tag: r.text().into(), attrs: BTreeMap::new() }
                }
                tmpl::ATTR => {
                    let (name, value) = (r.text().to_string(), r.text().to_string());
                    let Content::Element { attrs, .. } = &mut self.nodes[*stack.last().unwrap()].content else {
                        panic!("mirror: attribute outside an element")
                    };
                    attrs.insert(name, value);
                    continue;
                }
                tmpl::BIND => {
                    bound.push(*stack.last().unwrap());
                    continue;
                }
                tmpl::CLOSE => {
                    stack.pop();
                    continue;
                }
                tmpl::TEXT => Content::Text(r.text().into()),
                tmpl::HOLE => {
                    bound.push(usize::MAX); // patched below
                    Content::Text(String::new())
                }
                tmpl::FRAGMENT => Content::Fragment,
                other => panic!("mirror: unknown template word {other}"),
            };
            let open = !matches!(content, Content::Text(_));
            let parent = stack.last().copied();
            let node = self.add(MNode { content, parent, ..Default::default() });
            if let Some(b) = bound.last_mut().filter(|b| **b == usize::MAX) {
                *b = node;
            }
            if let Some(p) = parent {
                self.nodes[p].children.push(node);
            }
            root.get_or_insert(node);
            if open {
                stack.push(node);
            }
        }
        MTemplate { root: root.expect("mirror: empty template"), bound }
    }

    pub(crate) fn apply(&mut self, ops: &[u32], strings: &[u8]) {
        if self.nodes.is_empty() {
            let tag = String::new();
            let root = self.add(MNode {
                content: Content::Element { ns: 0, tag, attrs: BTreeMap::new() },
                ..Default::default()
            });
            let anchor = self.add(MNode {
                content: Content::Text(String::new()),
                parent: Some(root),
                ..Default::default()
            });
            self.nodes[root].children.push(anchor);
            self.bind(proto::ROOT, root);
            self.bind(proto::ROOT_ANCHOR, anchor);
        }
        let strings = std::str::from_utf8(strings).expect("mirror: string heap is not UTF-8");
        let mut r = Reader { ops, at: 0, strings };
        while r.at < ops.len() {
            match r.word() {
                op::DEF_NAME => {
                    let id = r.word() as usize;
                    if self.names.len() <= id {
                        self.names.resize(id + 1, String::new());
                    }
                    self.names[id] = r.text().into();
                }
                op::DEF_TEMPLATE => {
                    let id = r.word() as usize;
                    let template = self.define(&mut r);
                    if self.templates.len() <= id {
                        self.templates.resize_with(id + 1, || None);
                    }
                    self.templates[id] = Some(template);
                }
                op::CLONE => {
                    let template = self.templates[r.word() as usize].as_ref().expect("mirror: unknown template");
                    let (root, bound) = (template.root, template.bound.clone());
                    let base = r.word();
                    let mut map = Vec::new();
                    self.copy(root, None, &mut map);
                    for (i, original) in bound.iter().enumerate() {
                        let copy = map.iter().find(|(from, _)| from == original).unwrap().1;
                        self.bind(base + i as u32, copy);
                    }
                }
                op::SET_TEXT => {
                    let id = r.word();
                    let text = r.text().to_string();
                    let node = self.node(id);
                    assert!(matches!(node.content, Content::Text(_)), "mirror: node {id} is not text");
                    node.content = Content::Text(text);
                }
                op::SET_ATTR => {
                    let (id, name) = (r.word(), r.word() as usize);
                    let (name, value) = (self.names[name].clone(), r.text().to_string());
                    self.attrs(id).insert(name, value);
                }
                op::DEL_ATTR => {
                    let (id, name) = (r.word(), r.word() as usize);
                    let name = self.names[name].clone();
                    self.attrs(id).remove(&name);
                }
                op::SET_PROP_STR => {
                    let (id, name) = (r.word(), r.word() as usize);
                    let (name, value) = (self.names[name].clone(), r.text().to_string());
                    self.node(id).strings.insert(name, value);
                }
                op::SET_PROP_BOOL => {
                    let (id, name, on) = (r.word(), r.word() as usize, r.word() != 0);
                    let name = self.names[name].clone();
                    self.node(id).bools.insert(name, on);
                }
                op::TOGGLE_CLASS => {
                    let (id, name, on) = (r.word(), r.word() as usize, r.word() != 0);
                    let name = self.names[name].clone();
                    let attrs = self.attrs(id);
                    // What DOMTokenList does: normalize, and never create an
                    // empty attribute.
                    let mut classes: Vec<&str> = Vec::new();
                    for class in attrs.get("class").map_or("", |c| c).split_ascii_whitespace() {
                        if !classes.contains(&class) {
                            classes.push(class);
                        }
                    }
                    let had = classes.contains(&name.as_str());
                    if had != on {
                        if on {
                            classes.push(&name);
                        } else {
                            classes.retain(|c| *c != name);
                        }
                        let value = classes.join(" ");
                        attrs.insert("class".into(), value);
                    }
                }
                op::SET_STYLE => {
                    let (id, name) = (r.word(), r.word() as usize);
                    let (name, value) = (self.names[name].clone(), r.text().to_string());
                    let styles = &mut self.node(id).styles;
                    if value.is_empty() {
                        styles.remove(&name);
                    } else {
                        styles.insert(name, value);
                    }
                }
                op::LISTEN => {
                    let (id, name, handler) = (r.word(), r.word() as usize, r.word());
                    let name = self.names[name].clone();
                    self.node(id).listeners.insert(name, handler);
                }
                op::INSERT => {
                    let (node, before) = (self.get(r.word()), self.get(r.word()));
                    self.insert(node, before);
                }
                op::REMOVE => {
                    let node = self.get(r.word());
                    self.unlink(node);
                    self.collect(node);
                }
                op::MOVE_RANGE => {
                    let nodes = self.range(r.word(), r.word());
                    let before = self.get(r.word());
                    for node in nodes {
                        self.insert(node, before);
                    }
                }
                op::REMOVE_RANGE => {
                    for node in self.range(r.word(), r.word()) {
                        self.unlink(node);
                        self.collect(node);
                    }
                }
                op::CLEAR => {
                    let anchor = self.get(r.word());
                    let (parent, _) = self.position(anchor);
                    for node in std::mem::replace(&mut self.nodes[parent].children, vec![anchor]) {
                        if node != anchor {
                            self.nodes[node].parent = None;
                            self.collect(node);
                        }
                    }
                }
                op::FOCUS => {
                    let (id, _) = (r.word(), r.word());
                    self.get(id);
                }
                op::FREE => {
                    let (base, count) = (r.word(), r.word());
                    let nodes: Vec<Id> = (base..base + count).map(|id| self.get(id)).collect();
                    for (id, &node) in (base..).zip(&nodes) {
                        self.by_id[id as usize] = None;
                        self.nodes[node].id = None;
                    }
                    for node in nodes {
                        if !self.nodes[node].unused {
                            self.collect(node);
                        }
                    }
                }
                op::INVOKE => {
                    // Calls into JS leave the DOM alone, but use the string heap.
                    r.at += 4;
                    let end = r.word() as usize + r.at;
                    while r.at < end {
                        skip_value(&mut r);
                    }
                }
                op::RELEASE => r.at += 2,
                op::ONLY_CLASS => {
                    let (id, name, on) = (r.word(), r.word() as usize, r.word() != 0);
                    let value = if on { self.names[name].to_string() } else { String::new() };
                    self.attrs(id).insert("class".into(), value);
                }
                op::OPAQUE => {
                    let id = r.word();
                    self.node(id).opaque = true;
                }
                other => panic!("mirror: unknown op {other}"),
            }
        }
        assert!(r.strings.is_empty(), "mirror: string heap was not fully consumed");
    }

    /// The tree in the format `js/verify.js` reads: words and a string heap, in
    /// document order.
    pub(crate) fn serialize(&self) -> (Vec<u32>, Vec<u8>) {
        fn text(s: &str, out: &mut (Vec<u32>, Vec<u8>)) {
            out.0.push(crate::runtime::utf16_len(s.as_bytes()));
            out.1.extend_from_slice(s.as_bytes());
        }
        fn visit(m: &Mirror, id: Id, out: &mut (Vec<u32>, Vec<u8>)) {
            let node = &m.nodes[id];
            out.0.push(node.id.unwrap_or(u32::MAX));
            match &node.content {
                Content::Text(t) => {
                    out.0.push(3);
                    text(t, out);
                }
                Content::Fragment => unreachable!("fragments are never attached"),
                Content::Element { ns, tag, attrs } => {
                    out.0.extend([1, *ns]);
                    text(tag, out);
                    for map in [attrs, &node.strings, &node.styles] {
                        out.0.push(map.len() as u32);
                        for (name, value) in map {
                            text(name, out);
                            text(value, out);
                        }
                    }
                    out.0.push(node.bools.len() as u32);
                    for (name, on) in &node.bools {
                        text(name, out);
                        out.0.push(*on as u32);
                    }
                    out.0.push(node.listeners.len() as u32);
                    for (name, handler) in &node.listeners {
                        text(name, out);
                        out.0.push(*handler);
                    }
                    out.0.push(node.opaque as u32);
                    out.0.push(node.children.len() as u32);
                    for &child in &node.children {
                        visit(m, child, out);
                    }
                }
            }
        }
        let mut out = (Vec::new(), Vec::new());
        if !self.nodes.is_empty() {
            visit(self, self.get(proto::ROOT), &mut out);
        }
        out
    }

    /// The contents of the root as HTML-like text. Empty text nodes are skipped.
    pub(crate) fn html(&self) -> String {
        fn visit(m: &Mirror, id: Id, out: &mut String) {
            let node = &m.nodes[id];
            match &node.content {
                Content::Text(t) => out.push_str(t),
                Content::Fragment => {}
                Content::Element { tag, attrs, .. } => {
                    out.push_str(&format!("<{tag}"));
                    for (name, value) in attrs {
                        out.push_str(&format!(" {name}=\"{value}\""));
                    }
                    for (name, value) in &node.strings {
                        out.push_str(&format!(" .{name}=\"{value}\""));
                    }
                    for (name, value) in &node.bools {
                        out.push_str(&format!(" .{name}={value}"));
                    }
                    for (name, value) in &node.styles {
                        out.push_str(&format!(" {name}:{value}"));
                    }
                    out.push('>');
                    for &child in &node.children {
                        visit(m, child, out);
                    }
                    out.push_str(&format!("</{tag}>"));
                }
            }
        }
        let mut out = String::new();
        if !self.nodes.is_empty() {
            for &child in &self.nodes[self.get(proto::ROOT)].children {
                visit(self, child, &mut out);
            }
        }
        out
    }

    /// The handlers an event would reach, for the first element with this `id`
    /// attribute, innermost first.
    pub(crate) fn handlers(&self, element: &str, event: &str) -> Vec<u32> {
        let found = self.by_id.iter().flatten().copied().find(|&n| {
            matches!(&self.nodes[n].content, Content::Element { attrs, .. } if attrs.get("id").is_some_and(|v| v == element))
        });
        let mut node = Some(found.unwrap_or_else(|| panic!("no bound element with id {element:?}")));
        let mut out = Vec::new();
        while let Some(n) = node {
            out.extend(self.nodes[n].listeners.get(event));
            node = self.nodes[n].parent;
        }
        out
    }

    pub(crate) fn node_count(&self) -> usize {
        self.nodes.len() - self.free.len()
    }
}
