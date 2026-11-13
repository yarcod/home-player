//! Parses every `../locales/<tag>/*.ftl` at build time (a syntax error or a
//! duplicate key fails the build) and generates `i18n_generated.rs`: the
//! language list, the embedded sources, the key lists and `t::*` functions.
use fluent_syntax::ast::{Entry, Expression, InlineExpression, Pattern, PatternElement};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::Path;

fn variables_in_pattern(p: &Pattern<&str>, out: &mut Vec<String>) {
    for el in &p.elements {
        if let PatternElement::Placeable { expression } = el {
            variables_in_expression(expression, out);
        }
    }
}

fn variables_in_expression(e: &Expression<&str>, out: &mut Vec<String>) {
    match e {
        Expression::Inline(i) => variables_in_inline(i, out),
        Expression::Select { selector, variants } => {
            variables_in_inline(selector, out);
            for v in variants {
                variables_in_pattern(&v.value, out);
            }
        }
    }
}

fn variables_in_inline(i: &InlineExpression<&str>, out: &mut Vec<String>) {
    match i {
        InlineExpression::VariableReference { id } => {
            if !out.iter().any(|v| v == id.name) {
                out.push(id.name.to_string());
            }
        }
        InlineExpression::Placeable { expression } => variables_in_expression(expression, out),
        InlineExpression::FunctionReference { arguments, .. } => {
            for a in &arguments.positional {
                variables_in_inline(a, out);
            }
            for n in &arguments.named {
                variables_in_inline(&n.value, out);
            }
        }
        _ => {}
    }
}

/// Parsed messages of one language: (key, variables in order of appearance).
fn load(dir: &Path) -> (Vec<(String, Vec<String>)>, Vec<String>) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.extension().is_some_and(|x| x == "ftl"))
        .collect();
    files.sort();
    let mut messages: Vec<(String, Vec<String>)> = Vec::new();
    let mut seen = BTreeSet::new();
    let mut paths = Vec::new();
    for path in files {
        let src = std::fs::read_to_string(&path).unwrap();
        let resource = fluent_syntax::parser::parse(src.as_str()).unwrap_or_else(|(_, errs)| {
            panic!("{}: invalid Fluent syntax: {errs:?}", path.display())
        });
        for entry in &resource.body {
            if let Entry::Message(m) = entry {
                if !seen.insert(m.id.name.to_string()) {
                    panic!("{}: duplicate key `{}`", path.display(), m.id.name);
                }
                let mut vars = Vec::new();
                if let Some(v) = &m.value {
                    variables_in_pattern(v, &mut vars);
                }
                messages.push((m.id.name.to_string(), vars));
            }
        }
        paths.push(path.canonicalize().unwrap().display().to_string());
    }
    (messages, paths)
}

fn main() {
    println!("cargo:rerun-if-changed=../locales");
    let root = Path::new("../locales");
    let mut tags: Vec<String> = std::fs::read_dir(root)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.is_dir())
        .map(|p| p.file_name().unwrap().to_string_lossy().to_string())
        .collect();
    tags.sort();

    let mut languages = String::new();
    let mut files = String::new();
    let mut keys = String::new();
    let mut vars_out = String::new();
    let mut english = Vec::new();
    for tag in &tags {
        let dir = root.join(tag);
        let (messages, paths) = load(&dir);
        // Self-name: the `language-name` message, read straight from the source.
        let name = paths
            .iter()
            .flat_map(|p| std::fs::read_to_string(p).unwrap().lines().map(String::from).collect::<Vec<_>>())
            .find_map(|l| l.strip_prefix("language-name = ").map(|s| s.trim().to_string()))
            .unwrap_or_else(|| panic!("locales/{tag}: missing `language-name`"));
        writeln!(languages, "    ({tag:?}, {name:?}),").unwrap();
        let includes: Vec<String> = paths.iter().map(|p| format!("include_str!({p:?})")).collect();
        writeln!(files, "    ({tag:?}, &[{}]),", includes.join(", ")).unwrap();
        let ks: Vec<String> = messages.iter().map(|(k, _)| format!("{k:?}")).collect();
        writeln!(keys, "    ({tag:?}, &[{}]),", ks.join(", ")).unwrap();
        let entries: Vec<String> = messages
            .iter()
            .map(|(k, vs)| {
                let mut vs = vs.clone();
                vs.sort();
                format!("({k:?}, &{vs:?})")
            })
            .collect();
        writeln!(vars_out, "    ({tag:?}, &[{}]),", entries.join(", ")).unwrap();
        if tag == "en" {
            english = messages;
        }
    }
    assert!(!english.is_empty(), "locales/en has no messages");

    let mut out = String::new();
    writeln!(out, "pub const LANGUAGES: &[(&str, &str)] = &[\n{languages}];").unwrap();
    writeln!(out, "pub const FILES: &[(&str, &[&str])] = &[\n{files}];").unwrap();
    writeln!(out, "pub const KEYS: &[(&str, &[&str])] = &[\n{keys}];").unwrap();
    writeln!(out, "pub const VARIABLES: &[(&str, &[(&str, &[&str])])] = &[\n{vars_out}];").unwrap();
    writeln!(out, "pub mod t {{\n    use fluent_bundle::{{FluentArgs, FluentValue}};").unwrap();
    for (key, vars) in &english {
        if key.starts_with('-') {
            continue;
        }
        let name = key.replace('-', "_");
        let params: Vec<String> = vars
            .iter()
            .map(|v| format!("arg_{}: impl Into<FluentValue<'static>>", v.replace('-', "_")))
            .collect();
        writeln!(out, "    pub fn {name}({}) -> String {{", params.join(", ")).unwrap();
        if vars.is_empty() {
            writeln!(out, "        super::tr({key:?}, None)").unwrap();
        } else {
            writeln!(out, "        let mut args = FluentArgs::new();").unwrap();
            for v in vars {
                writeln!(out, "        args.set({v:?}, arg_{}.into());", v.replace('-', "_")).unwrap();
            }
            writeln!(out, "        super::tr({key:?}, Some(&args))").unwrap();
        }
        writeln!(out, "    }}").unwrap();
    }
    writeln!(out, "}}").unwrap();
    let dest = Path::new(&std::env::var("OUT_DIR").unwrap()).join("i18n_generated.rs");
    std::fs::write(dest, out).unwrap();
}
