//! Static structure, extracted at compile time by `view!`.

use crate::proto::tmpl;
use crate::runtime::rt;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

/// Ids are handed out on first use. This is an atomic only because statics have
/// to be `Sync`; on wasm it compiles to a plain load.
struct LazyId(AtomicU32);

impl LazyId {
    fn get(&self, next: &AtomicU32) -> u32 {
        match self.0.load(Relaxed) {
            u32::MAX => {
                let id = next.fetch_add(1, Relaxed);
                match self.0.compare_exchange(u32::MAX, id, Relaxed, Relaxed) {
                    Ok(_) => id,
                    Err(existing) => existing,
                }
            }
            id => id,
        }
    }
}

/// An attribute, property, class or event name, sent to JS once.
pub struct Name {
    text: &'static str,
    id: LazyId,
}

impl Name {
    pub const fn new(text: &'static str) -> Self {
        Name { text, id: LazyId(AtomicU32::new(u32::MAX)) }
    }

    #[inline(never)]
    pub(crate) fn id(&self) -> u32 {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = self.id.get(&NEXT);
        rt(|r| r.name(id, self.text))
    }
}

pub enum Part {
    Open(u32, &'static str),
    Attr(&'static str, &'static str),
    Text(&'static str),
    Hole,
    Bind,
    Close,
    Fragment,
}

pub struct Template {
    parts: &'static [Part],
    bound: u32,
    id: LazyId,
}

impl Template {
    pub const fn new(parts: &'static [Part], bound: u32) -> Self {
        Template { parts, bound, id: LazyId(AtomicU32::new(u32::MAX)) }
    }

    /// Clone it and return the id of the root. The other bound nodes follow.
    #[inline(never)]
    pub fn instantiate(&self) -> u32 {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        let id = self.id.get(&NEXT);
        rt(|r| {
            r.clone_template(id, self.bound, |r| {
                for part in self.parts {
                    match *part {
                        Part::Open(ns, tag) => {
                            r.emit([tmpl::OPEN, ns]);
                            r.emit_str(tag);
                        }
                        Part::Attr(name, value) => {
                            r.emit([tmpl::ATTR]);
                            r.emit_str(name);
                            r.emit_str(value);
                        }
                        Part::Text(text) => {
                            r.emit([tmpl::TEXT]);
                            r.emit_str(text);
                        }
                        Part::Hole => r.emit([tmpl::HOLE]),
                        Part::Bind => r.emit([tmpl::BIND]),
                        Part::Close => r.emit([tmpl::CLOSE]),
                        Part::Fragment => r.emit([tmpl::FRAGMENT]),
                    }
                }
            })
        })
    }
}
