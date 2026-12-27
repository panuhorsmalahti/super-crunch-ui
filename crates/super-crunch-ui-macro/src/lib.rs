//! The `view!` macro. It splits markup into a static template, which JS clones
//! in one go, and code that fills in the dynamic parts.

use proc_macro2::{Span, TokenStream};
use quote::{quote, quote_spanned};
use syn::ext::IdentExt;
use syn::parse::{Parse, ParseStream};
use syn::{Expr, Ident, LitStr, Token, braced};

/// Build DOM nodes from HTML-like markup.
///
/// ```text
/// view! {
///     <li class="todo" class:done={move || done.get()}>
///         <input type="checkbox" bind:checked={done}/>
///         <span on:dblclick={move |_| edit()}>{title}</span>
///     </li>
/// }
/// ```
///
/// * `"text"` is static text, `{expr}` any `Child`: text, numbers, views,
///   `Option`s, `each(..)`, signals, or a closure, which is re-run when a signal
///   it read changes.
/// * `name="text"` is a static attribute, `name={expr}` a dynamic one.
/// * `class:name={bool}`, `style:name={value}`, `prop:name={value}`.
/// * `on:event={handler}`, `bind:value={signal}`, `bind:checked={signal}`,
///   `ref={node_ref}`.
/// * `opaque`: the contents belong to other code, such as a map widget.
#[proc_macro]
pub fn view(input: proc_macro::TokenStream) -> proc_macro::TokenStream {
    let Markup(nodes) = syn::parse_macro_input!(input as Markup);
    generate(nodes).unwrap_or_else(|e| e.to_compile_error()).into()
}

struct Markup(Vec<Node>);

enum Node {
    Element(Element),
    Text(LitStr),
    Hole(TokenStream, Span),
}

struct Element {
    tag: String,
    span: Span,
    attrs: Vec<Attr>,
    children: Vec<Node>,
}

struct Attr {
    /// `on` in `on:click`.
    prefix: Option<String>,
    name: String,
    span: Span,
    value: AttrValue,
}

enum AttrValue {
    Static(String),
    Dynamic(TokenStream),
}

impl Parse for Markup {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let mut nodes = Vec::new();
        while !input.is_empty() {
            nodes.push(input.parse()?);
        }
        Ok(Markup(nodes))
    }
}

/// `data-id`, `type`, `my-element`, `--custom-property`.
fn parse_name(input: ParseStream) -> syn::Result<(String, Span)> {
    let mut name = String::new();
    while input.peek(Token![-]) {
        input.parse::<Token![-]>()?;
        name.push('-');
    }
    let first = input.call(Ident::parse_any)?;
    name.push_str(&first.unraw().to_string());
    while input.peek(Token![-]) {
        input.parse::<Token![-]>()?;
        name.push('-');
        if input.peek(syn::LitInt) {
            name.push_str(&input.parse::<syn::LitInt>()?.to_string());
        } else {
            name.push_str(&input.call(Ident::parse_any)?.unraw().to_string());
        }
    }
    Ok((name, first.span()))
}

fn parse_block(input: ParseStream) -> syn::Result<(TokenStream, Span)> {
    let content;
    let brace = braced!(content in input);
    let span = brace.span.join();
    if content.is_empty() {
        return Err(syn::Error::new(span, "expected an expression"));
    }
    // A lone expression keeps better error locations and avoids extra braces.
    let fork = content.fork();
    if fork.parse::<Expr>().is_ok() && fork.is_empty() {
        let expr: Expr = content.parse()?;
        return Ok((quote!(#expr), span));
    }
    let tokens: TokenStream = content.parse()?;
    Ok((quote_spanned!(span=> { #tokens }), span))
}

impl Parse for Node {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        if input.peek(LitStr) {
            return Ok(Node::Text(input.parse()?));
        }
        if input.peek(syn::token::Brace) {
            let (tokens, span) = parse_block(input)?;
            return Ok(Node::Hole(tokens, span));
        }
        if !input.peek(Token![<]) {
            return Err(input.error("expected `<element>`, `\"text\"` or `{expression}`"));
        }
        input.parse::<Token![<]>()?;
        let (tag, span) = parse_name(input)?;
        let mut attrs = Vec::new();
        while !input.peek(Token![>]) && !input.peek(Token![/]) {
            attrs.push(input.parse()?);
        }
        let mut children = Vec::new();
        if input.peek(Token![/]) {
            input.parse::<Token![/]>()?;
            input.parse::<Token![>]>()?;
        } else {
            input.parse::<Token![>]>()?;
            while !(input.peek(Token![<]) && input.peek2(Token![/])) {
                if input.is_empty() {
                    return Err(syn::Error::new(span, format!("`<{tag}>` is never closed")));
                }
                children.push(input.parse()?);
            }
            input.parse::<Token![<]>()?;
            input.parse::<Token![/]>()?;
            let (close, close_span) = parse_name(input)?;
            if close != tag {
                return Err(syn::Error::new(close_span, format!("expected `</{tag}>`, found `</{close}>`")));
            }
            input.parse::<Token![>]>()?;
        }
        Ok(Node::Element(Element { tag, span, attrs, children }))
    }
}

impl Parse for Attr {
    fn parse(input: ParseStream) -> syn::Result<Self> {
        let (mut name, span) = parse_name(input)?;
        let mut prefix = None;
        if input.peek(Token![:]) {
            input.parse::<Token![:]>()?;
            let (rest, _) = parse_name(input)?;
            prefix = Some(std::mem::replace(&mut name, rest));
        }
        let value = if input.peek(Token![=]) {
            input.parse::<Token![=]>()?;
            if input.peek(syn::token::Brace) {
                AttrValue::Dynamic(parse_block(input)?.0)
            } else {
                match input.parse::<syn::Lit>()? {
                    syn::Lit::Str(s) => AttrValue::Static(s.value()),
                    syn::Lit::Int(n) => AttrValue::Static(n.to_string()),
                    syn::Lit::Float(n) => AttrValue::Static(n.to_string()),
                    other => return Err(syn::Error::new(other.span(), "write this value as `{expression}`")),
                }
            }
        } else {
            AttrValue::Static(String::new())
        };
        Ok(Attr { prefix, name, span, value })
    }
}

/// SVG elements whose name does not also exist in HTML, so that a component can
/// return part of a drawing.
const SVG_ONLY: &[&str] = &[
    "svg", "g", "path", "circle", "rect", "line", "polyline", "polygon", "ellipse", "text", "tspan", "textPath",
    "defs", "use", "symbol", "marker", "mask", "pattern", "clipPath", "linearGradient", "radialGradient", "stop",
    "filter", "foreignObject", "animate", "animateTransform",
];

#[derive(Default)]
struct Gen {
    parts: Vec<TokenStream>,
    bound: u32,
    code: Vec<TokenStream>,
    /// Variables holding the bindings that the view's effect evaluates.
    dynamic: Vec<Ident>,
}

fn generate(mut nodes: Vec<Node>) -> syn::Result<TokenStream> {
    let mut g = Gen::default();
    let result = if nodes.len() == 1 && matches!(nodes[0], Node::Element(_)) {
        let Some(Node::Element(root)) = nodes.pop() else { unreachable!() };
        g.element(root, 0, true)?;
        quote!(::super_crunch_ui::View::one(__base))
    } else {
        // Several roots, or one whose nodes can change: keep them between two
        // markers, so that they can be found again.
        g.parts.push(quote!(Fragment));
        g.parts.push(quote!(Bind));
        g.parts.push(quote!(Hole));
        g.bound = 2;
        for node in nodes {
            g.node(node, 0, false)?;
        }
        g.parts.push(quote!(Hole));
        g.parts.push(quote!(Close));
        let last = g.bound;
        g.bound += 1;
        quote!(::super_crunch_ui::View::range(__base, __base + 1, __base + #last))
    };
    let Gen { parts, bound, code, dynamic } = g;
    // One effect for all of them. As a tree of pairs, so that the types of a
    // view with hundreds of bindings do not nest hundreds deep.
    fn pairs(parts: &[Ident]) -> TokenStream {
        match parts {
            [part] => quote!(#part),
            _ => {
                let (left, right) = parts.split_at(parts.len() / 2);
                let (left, right) = (pairs(left), pairs(right));
                quote!((#left, #right))
            }
        }
    }
    let group = if dynamic.is_empty() {
        quote!()
    } else {
        let tree = pairs(&dynamic);
        quote!(::super_crunch_ui::__private::group(#tree);)
    };
    Ok(quote! {{
        static __TEMPLATE: ::super_crunch_ui::__private::Template = {
            use ::super_crunch_ui::__private::Part::*;
            ::super_crunch_ui::__private::Template::new(&[#(#parts),*], #bound)
        };
        let __base: u32 = __TEMPLATE.instantiate();
        #(#code)*
        #group
        #result
    }})
}

fn name_static(name: &str) -> TokenStream {
    quote!({
        static __NAME: ::super_crunch_ui::__private::Name = ::super_crunch_ui::__private::Name::new(#name);
        &__NAME
    })
}

impl Gen {
    fn bind(&mut self) -> TokenStream {
        let i = self.bound;
        self.bound += 1;
        quote!(__base + #i)
    }

    /// A variable for a binding that may depend on signals.
    fn part(&mut self) -> Ident {
        let part = Ident::new(&format!("__part{}", self.dynamic.len()), Span::call_site());
        self.dynamic.push(part.clone());
        part
    }

    fn node(&mut self, node: Node, ns: u32, only_child: bool) -> syn::Result<()> {
        match node {
            Node::Text(text) => {
                self.parts.push(quote!(Text(#text)));
            }
            Node::Hole(expr, span) => {
                self.parts.push(quote!(Hole));
                let id = self.bind();
                let part = self.part();
                self.code.push(quote_spanned!(span=> let #part = ::super_crunch_ui::__private::child(#id, #only_child, #expr);));
            }
            Node::Element(element) => self.element(element, ns, false)?,
        }
        Ok(())
    }

    fn element(&mut self, element: Element, parent_ns: u32, root: bool) -> syn::Result<()> {
        let Element { tag, span, attrs, children } = element;
        let ns = match tag.as_str() {
            "math" => 2,
            _ if parent_ns != 0 => parent_ns,
            t if SVG_ONLY.contains(&t) => 1,
            _ => 0,
        };
        // HTML names are lowercase; browsers would not recognize this one.
        let odd = [(&tag, span)].into_iter().chain(attrs.iter().filter(|a| a.prefix.is_none()).map(|a| (&a.name, a.span)));
        for (name, span) in odd {
            if ns == 0 && name.contains(|c: char| c.is_ascii_uppercase()) {
                return Err(syn::Error::new(span, format!("HTML names are lowercase: `{}`", name.to_lowercase())));
            }
        }
        self.parts.push(quote!(Open(#ns, #tag)));

        let mut seen = std::collections::HashSet::new();
        for a in &attrs {
            if !seen.insert((a.prefix.clone(), a.name.clone())) {
                return Err(syn::Error::new(a.span, format!("`{}` is given twice", a.name)));
            }
        }
        let has = |prefix: Option<&str>, name: &str| {
            attrs.iter().any(|a| a.prefix.as_deref() == prefix && a.name == name)
        };
        // Both would write the same attribute and undo each other.
        for whole in ["class", "style"] {
            let dynamic = attrs.iter().find(|a| {
                a.prefix.is_none() && a.name == whole && matches!(a.value, AttrValue::Dynamic(_))
            });
            if let Some(a) = dynamic
                && attrs.iter().any(|a| a.prefix.as_deref() == Some(whole))
            {
                return Err(syn::Error::new(
                    a.span,
                    format!("a dynamic `{whole}` cannot be combined with `{whole}:name`"),
                ));
            }
        }

        let is_control = matches!(tag.as_str(), "input" | "textarea" | "select");
        // The event after which a controlled property is written again: the one
        // the app listens to, so that it sees the user's edit first.
        let edit_event = if !has(Some("on"), "input") && has(Some("on"), "change") { "change" } else { "input" };

        // What the template itself already sets.
        let static_value = |name: &str| {
            attrs.iter().find_map(|a| match &a.value {
                AttrValue::Static(value) if a.prefix.is_none() && a.name == name => Some(value.clone()),
                _ => None,
            })
        };
        let static_class = static_value("class").unwrap_or_default();
        let class_bindings = attrs.iter().filter(|a| a.prefix.as_deref() == Some("class")).count();
        let only_class = class_bindings == 1 && !has(None, "class") && !has(Some("prop"), "className");
        let has_static_style = static_value("style").is_some();

        let mut statics = Vec::new();
        let mut early = Vec::new();
        let mut late = Vec::new();
        let mut edit_handler = None;
        let mut controls: Vec<(String, TokenStream, TokenStream)> = Vec::new();

        for Attr { prefix, name, span, value } in attrs {
            let expr = match (prefix.as_deref(), value) {
                (None, AttrValue::Static(_)) if name == "opaque" => {
                    if !children.is_empty() {
                        return Err(syn::Error::new(span, "an opaque element is filled by other code, so it cannot have children"));
                    }
                    early.push(quote!(::super_crunch_ui::__private::opaque(__id);));
                    continue;
                }
                (None, AttrValue::Static(value)) => {
                    statics.push(quote!(Attr(#name, #value)));
                    continue;
                }
                (Some(_), AttrValue::Static(value)) => quote!(#value),
                (_, AttrValue::Dynamic(expr)) => expr,
            };
            let key = name_static(&name);
            let preset = match prefix.as_deref() {
                Some("class") => static_class.split_ascii_whitespace().any(|c| c == name),
                Some("style") => has_static_style,
                _ => false,
            };
            let target = |target: &str, part: Ident| {
                let target = Ident::new(target, Span::call_site());
                quote_spanned!(span=> let #part = ::super_crunch_ui::__private::bind(__id, #key, ::super_crunch_ui::__private::Target::#target, #preset, #expr);)
            };
            match prefix.as_deref() {
                None if name == "ref" => early.push(quote_spanned!(span=> ::super_crunch_ui::NodeRef::attach(#expr, __id);)),
                None if is_control && (name == "value" || name == "checked") => {
                    controls.push((name, expr, quote!(|_: &::super_crunch_ui::Event| {})));
                }
                None if name.starts_with("aria-") => early.push(target("Aria", self.part())),
                None => early.push(target("Attr", self.part())),
                Some("prop") => late.push(target("Prop", self.part())),
                Some("class") => early.push(target(if only_class { "OnlyClass" } else { "Class" }, self.part())),
                Some("style") => early.push(target("Style", self.part())),
                Some("on") if is_control && name == edit_event => edit_handler = Some((key, expr)),
                Some("on") => early.push(quote_spanned!(span=> ::super_crunch_ui::__private::listen(__id, #key, #expr);)),
                Some("bind") => {
                    let read = match name.as_str() {
                        "value" => quote!(__e.value().to_string()),
                        "checked" => quote!(__e.checked()),
                        _ => return Err(syn::Error::new(span, "only `bind:value` and `bind:checked` exist")),
                    };
                    let handler = quote!(move |__e: &::super_crunch_ui::Event| __signal.set(#read));
                    controls.push((name, expr, handler));
                }
                Some(other) => {
                    return Err(syn::Error::new(
                        span,
                        format!("unknown prefix `{other}:`; expected on, class, style, prop or bind"),
                    ));
                }
            }
        }

        if controls.len() > 1 {
            return Err(syn::Error::new(span, "control either `value` or `checked`, not both"));
        }
        match (controls.pop(), edit_handler) {
            (Some((name, value, sync)), handler) => {
                let key = name_static(&name);
                let event = name_static(edit_event);
                let handler = handler.map_or(quote!(|_: &::super_crunch_ui::Event| {}), |(_, h)| h);
                late.push(quote_spanned!(span=> {
                    let __signal = #value;
                    let mut __sync = #sync;
                    let mut __handler = ::super_crunch_ui::__private::handler(#handler);
                    ::super_crunch_ui::__private::control(__id, #key, __signal, #event, move |__e| {
                        __sync(__e);
                        __handler(__e);
                    });
                }));
            }
            (None, Some((key, handler))) => {
                early.push(quote!(::super_crunch_ui::__private::listen(__id, #key, #handler);));
            }
            (None, None) => {}
        }

        self.parts.extend(statics);
        let id = if root || !early.is_empty() || !late.is_empty() {
            self.parts.push(quote!(Bind));
            Some(self.bind())
        } else {
            None
        };
        // Not in a block of their own: the parts are used at the end.
        if !early.is_empty() {
            self.code.push(quote!(let __id: u32 = #id; #(#early)*));
        }
        let child_ns = if tag == "foreignObject" { 0 } else { ns };
        let only_child = children.len() == 1;
        for child in children {
            self.node(child, child_ns, only_child)?;
        }
        // After the children: a `<select>` needs its options first.
        if !late.is_empty() {
            self.code.push(quote!(let __id: u32 = #id; #(#late)*));
        }
        self.parts.push(quote!(Close));
        Ok(())
    }
}
