use crate::js::{self, JsObject};
use crate::{ReadSignal, Signal, signal};

/// The current location as state. Clicks on ordinary links to the same app are
/// handled here instead of loading a page.
#[derive(Clone, Copy)]
pub struct Router {
    path: Signal<String>,
    hash: bool,
    base: &'static str,
}

fn location() -> Option<JsObject> {
    js::global().get("location").ok()?.object().ok()
}

fn history() -> Option<JsObject> {
    js::global().get("history").ok()?.object().ok()
}

impl Router {
    /// Uses real paths below `base`, such as `""` or `"/app"`. The server has to
    /// answer all of them with the same page.
    pub fn new(base: &'static str) -> Self {
        Self::start(base, false)
    }

    /// Keeps the path after a `#`, which works on any static host and for files.
    pub fn hash() -> Self {
        Self::start("", true)
    }

    fn start(base: &'static str, hash: bool) -> Self {
        let router = Router { path: signal("/".into()), hash, base };
        router.read_location();
        js::global().on("popstate", move |_| router.read_location());
        js::global().on("click", move |event| {
            if let Some(to) = router.internal_link(&event) {
                let _ = event.run("preventDefault", ());
                router.navigate(&to);
            }
        });
        router
    }

    /// Path and query, starting with `/`.
    pub fn path(self) -> ReadSignal<String> {
        self.path.read_only()
    }

    /// A parameter from the query string.
    pub fn query(self, name: &str) -> Option<String> {
        self.path.with(|path| {
            let (_, query) = path.split_once('?')?;
            query.split('&').find_map(|pair| {
                let (key, value) = pair.split_once('=').unwrap_or((pair, ""));
                (decode(key, true) == name).then(|| decode(value, true))
            })
        })
    }

    pub fn navigate(self, to: &str) {
        self.go(to, "pushState");
        let _ = js::global().run("scrollTo", (0, 0));
    }

    /// Like [`navigate`](Self::navigate), without a new history entry.
    pub fn replace(self, to: &str) {
        self.go(to, "replaceState");
    }

    pub fn back(self) {
        if let Some(history) = history() {
            let _ = history.run("back", ());
        }
    }

    /// What to put in an `href` to link to `path`.
    pub fn href(self, path: &str) -> String {
        if self.hash { format!("#{path}") } else { format!("{}{path}", self.base) }
    }

    fn go(self, to: &str, method: &'static str) {
        if let Some(history) = history() {
            let _ = history.run(method, ((), "", self.href(to)));
        }
        self.path.set(to.into());
    }

    fn read_location(self) {
        let Some(location) = location() else { return };
        let part = |name| location.get_as::<String>(name).unwrap_or_default();
        let path = if self.hash {
            part("hash").trim_start_matches('#').to_string()
        } else {
            let path = part("pathname") + &part("search");
            path.strip_prefix(self.base).unwrap_or(&path).to_string()
        };
        self.path.set(if path.starts_with('/') { path } else { format!("/{path}") });
    }

    /// The target of a click, if it is a plain click on a link within the app.
    fn internal_link(self, event: &JsObject) -> Option<String> {
        let flag = |name| event.get_as::<bool>(name).unwrap_or(false);
        if flag("defaultPrevented") || flag("ctrlKey") || flag("metaKey") || flag("shiftKey") || flag("altKey") {
            return None;
        }
        if event.get_as::<i32>("button").ok()? != 0 {
            return None;
        }
        let target = event.get("target").ok()?.object().ok()?;
        let link = target.call_as::<Option<JsObject>>("closest", ("a[href]",)).ok()??;
        let attribute = |name: &str| link.call_as::<Option<String>>("getAttribute", (name,)).ok().flatten();
        if attribute("target").is_some_and(|t| t != "_self") || attribute("download").is_some() {
            return None;
        }
        let href = attribute("href")?;
        if self.hash {
            return href.strip_prefix('#').filter(|p| p.starts_with('/')).map(Into::into);
        }
        // Resolved by the browser, so relative links work too.
        let part = |name| link.get_as::<String>(name).unwrap_or_default();
        let same_page = || {
            let here = location()?;
            Some(!part("hash").is_empty() && here.get_as::<String>("pathname").ok()? == part("pathname"))
        };
        if part("origin") != location()?.get_as::<String>("origin").ok()? || same_page()? {
            return None;
        }
        let path = part("pathname") + &part("search");
        let path = path.strip_prefix(self.base)?;
        (path.is_empty() || path.starts_with(['/', '?'])).then(|| if path.starts_with('/') { path.into() } else { format!("/{path}") })
    }
}

/// The parts of a path matched by [`matches`].
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Params(Vec<(&'static str, String)>);

impl Params {
    pub fn get(&self, name: &str) -> Option<&str> {
        self.0.iter().find(|(k, _)| *k == name).map(|(_, v)| v.as_str())
    }
}

/// Match a path against a pattern such as `/users/:id` or `/files/*rest`.
pub fn matches(pattern: &'static str, path: &str) -> Option<Params> {
    let path = path.split(['?', '#']).next().unwrap_or("");
    let mut params = Params::default();
    let mut rest = path.trim_matches('/');
    for part in pattern.trim_matches('/').split('/') {
        if let Some(name) = part.strip_prefix('*') {
            params.0.push((name, decode(rest, false)));
            return Some(params);
        }
        let (segment, tail) = rest.split_once('/').unwrap_or((rest, ""));
        match part.strip_prefix(':') {
            Some(_) if segment.is_empty() => return None,
            Some(name) => params.0.push((name, decode(segment, false))),
            None if part != decode(segment, false) => return None,
            None => {}
        }
        rest = tail;
    }
    rest.is_empty().then_some(params)
}

/// Undo percent-encoding. In a query, `+` is a space.
fn decode(text: &str, query: bool) -> String {
    let mut out = Vec::with_capacity(text.len());
    let bytes = text.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        let hex = |at: usize| (bytes.get(at).copied()? as char).to_digit(16);
        match bytes[i] {
            b'%' => {
                if let (Some(hi), Some(lo)) = (hex(i + 1), hex(i + 2)) {
                    out.push((hi * 16 + lo) as u8);
                    i += 3;
                    continue;
                }
                out.push(b'%');
            }
            b'+' if query => out.push(b' '),
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn patterns() {
        let get = |pattern, path| matches(pattern, path).map(|p| p.0.into_iter().map(|(_, v)| v).collect::<Vec<_>>());
        assert_eq!(get("/", "/"), Some(vec![]));
        assert_eq!(get("/", "/x"), None);
        assert_eq!(get("/users/:id", "/users/7?tab=1"), Some(vec!["7".into()]));
        assert_eq!(get("/users/:id", "/users/"), None);
        assert_eq!(get("/users/:id", "/users/7/edit"), None);
        assert_eq!(get("/users/:id/edit", "/users/%C3%A9%20x/edit"), Some(vec!["é x".into()]));
        assert_eq!(get("/files/*path", "/files/a/b%2Fc"), Some(vec!["a/b/c".into()]));
        assert_eq!(matches("/a/:x", "/a/1").unwrap().get("x"), Some("1"));
    }

    #[test]
    fn decoding_is_forgiving() {
        assert_eq!(decode("100%", false), "100%");
        assert_eq!(decode("%zz+a", true), "%zz a");
        assert_eq!(decode("a+b", false), "a+b");
    }
}
