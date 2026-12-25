//! Native `community.general.xml` backed by a small XML DOM + XPath 1.0 evaluator.
use super::*;
use crate::modules::{Args, Ctx, Res, bo, res, st, st_any};
use anyhow::{Result, anyhow, bail};
use serde_json::{Map, Value, json};
use std::collections::HashSet;
use sxd_document::QName;
use sxd_document::dom::{self, ChildOfElement, ChildOfRoot, Document, Element};
use sxd_document::parser;
use sxd_xpath::nodeset::Node as XNode;
use sxd_xpath::{Context, Factory, Value as SxdValue};

type XOut<T> = Result<T>;
type NsMap<'d> = Vec<(Element<'d>, Vec<(String, String)>)>;

struct SavedAttr {
    uri: Option<String>,
    local: String,
    value: String,
    pref: Option<String>,
    display: String,
}

struct XC<'a, 'd> {
    a: &'a Args,
    mctx: &'a Ctx<'a>,
    doc: Document<'d>,
    /** namespaces argument, preserved for `actions.namespaces` */
    ns_json: Map<String, Value>,
    ns: Vec<(String, String)>,
    path: Option<String>,
    xmlstring: Option<String>,
    xpath: Option<String>,
    state: String,
    pretty_print: bool,
    doctype: Option<String>,
    orig_sem: String,
    orig_pretty: String,
    source: String,
    ns_decls: NsMap<'d>,
}

fn py_repr(v: &Value) -> String {
    match v {
        Value::String(s) => format!("'{s}'"),
        Value::Bool(b) => {
            if *b {
                "True".into()
            } else {
                "False".into()
            }
        }
        Value::Null => "None".into(),
        Value::Number(n) => n.to_string(),
        Value::Array(a) => format!("[{}]", a.iter().map(py_repr).collect::<Vec<_>>().join(", ")),
        Value::Object(o) => format!(
            "{{{}}}",
            o.iter()
                .map(|(k, v)| format!("'{k}': {}", py_repr(v)))
                .collect::<Vec<_>>()
                .join(", ")
        ),
    }
}

fn extract_doctype(src: &str) -> Option<String> {
    let start = src.find("<!DOCTYPE").or_else(|| src.find("<!doctype"))?;
    let bytes = src.as_bytes();
    let mut quote: Option<u8> = None;
    let mut bracket = 0i32;
    let mut i = start;
    while i < bytes.len() {
        let c = bytes[i];
        if let Some(q) = quote {
            if c == q {
                quote = None;
            }
        } else {
            match c {
                b'\'' | b'"' => quote = Some(c),
                b'[' => bracket += 1,
                b']' => bracket -= 1,
                b'>' if bracket <= 0 => return Some(src[start..=i].to_string()),
                _ => {}
            }
        }
        i += 1;
    }
    None
}

fn escape_text(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            _ => o.push(c),
        }
    }
    o
}

fn escape_attr(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            _ => o.push(c),
        }
    }
    o
}

fn qname_display_elem(el: Element<'_>) -> String {
    let n = el.name();
    if let Some(uri) = n.namespace_uri()
        && let Some(p) = el.prefix_for_namespace_uri(uri, el.preferred_prefix())
    {
        return format!("{p}:{}", n.local_part());
    }
    n.local_part().to_string()
}

fn qname_display_attr(el: Element<'_>, at: dom::Attribute<'_>) -> String {
    let n = at.name();
    if let Some(uri) = n.namespace_uri()
        && let Some(p) = el.prefix_for_namespace_uri(uri, at.preferred_prefix())
    {
        return format!("{p}:{}", n.local_part());
    }
    n.local_part().to_string()
}

#[derive(Clone)]
struct ScanElem {
    attrs: Vec<String>,
    ns: Vec<(String, String)>,
}

fn decode_xml_entities(s: &str) -> String {
    s.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

fn scan_xml_elements(src: &str) -> Vec<ScanElem> {
    let b = src.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    let skip_to = |i: &mut usize, needle: &[u8]| {
        if let Some(pos) = src[*i..].find(std::str::from_utf8(needle).unwrap_or("")) {
            *i += pos + needle.len();
        } else {
            *i = b.len();
        }
    };
    while i < b.len() {
        if b[i] != b'<' {
            i += 1;
            continue;
        }
        if src[i..].starts_with("<!--") {
            i += 4;
            skip_to(&mut i, b"-->");
            continue;
        }
        if src[i..].starts_with("<![CDATA[") {
            i += 9;
            skip_to(&mut i, b"]]>");
            continue;
        }
        if src[i..].starts_with("<?") {
            i += 2;
            skip_to(&mut i, b"?>");
            continue;
        }
        if src[i..].starts_with("</") {
            i += 2;
            skip_to(&mut i, b">");
            continue;
        }
        if src[i..].starts_with("<!") {
            // declaration / DOCTYPE; skip respecting quotes and internal subset
            let mut quote: Option<u8> = None;
            let mut bracket = 0i32;
            i += 2;
            while i < b.len() {
                let c = b[i];
                if let Some(q) = quote {
                    if c == q {
                        quote = None;
                    }
                } else {
                    match c {
                        b'\'' | b'"' => quote = Some(c),
                        b'[' => bracket += 1,
                        b']' => bracket -= 1,
                        b'>' if bracket <= 0 => {
                            i += 1;
                            break;
                        }
                        _ => {}
                    }
                }
                i += 1;
            }
            continue;
        }
        // start tag
        i += 1;
        while i < b.len() && !b[i].is_ascii_whitespace() && b[i] != b'>' && b[i] != b'/' {
            i += 1;
        }
        let mut attrs = Vec::new();
        let mut ns = Vec::new();
        loop {
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i >= b.len() {
                break;
            }
            if b[i] == b'>' {
                i += 1;
                break;
            }
            if b[i] == b'/' && i + 1 < b.len() && b[i + 1] == b'>' {
                i += 2;
                break;
            }
            let astart = i;
            while i < b.len()
                && !b[i].is_ascii_whitespace()
                && b[i] != b'='
                && b[i] != b'>'
                && b[i] != b'/'
            {
                i += 1;
            }
            let aname = src[astart..i].to_string();
            while i < b.len() && b[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < b.len() && b[i] == b'=' {
                i += 1;
                while i < b.len() && b[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < b.len() && (b[i] == b'"' || b[i] == b'\'') {
                    let q = b[i];
                    i += 1;
                    let vstart = i;
                    while i < b.len() && b[i] != q {
                        i += 1;
                    }
                    let val = &src[vstart..i];
                    if i < b.len() {
                        i += 1;
                    }
                    if aname == "xmlns" {
                        ns.push((String::new(), decode_xml_entities(val)));
                    } else if let Some(p) = aname.strip_prefix("xmlns:") {
                        ns.push((p.to_string(), decode_xml_entities(val)));
                    } else {
                        attrs.push(aname);
                    }
                } else {
                    attrs.push(aname);
                }
            } else {
                attrs.push(aname);
            }
        }
        out.push(ScanElem { attrs, ns });
    }
    out
}

fn collect_elements<'d>(el: Element<'d>, out: &mut Vec<Element<'d>>) {
    out.push(el);
    for c in el.children() {
        if let ChildOfElement::Element(e) = c {
            collect_elements(e, out);
        }
    }
}

fn dom_elements<'d>(doc: &Document<'d>) -> Vec<Element<'d>> {
    let mut out = Vec::new();
    for c in doc.root().children() {
        if let ChildOfRoot::Element(e) = c {
            collect_elements(e, &mut out);
        }
    }
    out
}

fn apply_source_order<'d>(doc: &Document<'d>, scan: &[ScanElem]) -> NsMap<'d> {
    let elems = dom_elements(doc);
    let mut map = Vec::new();
    for (idx, el) in elems.iter().enumerate() {
        let Some(sc) = scan.get(idx) else {
            break;
        };
        let saved: Vec<SavedAttr> = el
            .attributes()
            .into_iter()
            .map(|a| {
                let n = a.name();
                SavedAttr {
                    uri: n.namespace_uri().map(String::from),
                    local: n.local_part().to_string(),
                    value: a.value().to_string(),
                    pref: a.preferred_prefix().map(String::from),
                    display: qname_display_attr(*el, a),
                }
            })
            .collect();
        let mut used = vec![false; saved.len()];
        let mut order: Vec<usize> = vec![];
        for want in &sc.attrs {
            if let Some((i, _)) = saved
                .iter()
                .enumerate()
                .find(|(i, a)| !used[*i] && a.display == *want)
            {
                used[i] = true;
                order.push(i);
            } else if let Some((i, _)) = saved
                .iter()
                .enumerate()
                .find(|(i, a)| !used[*i] && a.local == *want)
            {
                used[i] = true;
                order.push(i);
            }
        }
        for (i, u) in used.iter().enumerate() {
            if !u {
                order.push(i);
            }
        }
        for a in el.attributes() {
            el.remove_attribute(a.name());
        }
        for i in order {
            let a = el.set_attribute_value(
                QName::with_namespace_uri(saved[i].uri.as_deref(), saved[i].local.as_str()),
                &saved[i].value,
            );
            if let Some(p) = &saved[i].pref {
                a.set_preferred_prefix(Some(p.as_str()));
            }
        }
        map.push((*el, sc.ns.clone()));
    }
    map
}

fn child_to_string<'d>(c: ChildOfElement<'d>, ns: Option<&NsMap<'d>>) -> String {
    match c {
        ChildOfElement::Element(e) => serialize_elem_inline(e, ns),
        ChildOfElement::Text(t) => escape_text(t.text()),
        ChildOfElement::Comment(c) => format!("<!--{}-->", c.text()),
        ChildOfElement::ProcessingInstruction(p) => match p.value() {
            Some(v) => format!("<?{} {}?>", p.target(), v),
            None => format!("<?{}?>", p.target()),
        },
    }
}

fn emit_ns_decls<'d>(el: Element<'d>, out: &mut String, ns: Option<&NsMap<'d>>) {
    if let Some(list) = ns.and_then(|m| m.iter().find(|(e, _)| *e == el).map(|(_, l)| l)) {
        for (p, u) in list {
            if p.is_empty() {
                out.push_str(" xmlns=\"");
                out.push_str(&escape_attr(u));
                out.push('"');
            } else {
                out.push_str(" xmlns:");
                out.push_str(p);
                out.push_str("=\"");
                out.push_str(&escape_attr(u));
                out.push('"');
            }
        }
        return;
    }
    // Newly-created element: emit declarations visible on this element that are
    // not already present on its parent.
    let mut declared: Vec<(String, String)> = vec![];
    if let Some(parent) = el.parent().and_then(|p| p.element()) {
        let inher: HashSet<(String, String)> = parent
            .namespaces_in_scope()
            .into_iter()
            .map(|n| (n.prefix().to_string(), n.uri().to_string()))
            .collect();
        for n in el.namespaces_in_scope() {
            if n.prefix() == "xml" {
                continue;
            }
            if !inher.contains(&(n.prefix().to_string(), n.uri().to_string())) {
                declared.push((n.prefix().to_string(), n.uri().to_string()));
            }
        }
    } else {
        for n in el.namespaces_in_scope() {
            if n.prefix() == "xml" {
                continue;
            }
            declared.push((n.prefix().to_string(), n.uri().to_string()));
        }
    }
    if let Some(uri) = el.name().namespace_uri() {
        let pref = el.preferred_prefix().unwrap_or("");
        let already = declared.iter().any(|(p, u)| p == pref && u == uri);
        let inherited = el
            .prefix_for_namespace_uri(uri, el.preferred_prefix())
            .is_some();
        if !already
            && (!inherited || el.parent().and_then(|p| p.element()).is_none())
            && !declared.iter().any(|(_, u)| u == uri)
        {
            declared.push((pref.to_string(), uri.to_string()));
        }
    }
    for (p, u) in declared {
        if p.is_empty() {
            out.push_str(" xmlns=\"");
            out.push_str(&escape_attr(&u));
            out.push('"');
        } else {
            out.push_str(" xmlns:");
            out.push_str(&p);
            out.push_str("=\"");
            out.push_str(&escape_attr(&u));
            out.push('"');
        }
    }
}

fn serialize_elem_inline<'d>(el: Element<'d>, ns: Option<&NsMap<'d>>) -> String {
    let mut local = String::new();
    local.push('<');
    local.push_str(&qname_display_elem(el));
    emit_ns_decls(el, &mut local, ns);
    for attr in el.attributes() {
        local.push(' ');
        local.push_str(&qname_display_attr(el, attr));
        local.push_str("=\"");
        local.push_str(&escape_attr(attr.value()));
        local.push('"');
    }
    let children = el.children();
    if children.is_empty() {
        local.push_str("/>");
    } else {
        local.push('>');
        for c in children {
            local.push_str(&child_to_string(c, ns));
        }
        local.push_str("</");
        local.push_str(&qname_display_elem(el));
        local.push('>');
    }
    local
}

fn strip_blank_text<'d>(el: Element<'d>) {
    for c in el.children() {
        if let ChildOfElement::Element(e) = c {
            strip_blank_text(e);
        }
    }
    let kids = el.children();
    if kids.len() > 1
        && kids.iter().any(|c| !matches!(c, ChildOfElement::Text(_)))
        && kids
            .iter()
            .any(|c| matches!(c, ChildOfElement::Text(t) if t.text().trim().is_empty()))
    {
        let kept: Vec<ChildOfElement<'d>> = kids
            .into_iter()
            .filter(|c| !matches!(c, ChildOfElement::Text(t) if t.text().trim().is_empty()))
            .collect();
        el.replace_children(kept);
    }
}

fn strip_doc_blank_text<'d>(doc: &Document<'d>) {
    for c in doc.root().children() {
        if let ChildOfRoot::Element(e) = c {
            strip_blank_text(e);
        }
    }
}

fn has_element_children(el: Element<'_>) -> bool {
    el.children().iter().any(|c| {
        matches!(
            c,
            ChildOfElement::Element(_)
                | ChildOfElement::Comment(_)
                | ChildOfElement::ProcessingInstruction(_)
        )
    })
}

fn pretty_write_elem<'d>(el: Element<'d>, depth: usize, out: &mut String, ns: Option<&NsMap<'d>>) {
    let indent = "  ".repeat(depth);
    // lxml's pretty writer only re-indents an element when it has no direct
    // text nodes. Once a mutation/parse left whitespace text/tails in place,
    // those exact text nodes are preserved (mixed-content mode).
    let has_text = el
        .children()
        .iter()
        .any(|c| matches!(c, ChildOfElement::Text(_)));
    if !has_element_children(el) || has_text {
        out.push_str(&indent);
        out.push_str(&serialize_elem_inline(el, ns));
        return;
    }
    out.push_str(&indent);
    out.push('<');
    out.push_str(&qname_display_elem(el));
    emit_ns_decls(el, out, ns);
    for attr in el.attributes() {
        out.push(' ');
        out.push_str(&qname_display_attr(el, attr));
        out.push_str("=\"");
        out.push_str(&escape_attr(attr.value()));
        out.push('"');
    }
    out.push('>');
    out.push('\n');
    let children: Vec<ChildOfElement<'_>> = el.children();
    for c in children {
        match c {
            ChildOfElement::Element(e) => {
                pretty_write_elem(e, depth + 1, out, ns);
                out.push('\n');
            }
            _ => {
                out.push_str(&"  ".repeat(depth + 1));
                out.push_str(&child_to_string(c, ns));
                out.push('\n');
            }
        }
    }
    out.push_str(&indent);
    out.push_str("</");
    out.push_str(&qname_display_elem(el));
    out.push('>');
}

fn serialize_body<'d>(doc: &Document<'d>, pretty: bool, ns: Option<&NsMap<'d>>) -> String {
    let roots = doc.root().children();
    let mut out = String::new();
    if pretty {
        for (i, c) in roots.iter().enumerate() {
            match c {
                ChildOfRoot::Element(e) => {
                    pretty_write_elem(*e, 0, &mut out, ns);
                    if i + 1 < roots.len() {
                        out.push('\n');
                    }
                }
                ChildOfRoot::Comment(c) => {
                    out.push_str(&format!("<!--{}-->", c.text()));
                    out.push('\n');
                }
                ChildOfRoot::ProcessingInstruction(p) => {
                    out.push_str(&match p.value() {
                        Some(v) => format!("<?{} {}?>", p.target(), v),
                        None => format!("<?{}?>", p.target()),
                    });
                    out.push('\n');
                }
            }
        }
        return out;
    }
    for c in roots {
        match c {
            ChildOfRoot::Element(e) => out.push_str(&serialize_elem_inline(e, ns)),
            ChildOfRoot::Comment(c) => out.push_str(&format!("<!--{}-->", c.text())),
            ChildOfRoot::ProcessingInstruction(p) => out.push_str(&match p.value() {
                Some(v) => format!("<?{} {}?>", p.target(), v),
                None => format!("<?{}?>", p.target()),
            }),
        }
    }
    out
}

fn serialize_doc<'d>(
    doc: &Document<'d>,
    pretty: bool,
    doctype: Option<&str>,
    ns: Option<&NsMap<'d>>,
) -> String {
    let mut out = String::from("<?xml version='1.0' encoding='UTF-8'?>\n");
    if let Some(dt) = doctype {
        out.push_str(dt);
        out.push('\n');
    }
    let body = serialize_body(doc, pretty, ns);
    out.push_str(&body);
    if pretty && !out.ends_with('\n') {
        out.push('\n');
    }
    out
}

fn eval_value_at<'d>(xc: &XC<'_, 'd>, at: Option<XNode<'d>>, expr: &str) -> XOut<SxdValue<'d>> {
    let factory = Factory::new();
    let compiled = factory
        .build(expr)
        .map_err(|e| anyhow!("Syntax error in xpath expression: {expr} ({e})"))?
        .ok_or_else(|| anyhow!("Syntax error in xpath expression: {expr} (empty expression)"))?;
    let mut context: Context<'d> = Context::new();
    for (p, u) in &xc.ns {
        context.set_namespace(p, u);
    }
    let node = at.unwrap_or_else(|| XNode::Root(xc.doc.root()));
    compiled
        .evaluate(&context, node)
        .map_err(|e| anyhow!("Evaluation error in xpath expression: {expr} ({e})"))
}

fn eval_nodes_at<'d>(xc: &XC<'_, 'd>, at: Option<XNode<'d>>, expr: &str) -> XOut<Vec<XNode<'d>>> {
    match eval_value_at(xc, at, expr)? {
        SxdValue::Nodeset(ns) => Ok(ns.document_order()),
        _ => Ok(vec![]),
    }
}

fn is_node_at<'d>(xc: &XC<'_, 'd>, at: Option<XNode<'d>>, expr: &str) -> XOut<bool> {
    let nodes = eval_nodes_at(xc, at, expr)?;
    Ok(matches!(nodes.first(), Some(XNode::Element(_))))
}

fn elem_name(el: Element<'_>) -> String {
    let n = el.name();
    match n.namespace_uri() {
        Some(u) => format!("{{{u}}}{}", n.local_part()),
        None => n.local_part().to_string(),
    }
}

fn attr_name_owned(at: dom::Attribute<'_>) -> String {
    let n = at.name();
    match n.namespace_uri() {
        Some(u) => format!("{{{u}}}{}", n.local_part()),
        None => n.local_part().to_string(),
    }
}

fn node_path(node: XNode<'_>) -> Option<String> {
    match node {
        XNode::Element(el) => {
            let mut parts: Vec<String> = vec![];
            let mut cur = el;
            loop {
                let name = qname_display_elem(cur);
                let parent = cur.parent().and_then(|p| p.element());
                let indexed = if let Some(p) = parent {
                    let siblings: Vec<Element<'_>> = p
                        .children()
                        .into_iter()
                        .filter_map(|c| c.element())
                        .filter(|e| e.name() == cur.name())
                        .collect();
                    let pos = siblings.iter().position(|e| *e == cur).unwrap_or(0) + 1;
                    if siblings.len() > 1 {
                        format!("{name}[{pos}]")
                    } else {
                        name
                    }
                } else {
                    name
                };
                parts.push(indexed);
                match parent {
                    Some(p) => cur = p,
                    None => break,
                }
            }
            parts.reverse();
            Some(format!("/{}", parts.join("/")))
        }
        XNode::Attribute(at) => {
            let parent = at.parent()?;
            let base = node_path(XNode::Element(parent))?;
            Some(format!("{}/@{}", base, attr_name_owned(at)))
        }
        _ => None,
    }
}

fn json_array_strings(items: &[String]) -> String {
    let mut s = String::from("[");
    for (i, x) in items.iter().enumerate() {
        if i > 0 {
            s.push_str(", ");
        }
        s.push_str(&serde_json::to_string(x).unwrap_or_else(|_| "\"\"".into()));
    }
    s.push(']');
    s
}

fn leading_text(el: Element<'_>) -> Option<String> {
    let mut out = String::new();
    let mut found = false;
    for c in el.children() {
        match c {
            ChildOfElement::Text(t) => {
                found = true;
                out.push_str(t.text());
            }
            _ => break,
        }
    }
    if found { Some(out) } else { None }
}

fn set_element_text(el: Element<'_>, value: &str) {
    let children = el.children();
    let mut rest: Vec<ChildOfElement<'_>> = vec![];
    let mut first = true;
    for c in children {
        if first && matches!(c, ChildOfElement::Text(_)) {
            continue;
        }
        first = false;
        rest.push(c);
    }
    let doc = el.document();
    let text = doc.create_text(value);
    let mut all: Vec<ChildOfElement<'_>> = vec![ChildOfElement::Text(text)];
    all.extend(rest);
    el.replace_children(all);
}

fn remove_element_like_lxml(el: Element<'_>) {
    let Some(parent) = el.parent().and_then(|p| p.element()) else {
        return;
    };
    let kids = parent.children();
    let mut idx = None;
    for (i, c) in kids.iter().enumerate() {
        if let ChildOfElement::Element(e) = c
            && *e == el
        {
            idx = Some(i);
            break;
        }
    }
    if let Some(i) = idx {
        let mut j = i;
        while j < kids.len() {
            match kids[j] {
                ChildOfElement::Element(e) if e == el => {
                    let mut k = j + 1;
                    let mut newkids: Vec<ChildOfElement<'_>> = vec![];
                    newkids.extend_from_slice(&kids[..j]);
                    // lxml discards the removed element's tail text
                    while k < kids.len() {
                        if matches!(kids[k], ChildOfElement::Text(_)) {
                            k += 1;
                        } else {
                            break;
                        }
                    }
                    newkids.extend_from_slice(&kids[k..]);
                    parent.replace_children(newkids);
                    return;
                }
                _ => j += 1,
            }
        }
    }
}

fn insert_children_at(parent: Element<'_>, idx: usize, children: Vec<ChildOfElement<'_>>) {
    let mut kids = parent.children();
    let pos = idx.min(kids.len());
    for (off, c) in children.into_iter().enumerate() {
        kids.insert(pos + off, c);
    }
    parent.replace_children(kids);
}

fn finish(
    xc: &XC<'_, '_>,
    hitcount: i64,
    matches: Option<Vec<Value>>,
    msg: Option<Value>,
) -> XOut<Res> {
    let cur_sem = serialize_body(&xc.doc, false, Some(&xc.ns_decls));
    let changed = cur_sem != xc.orig_sem;
    let mut r = res(changed);
    r.insert(
        "actions".into(),
        json!({
            "xpath": xc.xpath,
            "namespaces": Value::Object(xc.ns_json.clone()),
            "state": xc.state,
        }),
    );
    if bo(xc.a, "count", false) || hitcount != 0 {
        r.insert("count".into(), hitcount.into());
    }
    if bo(xc.a, "print_match", false) || matches.as_ref().is_some_and(|m| !m.is_empty()) {
        r.insert("matches".into(), Value::Array(matches.unwrap_or_default()));
    }
    if let Some(m) = msg {
        r.insert("msg".into(), m);
    }
    if changed {
        if xc.mctx.diff {
            let before = xc.orig_pretty.clone();
            let after = serialize_doc(&xc.doc, true, xc.doctype.as_deref(), Some(&xc.ns_decls));
            r.insert("diff".into(), json!({"before": before, "after": after}));
        }
        if let Some(path) = &xc.path
            && !xc.mctx.check
        {
            if let Some(b) = crate::modules::make_backup(xc.a, xc.mctx, path)? {
                r.insert("backup_file".into(), b.into());
            }
            let data = serialize_doc(
                &xc.doc,
                xc.pretty_print,
                xc.doctype.as_deref(),
                Some(&xc.ns_decls),
            );
            xc.mctx.conn.put(path, data.as_bytes(), None)?;
        }
    }
    if let Some(xs) = &xc.xmlstring {
        let _ = xs;
        let data = serialize_doc(
            &xc.doc,
            xc.pretty_print,
            xc.doctype.as_deref(),
            Some(&xc.ns_decls),
        );
        r.insert("xmlstring".into(), data.into());
    }
    Ok(r)
}

fn split_xpath_last(xpath: &str) -> (String, Vec<(String, Option<SpawnVal>)>) {
    let ident = r"[a-zA-Z-][a-zA-Z0-9_\-.]*";
    let nsident = format!("(?:{ident}|{ident}:{ident})");
    let xpstr = r#"('(?:.*)'|"(?:.*)")"#;
    let x = xpath.trim().to_string();
    let pats = [
        ("last", format!(r"^(.*)/({nsident})$")),
        ("lasteq", format!(r"^(.*)/({nsident})/text\(\)={xpstr}$")),
        ("attr", format!(r"^(.*)/(@{nsident})$")),
        ("attreq", format!(r"^(.*)/(@{nsident})={xpstr}$")),
        ("sub", format!(r"^(.*)/({nsident})\[(.*)\]$")),
        ("onlyeq", format!(r"^(.*)/text\(\)={xpstr}$")),
    ];
    for (kind, pat) in pats {
        if let Ok(re) = regex::Regex::new(&pat)
            && let Some(c) = re.captures(&x)
        {
            let g = |i: usize| c.get(i).map(|m| m.as_str().to_string()).unwrap_or_default();
            let inner = g(1);
            return match kind {
                "last" => (inner, vec![(g(2), None)]),
                "lasteq" => {
                    let v = g(3);
                    let v = v[1..v.len().saturating_sub(1)].to_string();
                    (inner, vec![(g(2), Some(SpawnVal::Text(v)))])
                }
                "attr" => (inner, vec![(g(2), None)]),
                "attreq" => {
                    let v = g(3);
                    let v = v[1..v.len().saturating_sub(1)].to_string();
                    (inner, vec![(g(2), Some(SpawnVal::Text(v)))])
                }
                "sub" => {
                    let inner_sub = c.get(2).map(|m| m.as_str().to_string()).unwrap_or_default();
                    let content: Vec<String> =
                        g(3).split(" and ").map(|s| s.trim().to_string()).collect();
                    (
                        inner,
                        vec![(format!("/{inner_sub}"), Some(SpawnVal::Preds(content)))],
                    )
                }
                "onlyeq" => {
                    let v = g(2);
                    let v = v[1..v.len().saturating_sub(1)].to_string();
                    (inner, vec![(String::new(), Some(SpawnVal::Text(v)))])
                }
                _ => (inner, vec![]),
            };
        }
    }
    (x, vec![])
}

#[derive(Clone, Debug)]
enum SpawnVal {
    Text(String),
    Preds(Vec<String>),
}

fn py_type(v: &Value) -> &'static str {
    match v {
        Value::String(_) => "<class 'str'>",
        Value::Bool(_) => "<class 'bool'>",
        Value::Number(n) if n.is_f64() => "<class 'float'>",
        Value::Number(_) => "<class 'int'>",
        Value::Null => "<class 'NoneType'>",
        Value::Array(_) => "<class 'list'>",
        Value::Object(_) => "<class 'dict'>",
    }
}

fn raw_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        other => other.to_string(),
    }
}

fn make_element_named<'d>(xc: &XC<'_, 'd>, name: &str) -> Result<Element<'d>> {
    if let Some(rest) = name.strip_prefix('{')
        && let Some((uri, local)) = rest.split_once('}')
    {
        return Ok(xc.doc.create_element((uri, local)));
    }
    if let Some((p, l)) = name.split_once(':')
        && let Some((_, uri)) = xc.ns.iter().find(|(k, _)| k == p)
    {
        let el = xc.doc.create_element((uri.as_str(), l));
        el.set_preferred_prefix(Some(p));
        return Ok(el);
    }
    Ok(xc.doc.create_element(name))
}

fn get_attr_named(el: Element<'_>, name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix('{')
        && let Some((uri, local)) = rest.split_once('}')
    {
        return el.attribute_value((uri, local)).map(String::from);
    }
    if let Some((p, l)) = name.split_once(':')
        && let Some(uri) = el.namespace_uri_for_prefix(p)
    {
        return el.attribute_value((uri, l)).map(String::from);
    }
    el.attribute_value(name).map(String::from)
}

fn set_attr_named(el: Element<'_>, name: &str, value: &str) {
    if let Some(rest) = name.strip_prefix('{')
        && let Some((uri, local)) = rest.split_once('}')
    {
        let pref = el.prefix_for_namespace_uri(uri, None);
        let a = el.set_attribute_value(QName::with_namespace_uri(Some(uri), local), value);
        if let Some(p) = pref {
            a.set_preferred_prefix(Some(p));
        }
        return;
    }
    if let Some((p, l)) = name.split_once(':')
        && let Some(uri) = el.namespace_uri_for_prefix(p)
    {
        let a = el.set_attribute_value(QName::with_namespace_uri(Some(uri), l), value);
        a.set_preferred_prefix(Some(p));
        return;
    }
    el.set_attribute_value(name, value);
}

fn copy_element_to<'d>(dst: Document<'d>, src: Element<'_>) -> Element<'d> {
    let n = src.name();
    let dst_el = dst.create_element(QName::with_namespace_uri(n.namespace_uri(), n.local_part()));
    dst_el.set_preferred_prefix(src.preferred_prefix());
    if let Some(d) = src.default_namespace_uri() {
        dst_el.set_default_namespace_uri(Some(d));
    }
    for attr in src.attributes() {
        let an = attr.name();
        let a = dst_el.set_attribute_value(
            QName::with_namespace_uri(an.namespace_uri(), an.local_part()),
            attr.value(),
        );
        a.set_preferred_prefix(attr.preferred_prefix());
    }
    for c in src.children() {
        match c {
            ChildOfElement::Element(e) => {
                let ce = copy_element_to(dst, e);
                dst_el.append_child(ce);
            }
            ChildOfElement::Text(t) => {
                let te = dst.create_text(t.text());
                dst_el.append_child(te);
            }
            ChildOfElement::Comment(c) => {
                let ce = dst.create_comment(c.text());
                dst_el.append_child(ce);
            }
            ChildOfElement::ProcessingInstruction(p) => {
                let pe = dst.create_processing_instruction(p.target(), p.value());
                dst_el.append_child(pe);
            }
        }
    }
    dst_el
}

fn child_to_element<'d>(
    xc: &XC<'_, 'd>,
    child: &Value,
    input_type: &str,
) -> Result<ChildOfElement<'d>> {
    if input_type == "xml" {
        let s = child.as_str().ok_or_else(|| {
            anyhow!(
                "Invalid child type: {}. Children must be either strings or hashes.",
                py_type(child)
            )
        })?;
        let pkg =
            parser::parse(s).map_err(|e| anyhow!("Error while parsing child element: {e}"))?;
        let d = pkg.as_document();
        let root = d
            .root()
            .children()
            .into_iter()
            .find_map(|c| c.element())
            .ok_or_else(|| anyhow!("Error while parsing child element: no root element"))?;
        return Ok(ChildOfElement::Element(copy_element_to(xc.doc, root)));
    }
    if input_type != "yaml" {
        bail!("Invalid child input type: {input_type}. Type must be either xml or yaml.");
    }
    match child {
        Value::String(s) => Ok(ChildOfElement::Element(xc.doc.create_element(s.as_str()))),
        Value::Object(map) => {
            if map.len() != 1 {
                bail!("Can only create children from hashes with one key");
            }
            let (key, val) = map.iter().next().unwrap();
            match val {
                Value::Object(vm) => {
                    let mut attrs = vm.clone();
                    let children = attrs.shift_remove("_");
                    let child_value = attrs.shift_remove("+value");
                    let el = make_element_named(xc, key)?;
                    for (k, v) in attrs {
                        set_attr_named(el, &k, &raw_string(&v));
                    }
                    if let Some(ch) = children {
                        if ch.is_null() {
                            // none
                        } else if let Value::Array(arr) = ch {
                            for c in arr {
                                let node = child_to_element(xc, &c, "yaml")?;
                                el.append_child(node);
                            }
                        } else {
                            bail!("Invalid children type: {}, must be list.", py_type(&ch));
                        }
                    }
                    if let Some(cv) = child_value
                        && !cv.is_null()
                    {
                        set_element_text(el, &raw_string(&cv));
                    }
                    Ok(ChildOfElement::Element(el))
                }
                other => {
                    let el = make_element_named(xc, key)?;
                    if !other.is_null() {
                        set_element_text(el, &raw_string(other));
                    }
                    Ok(ChildOfElement::Element(el))
                }
            }
        }
        other => bail!(
            "Invalid child type: {}. Children must be either strings or hashes.",
            py_type(other)
        ),
    }
}

fn children_to_nodes<'d>(
    xc: &XC<'_, 'd>,
    children: &[Value],
    input_type: &str,
) -> Result<Vec<ChildOfElement<'d>>> {
    let mut out = Vec::with_capacity(children.len());
    for c in children {
        out.push(child_to_element(xc, c, input_type)?);
    }
    Ok(out)
}

fn check_or_make_target<'d>(xc: &XC<'_, 'd>, at: Option<XNode<'d>>, xpath: &str) -> XOut<bool> {
    let (inner, changes) = split_xpath_last(xpath);
    if inner == xpath || changes.is_empty() {
        bail!(
            "Can't process Xpath {xpath} in order to spawn nodes! tree is {}",
            serialize_doc(&xc.doc, true, xc.doctype.as_deref(), Some(&xc.ns_decls))
        );
    }
    let mut changed = false;
    if !is_node_at(xc, at, &inner)? {
        changed = check_or_make_target(xc, at, &inner)?;
    }
    if !is_node_at(xc, at, &inner)? {
        return Ok(changed);
    }
    let targets: Vec<Element<'d>> = eval_nodes_at(xc, at, &inner)?
        .into_iter()
        .filter_map(|n| n.element())
        .collect();
    for (eoa, val) in changes {
        if let Some(attr_raw) = eoa.strip_prefix('@') {
            let attr = nsname_to_name(xc, attr_raw)?;
            let wanted = match &val {
                Some(SpawnVal::Text(v)) => v.clone(),
                _ => String::new(),
            };
            for el in &targets {
                let cur = get_attr_named(*el, &attr);
                let miss = cur.is_none();
                let diff = match &val {
                    Some(SpawnVal::Text(v)) => cur.as_deref() != Some(v.as_str()),
                    _ => cur.as_deref() != Some(wanted.as_str()),
                };
                if miss || diff {
                    set_attr_named(*el, &attr, &wanted);
                    changed = true;
                }
            }
        } else if let Some(elname) = eoa.strip_prefix('/') {
            let cname = nsname_to_name(xc, elname)?;
            let preds = match &val {
                Some(SpawnVal::Preds(v)) => v.clone(),
                _ => vec![],
            };
            for el in &targets {
                let nk = make_element_named(xc, &cname)?;
                el.append_child(nk);
                for sub in &preds {
                    check_or_make_target(xc, Some(XNode::Element(nk)), &format!("./{sub}"))?;
                }
                changed = true;
            }
        } else if eoa.is_empty() {
            if let Some(SpawnVal::Text(v)) = &val {
                for el in &targets {
                    if leading_text(*el).as_deref() != Some(v.as_str()) {
                        set_element_text(*el, v);
                        changed = true;
                    }
                }
            }
        } else {
            let cname = nsname_to_name(xc, &eoa)?;
            let text_val = match &val {
                Some(SpawnVal::Text(v)) => Some(v.clone()),
                _ => None,
            };
            for el in &targets {
                let nk = make_element_named(xc, &cname)?;
                if let Some(t) = &text_val {
                    set_element_text(nk, t);
                }
                el.append_child(nk);
                changed = true;
            }
        }
    }
    Ok(changed)
}

fn nsname_to_name(xc: &XC<'_, '_>, name: &str) -> Result<String> {
    if let Some((p, l)) = name.split_once(':')
        && let Some((_, uri)) = xc.ns.iter().find(|(k, _)| k == p)
    {
        return Ok(format!("{{{uri}}}{l}"));
    }
    Ok(name.to_string())
}

fn ensure_xpath_exists<'d>(xc: &XC<'_, 'd>, xpath: &str) -> XOut<()> {
    if !is_node_at(xc, None, xpath)? {
        check_or_make_target(xc, None, xpath)?;
    }
    Ok(())
}

fn set_target_inner<'d>(
    xc: &XC<'_, 'd>,
    xpath: &str,
    attribute: Option<&str>,
    value: &Value,
    create_if_missing: bool,
) -> XOut<bool> {
    let mut changed = false;
    if !is_node_at(xc, None, xpath)? {
        if !create_if_missing {
            return Ok(false);
        }
        changed = check_or_make_target(xc, None, xpath)?;
    }
    if !is_node_at(xc, None, xpath)? {
        bail!(
            "Xpath {xpath} does not reference a node! tree is {}",
            serialize_doc(&xc.doc, true, xc.doctype.as_deref(), Some(&xc.ns_decls))
        )
    }
    let Some(val) = value.as_str() else {
        let target = if let Some(a) = attribute {
            format!("attribute '{a}' at xpath '{xpath}'")
        } else {
            format!("element text at xpath '{xpath}'")
        };
        bail!(
            "A non-string value {} was parsed for {target}. YAML values for booleans, octals, floats may not yield the string you intended. Quote the value to be explicit, like `value: \"yes\"`.",
            py_repr(value)
        );
    };
    let attr_final = if let Some(attr) = attribute {
        if let Some((p, l)) = attr.split_once(':') {
            let Some((_, uri)) = xc.ns.iter().find(|(k, _)| k == p) else {
                bail!(
                    "Namespace prefix '{p}' used in attribute '{attr}' is not defined in the 'namespaces' parameter"
                );
            };
            Some(format!("{{{uri}}}{l}"))
        } else {
            Some(attr.to_string())
        }
    } else {
        None
    };
    for node in eval_nodes_at(xc, None, xpath)? {
        let XNode::Element(el) = node else {
            continue;
        };
        if let Some(attr) = &attr_final {
            if get_attr_named(el, attr).as_deref() != Some(val) {
                set_attr_named(el, attr, val);
                changed = true;
            }
        } else if leading_text(el).as_deref() != Some(val) {
            set_element_text(el, val);
            changed = true;
        }
    }
    Ok(changed)
}

fn delete_xpath_target<'d>(xc: &XC<'_, 'd>, xpath: &str) -> XOut<()> {
    let nodes = eval_nodes_at(xc, None, xpath)
        .map_err(|e| anyhow!("Couldn't delete xpath target: {xpath} ({e})"))?;
    for node in nodes {
        match node {
            XNode::Attribute(a) => a.remove_from_parent(),
            XNode::Element(e) => remove_element_like_lxml(e),
            _ => bail!("Couldn't delete xpath target: {xpath} (Impossible error)"),
        }
    }
    Ok(())
}

fn set_target_children_inner<'d>(
    xc: &XC<'_, 'd>,
    xpath: &str,
    children: &[Value],
    input_type: &str,
) -> XOut<()> {
    let matches = eval_nodes_at(xc, None, xpath)?;
    for node in matches {
        let XNode::Element(el) = node else {
            continue;
        };
        let new_children = children_to_nodes(xc, children, input_type)?;
        let existing: Vec<ChildOfElement<'d>> = el
            .children()
            .into_iter()
            .filter(|c| !matches!(c, ChildOfElement::Text(_)))
            .collect();
        let equal = existing.len() == new_children.len()
            && existing.iter().zip(&new_children).all(|(a, b)| {
                child_to_string(*a, Some(&xc.ns_decls)) == child_to_string(*b, Some(&xc.ns_decls))
            });
        if !equal {
            let lead = leading_text(el);
            let mut kids: Vec<ChildOfElement<'d>> = vec![];
            if let Some(t) = lead {
                kids.push(ChildOfElement::Text(xc.doc.create_text(&t)));
            }
            kids.extend(new_children);
            el.replace_children(kids);
        }
    }
    Ok(())
}

fn insert_target_children<'d>(
    xc: &XC<'_, 'd>,
    xpath: &str,
    children: Vec<ChildOfElement<'d>>,
    insertbefore: bool,
    insertafter: bool,
) -> XOut<()> {
    let nodes: Vec<Element<'d>> = eval_nodes_at(xc, None, xpath)?
        .into_iter()
        .filter_map(|n| n.element())
        .collect();
    if nodes.is_empty() {
        return Ok(());
    }
    let target = if insertbefore {
        nodes[0]
    } else {
        *nodes.last().unwrap()
    };
    let parent = nodes[0]
        .parent()
        .and_then(|p| p.element())
        .ok_or_else(|| anyhow!("insert target has no parent element"))?;
    let kids = parent.children();
    let mut idx = kids
        .iter()
        .position(|c| matches!(c, ChildOfElement::Element(e) if *e == target))
        .unwrap_or(kids.len());
    if insertafter {
        idx += 1;
    }
    // lxml inserts after the matched element before its tail; our child list has
    // explicitly separated text nodes, so place after the element node.
    insert_children_at(parent, idx, children);
    Ok(())
}

fn do_print_match<'d>(xc: &XC<'_, 'd>, xpath: &str) -> XOut<Res> {
    let nodes = eval_nodes_at(xc, None, xpath)?;
    let mut paths = Vec::new();
    for n in &nodes {
        match node_path(*n) {
            Some(p) => paths.push(p),
            None => bail!(
                "Argument 'element' has incorrect type (expected lxml.etree._Element, got lxml.etree._ElementUnicodeResult)"
            ),
        }
    }
    let msg = format!("selector '{xpath}' match: {}", json_array_strings(&paths));
    let matches: Vec<Value> = paths.into_iter().map(Value::String).collect();
    finish(xc, 0, Some(matches), Some(msg.into()))
}

fn count_nodes<'d>(xc: &XC<'_, 'd>, xpath: &str) -> XOut<Res> {
    let expr = format!("count(/{xpath})");
    let v = eval_value_at(xc, None, &expr)?;
    let hits = match v {
        SxdValue::Number(n) => n as i64,
        other => other.number() as i64,
    };
    let msg = format!("found {hits} nodes");
    finish(xc, hits, None, Some(msg.into()))
}

fn get_element_text<'d>(xc: &XC<'_, 'd>, xpath: &str) -> XOut<Res> {
    let nodes = eval_nodes_at(xc, None, xpath)?;
    let mut elems = Vec::with_capacity(nodes.len());
    for n in nodes {
        let XNode::Element(e) = n else {
            bail!("Xpath {xpath} does not reference a node!");
        };
        elems.push(e);
    }
    if elems.is_empty() {
        bail!("Xpath {xpath} does not reference a node!");
    }
    let mut matches = Vec::new();
    for e in elems {
        let mut m = Map::new();
        m.insert(
            elem_name(e),
            leading_text(e).map(Value::String).unwrap_or(Value::Null),
        );
        matches.push(Value::Object(m));
    }
    let n = matches.len() as i64;
    finish(xc, n, Some(matches), Some(Value::from(n)))
}

fn get_element_attr<'d>(xc: &XC<'_, 'd>, xpath: &str) -> XOut<Res> {
    let nodes = eval_nodes_at(xc, None, xpath)?;
    let mut elems = Vec::with_capacity(nodes.len());
    for n in nodes {
        let XNode::Element(e) = n else {
            bail!("Xpath {xpath} does not reference a node!");
        };
        elems.push(e);
    }
    if elems.is_empty() {
        bail!("Xpath {xpath} does not reference a node!");
    }
    let mut matches = Vec::new();
    for e in elems {
        let mut am = Map::new();
        for attr in e.attributes() {
            am.insert(attr_name_owned(attr), attr.value().into());
        }
        let mut m = Map::new();
        m.insert(elem_name(e), Value::Object(am));
        matches.push(Value::Object(m));
    }
    let n = matches.len() as i64;
    finish(xc, n, Some(matches), Some(Value::from(n)))
}

fn make_pretty<'d>(xc: &XC<'_, 'd>) -> XOut<Res> {
    let xml_string = serialize_doc(&xc.doc, true, xc.doctype.as_deref(), Some(&xc.ns_decls));
    let mut r = res(false);
    if let Some(path) = &xc.path {
        if xml_string.as_bytes() != xc.source.as_bytes() {
            r.insert("changed".into(), true.into());
            if !xc.mctx.check {
                if let Some(b) = crate::modules::make_backup(xc.a, xc.mctx, path)? {
                    r.insert("backup_file".into(), b.into());
                }
                xc.mctx.conn.put(path, xml_string.as_bytes(), None)?;
            }
        }
    } else if let Some(orig) = &xc.xmlstring {
        r.insert("xmlstring".into(), xml_string.clone().into());
        if xml_string != *orig {
            r.insert("changed".into(), true.into());
        }
    }
    Ok(r)
}

pub(super) fn xml(a: &Args, ctx: &Ctx) -> Result<Res> {
    let path = st_any(a, &["path", "dest", "file"]);
    let xmlstring = st(a, "xmlstring");
    let xpath = st(a, "xpath");
    let state = st(a, "state")
        .or_else(|| st(a, "ensure"))
        .unwrap_or_else(|| "present".into());
    let input_type = st(a, "input_type").unwrap_or_else(|| "yaml".into());
    let content = st(a, "content");
    let count = bo(a, "count", false);
    let print_match = bo(a, "print_match", false);
    let pretty_print = bo(a, "pretty_print", false);
    let insertbefore = bo(a, "insertbefore", false);
    let insertafter = bo(a, "insertafter", false);
    let create_if_missing = bo(a, "create_if_missing", true);

    if state != "absent" && state != "present" {
        bail!("value of state must be one of: absent, present, got: {state}");
    }
    if input_type != "xml" && input_type != "yaml" {
        bail!("value of input_type must be one of: xml, yaml, got: {input_type}");
    }
    if let Some(c) = &content
        && c != "attribute"
        && c != "text"
    {
        bail!("value of content must be one of: attribute, text, got: {c}");
    }
    if path.is_some() && xmlstring.is_some() {
        bail!("parameters are mutually exclusive: path|xmlstring");
    }
    if insertbefore && insertafter {
        bail!("parameters are mutually exclusive: insertbefore|insertafter");
    }
    if path.is_none() && xmlstring.is_none() {
        bail!("No XML source provided; specify 'path' or 'xmlstring'.");
    }
    let add_children = match a.get("add_children") {
        None | Some(Value::Null) => None,
        Some(Value::Array(v)) => Some(v.clone()),
        Some(v) if v.as_str() == Some("") => None,
        Some(v) => Some(vec![v.clone()]),
    };
    let set_children = match a.get("set_children") {
        None | Some(Value::Null) => None,
        Some(Value::Array(v)) => Some(v.clone()),
        Some(v) => Some(vec![v.clone()]),
    };
    let value = a.get("value").filter(|v| !v.is_null()).cloned();
    let attribute = a.get("attribute").filter(|v| !v.is_null()).map(raw_string);

    if add_children.is_some() && xpath.is_none() {
        bail!("missing required arguments: xpath");
    }
    if attribute.is_some() && value.is_none() {
        bail!("missing required arguments: value");
    }
    if content.is_some() && xpath.is_none() {
        bail!("missing required arguments: xpath");
    }
    if set_children.is_some() && xpath.is_none() {
        bail!("missing required arguments: xpath");
    }
    if value.is_some() && xpath.is_none() {
        bail!("missing required arguments: xpath");
    }
    if (count || print_match || insertbefore || insertafter) && xpath.is_none() {
        bail!("missing required arguments: xpath");
    }
    if let Some(xp) = &xpath {
        let factory = Factory::new();
        factory
            .build(xp)
            .map_err(|e| anyhow!("Syntax error in xpath expression: {xp} ({e})"))?;
    }

    let source = if let Some(xs) = &xmlstring {
        xs.clone()
    } else {
        let p = path.as_ref().unwrap();
        let exists = ctx.conn.exec(&format!("test -e {}", q(p)))?.rc == 0;
        if !exists {
            bail!("The target XML source '{p}' does not exist.");
        }
        let readable = ctx.conn.exec(&format!("test -r {}", q(p)))?.rc == 0;
        if !readable {
            bail!("The target XML source '{p}' is not readable.");
        }
        let bytes = ctx.conn.get_bytes(p)?.unwrap_or_default();
        let s = String::from_utf8_lossy(&bytes).into_owned();
        s.strip_prefix('\u{feff}').unwrap_or(&s).to_string()
    };

    let pkg = parser::parse(&source).map_err(|e| {
        anyhow!(
            "Error while parsing document: {} ({e})",
            path.clone().unwrap_or_else(|| "xml_string".into())
        )
    })?;
    let doc = pkg.as_document();
    let doctype = extract_doctype(&source);
    let scan = scan_xml_elements(&source);
    let ns_decls = apply_source_order(&doc, &scan);
    if pretty_print {
        strip_doc_blank_text(&doc);
    }
    let orig_sem = serialize_body(&doc, false, Some(&ns_decls));
    let orig_pretty = serialize_doc(&doc, true, doctype.as_deref(), Some(&ns_decls));

    let mut ns_json = Map::new();
    if let Some(Value::Object(o)) = a.get("namespaces") {
        for (k, v) in o {
            ns_json.insert(k.clone(), Value::String(raw_string(v)));
        }
    }
    let ns: Vec<(String, String)> = ns_json
        .iter()
        .map(|(k, v)| (k.clone(), raw_string(v)))
        .collect();
    let xc = XC {
        a,
        mctx: ctx,
        doc,
        ns_json,
        ns,
        path: path.clone(),
        xmlstring: xmlstring.clone(),
        xpath: xpath.clone(),
        state: state.clone(),
        pretty_print,
        doctype,
        orig_sem,
        orig_pretty,
        source,
        ns_decls,
    };

    if print_match {
        return do_print_match(&xc, xpath.as_deref().unwrap());
    }
    if count {
        return count_nodes(&xc, xpath.as_deref().unwrap());
    }
    if let Some(c) = &content {
        return match c.as_str() {
            "attribute" => get_element_attr(&xc, xpath.as_deref().unwrap()),
            _ => get_element_text(&xc, xpath.as_deref().unwrap()),
        };
    }
    if state == "absent" {
        delete_xpath_target(&xc, xpath.as_deref().unwrap())?;
        return finish(&xc, 0, None, None);
    }
    if let Some(ch) = &set_children {
        set_target_children_inner(&xc, xpath.as_deref().unwrap(), ch, &input_type)?;
        return finish(&xc, 0, None, None);
    }
    if let Some(ch) = &add_children {
        let xp = xpath.as_deref().unwrap();
        if is_node_at(&xc, None, xp)? {
            if insertbefore || insertafter {
                let new_kids = children_to_nodes(&xc, ch, &input_type)?;
                insert_target_children(&xc, xp, new_kids, insertbefore, insertafter)?;
            } else {
                for node in eval_nodes_at(&xc, None, xp)? {
                    if let XNode::Element(el) = node {
                        let new_kids = children_to_nodes(&xc, ch, &input_type)?;
                        for k in new_kids {
                            el.append_child(k);
                        }
                    }
                }
            }
        }
        return finish(&xc, 0, None, None);
    }
    if let Some(val) = &value {
        set_target_inner(
            &xc,
            xpath.as_deref().unwrap(),
            attribute.as_deref(),
            val,
            create_if_missing,
        )?;
        return finish(&xc, 0, None, None);
    }
    if let Some(xp) = &xpath {
        ensure_xpath_exists(&xc, xp)?;
        return finish(&xc, 0, None, None);
    }
    if pretty_print {
        return make_pretty(&xc);
    }
    bail!("Don't know what to do")
}
