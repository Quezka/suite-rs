//! small element tree with python `xml.etree.ElementTree` behaviour: parse, `tostring`, `indent`
//! => a .gan written by the rust gantry = byte for byte what the python one wrote

#[derive(Clone, Debug, PartialEq, Default)]
pub struct El {
    pub tag: String,
    /// insertion order
    pub attrs: Vec<(String, String)>,
    pub text: Option<String>,
    pub children: Vec<El>,
    pub tail: Option<String>,
}

impl El {
    pub fn new(tag: &str) -> El {
        El { tag: tag.into(), ..Default::default() }
    }

    pub fn with(tag: &str, attrs: &[(&str, String)]) -> El {
        El { tag: tag.into(), attrs: attrs.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(), ..Default::default() }
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
    }

    /// = python `el.set` (replaces in place, else appends)
    pub fn set(&mut self, key: &str, value: impl Into<String>) {
        let value = value.into();
        match self.attrs.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.attrs.push((key.into(), value)),
        }
    }

    pub fn find(&self, tag: &str) -> Option<&El> {
        self.children.iter().find(|c| c.tag == tag)
    }

    pub fn find_mut(&mut self, tag: &str) -> Option<&mut El> {
        self.children.iter_mut().find(|c| c.tag == tag)
    }

    pub fn findall<'a>(&'a self, tag: &'a str) -> impl Iterator<Item = &'a El> + 'a {
        self.children.iter().filter(move |c| c.tag == tag)
    }

    /// `a/b` paths like `findall("resources/resource")`
    pub fn findall_path(&self, path: &str) -> Vec<&El> {
        let mut nodes = vec![self];
        for part in path.split('/') {
            nodes = nodes.into_iter().flat_map(|n| n.children.iter().filter(move |c| c.tag == part)).collect();
        }
        nodes
    }

    pub fn find_path(&self, path: &str) -> Option<&El> {
        self.findall_path(path).into_iter().next()
    }

    pub fn find_path_mut(&mut self, path: &str) -> Option<&mut El> {
        let mut node = self;
        for part in path.split('/') {
            node = node.children.iter_mut().find(|c| c.tag == part)?;
        }
        Some(node)
    }

    pub fn push(&mut self, child: El) -> &mut El {
        self.children.push(child);
        self.children.last_mut().unwrap()
    }
}

/// = python `ET.fromstring` (comments + processing instructions dropped)
pub fn parse(text: &str) -> Result<El, String> {
    let doc = roxmltree::Document::parse(text).map_err(|e| e.to_string())?;
    Ok(convert(doc.root_element()))
}

fn convert(node: roxmltree::Node) -> El {
    let mut el = El { tag: node.tag_name().name().to_string(), ..Default::default() };
    for a in node.attributes() {
        el.attrs.push((a.name().to_string(), a.value().to_string()));
    }
    let mut last_child: Option<usize> = None;
    for child in node.children() {
        if child.is_element() {
            el.children.push(convert(child));
            last_child = Some(el.children.len() - 1);
        } else if child.is_text() {
            let t = child.text().unwrap_or("");
            match last_child {
                None => el.text = Some(el.text.take().unwrap_or_default() + t),
                Some(i) => {
                    let c = &mut el.children[i];
                    c.tail = Some(c.tail.take().unwrap_or_default() + t);
                }
            }
        }
    }
    el
}

fn escape_text(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
}

fn escape_attr(s: &str, out: &mut String) {
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\r' => out.push_str("&#13;"),
            '\n' => out.push_str("&#10;"),
            '\t' => out.push_str("&#09;"),
            _ => out.push(c),
        }
    }
}

fn write(el: &El, out: &mut String) {
    out.push('<');
    out.push_str(&el.tag);
    for (k, v) in &el.attrs {
        out.push(' ');
        out.push_str(k);
        out.push_str("=\"");
        escape_attr(v, out);
        out.push('"');
    }
    let text = el.text.as_deref().filter(|t| !t.is_empty());
    if text.is_none() && el.children.is_empty() {
        out.push_str(" />");
    } else {
        out.push('>');
        if let Some(t) = text {
            escape_text(t, out);
        }
        for c in &el.children {
            write(c, out);
        }
        out.push_str("</");
        out.push_str(&el.tag);
        out.push('>');
    }
    if let Some(t) = el.tail.as_deref() {
        escape_text(t, out);
    }
}

/// = python `ET.tostring(el, encoding="unicode")` (the element's own tail included, as python does)
pub fn tostring(el: &El) -> String {
    let mut out = String::new();
    write(el, &mut out);
    out
}

fn blank(s: &Option<String>) -> bool {
    s.as_deref().is_none_or(|t| t.trim().is_empty())
}

/// = python `ET.indent(root, space)`
pub fn indent(root: &mut El, space: &str) {
    fn children(el: &mut El, level: usize, space: &str) {
        let child_indent = format!("\n{}", space.repeat(level + 1));
        if blank(&el.text) {
            el.text = Some(child_indent.clone());
        }
        for c in el.children.iter_mut() {
            if !c.children.is_empty() {
                children(c, level + 1, space);
            }
            if blank(&c.tail) {
                c.tail = Some(child_indent.clone());
            }
        }
        if let Some(last) = el.children.last_mut() {
            if blank(&last.tail) {
                last.tail = Some(format!("\n{}", space.repeat(level)));
            }
        }
    }
    if !root.children.is_empty() {
        children(root, 0, space);
    }
}

/// = gantry python `_raw`: whitespace-only text + every tail dropped, one line
pub fn raw(el: &El) -> String {
    fn strip(el: &mut El) {
        el.tail = None;
        if blank(&el.text) {
            el.text = None;
        }
        for c in el.children.iter_mut() {
            strip(c);
        }
    }
    let mut clone = el.clone();
    strip(&mut clone);
    tostring(&clone)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_like_elementtree() {
        let mut el = parse("<a x=\"1&amp;2\"><b/>  <c y='q\"'>t</c><!-- gone --></a>").unwrap();
        assert_eq!(raw(&el), "<a x=\"1&amp;2\"><b /><c y=\"q&quot;\">t</c></a>");
        el.tail = None;
        indent(&mut el, "    ");
        assert_eq!(tostring(&el), "<a x=\"1&amp;2\">\n    <b />\n    <c y=\"q&quot;\">t</c>\n</a>");
    }
}
