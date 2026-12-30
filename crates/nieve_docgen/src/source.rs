use crate::{Audience, Block, Component, Page};
use psychoscript::Runtime;
use satteri_arena::{Arena, Mdast};
use satteri_ast::mdast::*;
use serde_json::{Value, json};

pub(super) fn position(text: &str, offset: usize) -> (usize, usize) {
    let prefix = &text[..offset];
    (
        prefix.matches('\n').count() + 1,
        prefix
            .rsplit('\n')
            .next()
            .unwrap_or("")
            .encode_utf16()
            .count()
            + 1,
    )
}

struct Pending {
    line: usize,
    audience: Audience,
    props: Value,
    inline: Option<(usize, String)>,
    markdown: Option<String>,
}

#[derive(Default)]
struct Compiler {
    blocks: Vec<Pending>,
    script: String,
    locations: Vec<(usize, usize)>,
    expressions: Vec<(usize, String)>,
}

impl Compiler {
    // Keep an origin for each generated line, including multiline component props.
    fn emit(&mut self, js: &str, line: usize, col: usize) {
        for (i, part) in js.split('\n').enumerate() {
            self.locations
                .push((line + i, if i == 0 { col } else { 1 }));
            self.script.push_str(part);
            self.script.push('\n');
        }
    }
    fn visit(
        &mut self,
        tree: &Arena<Mdast>,
        id: u32,
        text: &str,
        audience: Audience,
    ) -> Result<(), String> {
        let node = tree.get_node(id);
        let data = tree.get_type_data(id);
        let line = node.start_line as usize;
        let start = node.start_offset as usize;
        let raw = &text[start..node.end_offset as usize];
        let mut block = Pending {
            line,
            audience,
            props: json!({}),
            inline: None,
            markdown: None,
        };
        match MdastNodeType::from_u8(node.node_type) {
            Some(MdastNodeType::MdxjsEsm) => {
                let code = raw.strip_prefix("export ").unwrap_or(raw);
                self.emit(code, line, raw.len() - code.len() + 1);
                return Ok(());
            }
            Some(MdastNodeType::MdxJsxFlowElement) => {
                let name = tree.get_str(decode_mdx_jsx_element_name(data));
                let children = tree.get_children(id);
                if matches!(name, "Human" | "Agent") {
                    if audience != Audience::Shared || decode_mdx_jsx_attr_count(data) != 0 {
                        return Err(format!(
                            "{line}: audience blocks cannot be nested or take props"
                        ));
                    }
                    let selected = if name == "Human" {
                        Audience::Human
                    } else {
                        Audience::Agent
                    };
                    for &child in children {
                        self.visit(tree, child, text, selected)?
                    }
                    return Ok(());
                }
                block.props["component"] = json!(name);
                let mut cursor = 0;
                for i in 0..decode_mdx_jsx_attr_count(data) {
                    let (kind, key, value) = decode_mdx_jsx_attr(data, i);
                    let key = tree.get_str(key);
                    let value = tree.get_str(value);
                    if block.props.get(key).is_some() {
                        return Err(format!("{line}: duplicate or reserved prop {key}"));
                    }
                    block.props[key] = match kind {
                        MDX_ATTR_BOOLEAN_PROP => json!(true),
                        MDX_ATTR_LITERAL_PROP => json!(value),
                        MDX_ATTR_EXPRESSION_PROP => {
                            let offset = cursor
                                + raw[cursor..]
                                    .find(&format!("{{{value}}}"))
                                    .ok_or_else(|| format!("{line}: cannot locate {key}"))?
                                + 1;
                            cursor = offset + value.len();
                            let (row, col) = position(text, start + offset);
                            self.emit(
                                &format!("const __prop{} = (", self.expressions.len()),
                                line,
                                1,
                            );
                            self.emit(value, row, col);
                            self.emit(");", line, 1);
                            self.expressions.push((self.blocks.len(), key.to_string()));
                            Value::Null
                        }
                        _ => return Err(format!("{line}: unsupported spread attribute")),
                    };
                }
                if name == "File" {
                    let [child] = children else {
                        return Err(format!("{line}: expected one Nieve fence"));
                    };
                    let code_node = tree.get_node(*child);
                    if code_node.node_type != MdastNodeType::Code as u8 {
                        return Err(format!("{line}: expected a code fence"));
                    }
                    let code = decode_code_data(tree.get_type_data(*child));
                    if tree.get_str(code.lang) != "nieve" {
                        return Err(format!("{line}: expected a nieve fence"));
                    }
                    block.inline = Some((
                        code_node.start_line as usize + 1,
                        tree.get_str(code.value).into(),
                    ));
                } else if !children.is_empty() {
                    return Err(format!("{line}: unexpected children of {name}"));
                }
            }
            Some(MdastNodeType::MdxFlowExpression) => {
                return Err(format!("{line}: use expressions in component props"));
            }
            _ => block.markdown = Some(raw.to_owned()),
        }
        self.blocks.push(block);
        Ok(())
    }

    fn finish(mut self, runtime: &Runtime, path: &str) -> Result<Vec<Block>, String> {
        let vars = (0..self.expressions.len())
            .map(|i| format!("__prop{i}"))
            .collect::<Vec<_>>()
            .join(",");
        self.emit(&format!("return [{vars}];"), 1, 1);
        let output = runtime.execute(self.script.as_str());
        let values = output.json().map_err(|error| {
            let (line, column) = error.location.unwrap_or((1, 1));
            let (row, base) = self
                .locations
                .get(line as usize - 1)
                .copied()
                .unwrap_or((1, 1));
            format!(
                "{row}:{}: {}",
                base + column as usize - 1,
                error.message_lossy()
            )
        })?;
        if output.truncated || values.as_array().map(Vec::len) != Some(self.expressions.len()) {
            return Err("incomplete MDX evaluation".into());
        }
        for ((index, key), value) in self.expressions.into_iter().zip(values.as_array().unwrap()) {
            self.blocks[index].props[key] = value.clone()
        }
        let mut blocks = Vec::new();
        for pending in self.blocks {
            let line = pending.line;
            let mut related = Vec::new();
            let mut checked = false;
            let prose = pending.markdown.is_some();
            let (markdown, viewer) = if let Some(raw) = pending.markdown {
                (raw, None)
            } else {
                let component = serde_json::from_value::<Component>(pending.props)
                    .map_err(|e| format!("{line}: {e}"))?;
                if let Component::Related { topics } = &component {
                    related.clone_from(topics);
                }
                checked = matches!(component, Component::CodeView(_) | Component::File { .. });
                component
                    .render(pending.inline, path)
                    .map_err(|e| format!("{line}: {e}"))?
            };
            blocks.push(Block {
                related,
                checked,
                prose,
                line,
                audience: pending.audience,
                markdown,
                viewer,
            });
        }
        Ok(blocks)
    }
}

pub(super) fn compile(path: &str, source: &str, runtime: &Runtime) -> Result<Page, String> {
    let text = source.trim_start_matches('\u{feff}');
    let (tree, errors) = satteri_parser::parse(text, satteri_parser::MDX_OPTIONS);
    if let Some(error) = errors.first() {
        let (line, col) = position(text, error.offset);
        return Err(format!("{path}:{line}:{col}: {}", error.message));
    }
    let mut compiler = Compiler::default();
    let mut metadata = None;
    for &id in tree.get_children(0) {
        let node = tree.get_node(id);
        if node.node_type == MdastNodeType::Yaml as u8 {
            let yaml = &text[node.start_offset as usize..node.end_offset as usize];
            metadata = Some(
                serde_yaml_ng::from_str(yaml.trim().trim_end_matches("---"))
                    .map_err(|e| format!("{path}: {e}"))?,
            );
        } else {
            compiler
                .visit(&tree, id, text, Audience::Shared)
                .map_err(|e| format!("{path}:{e}"))?;
        }
    }
    Ok(Page {
        metadata: metadata.ok_or_else(|| format!("{path}: missing frontmatter"))?,
        path: path.into(),
        blocks: compiler
            .finish(runtime, path)
            .map_err(|e| format!("{path}:{e}"))?,
    })
}
