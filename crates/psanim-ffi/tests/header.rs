//! `include/psanim.h` is written by hand: this test fails if it and the
//! exported functions in `src/lib.rs` (or the options struct) disagree.

use std::collections::BTreeSet;

const LIB: &str = include_str!("../src/lib.rs");
const HEADER: &str = include_str!("../include/psanim.h");

/// A C type for a Rust type in an exported signature.
fn c_type(rust: &str) -> String {
    let t = rust.split_whitespace().collect::<Vec<_>>().join(" ");
    let (prefix, base) = if let Some(b) = t.strip_prefix("*const ") {
        ("const ", b)
    } else if let Some(b) = t.strip_prefix("*mut ") {
        ("", b)
    } else {
        ("", t.as_str())
    };
    let base = match base {
        "PsanimMovie" => "psanim_movie",
        "PsanimOptions" => "psanim_options",
        "c_char" => "char",
        "u8" => "uint8_t",
        "u32" => "uint32_t",
        "f32" => "float",
        "i32" => "int32_t",
        "usize" => "size_t",
        "f64" => "double",
        "" => "void",
        other => panic!("no C type for {other}"),
    };
    let star = if t.starts_with('*') { " *" } else { "" };
    format!("{prefix}{base}{star}")
}

/// Split a parameter list at its top-level commas.
fn params(list: &str) -> Vec<String> {
    list.split(',')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(str::to_string)
        .collect()
}

/// `ret name(type, type)` for every `extern "C" fn` in the Rust source.
fn rust_signatures() -> BTreeSet<String> {
    let mut out = BTreeSet::new();
    let mut rest = LIB;
    while let Some(i) = rest.find("extern \"C\" fn ") {
        rest = &rest[i + "extern \"C\" fn ".len()..];
        let open = rest.find('(').unwrap();
        let name = rest[..open].trim().to_string();
        let close = rest.find(')').unwrap();
        let args: Vec<String> = params(&rest[open + 1..close])
            .iter()
            .map(|p| c_type(p.split_once(':').unwrap().1))
            .collect();
        let brace = rest.find('{').unwrap();
        let ret = rest[close + 1..brace].trim();
        let ret = ret.strip_prefix("->").unwrap_or("").trim();
        let args = if args.is_empty() {
            "void".to_string()
        } else {
            args.join(", ")
        };
        out.insert(format!("{} {name}({args})", c_type(ret)));
    }
    out
}

/// Drop the parameter's name from a C parameter: `const char *name`.
fn c_param_type(p: &str) -> String {
    let p = p.trim();
    if p == "void" {
        return p.into();
    }
    let cut = p
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap();
    let ty = p[..=cut].trim();
    // `const char *` with the star kept apart from the base.
    ty.replace('*', " *")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// The same form for every prototype in the header.
fn header_signatures() -> BTreeSet<String> {
    let mut code = String::new();
    // Drop comments and preprocessor lines.
    let mut rest = HEADER;
    while let Some(i) = rest.find("/*") {
        code.push_str(&rest[..i]);
        rest = &rest[i + 2..];
        rest = &rest[rest.find("*/").unwrap() + 2..];
    }
    code.push_str(rest);
    let code: String = code
        .lines()
        .filter(|l| !l.trim_start().starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ");
    let mut out = BTreeSet::new();
    for decl in code.split(';') {
        let decl = decl.split_whitespace().collect::<Vec<_>>().join(" ");
        // Skip `typedef ... psanim_...` and the struct.
        if decl.contains("typedef") || decl.contains('{') {
            continue;
        }
        let Some(open) = decl.find('(') else {
            continue;
        };
        let head = decl[..open].trim_end();
        let start = head
            .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
            .map_or(0, |i| i + 1);
        if !head[start..].starts_with("psanim_") {
            continue;
        }
        let name = &decl[start..open];
        let ret = decl[..start].trim().replace('*', " *");
        let ret = ret.split_whitespace().collect::<Vec<_>>().join(" ");
        let close = decl.rfind(')').unwrap();
        let args: Vec<String> = params(&decl[open + 1..close])
            .iter()
            .map(|p| c_param_type(p))
            .collect();
        out.insert(format!("{ret} {name}({})", args.join(", ")));
    }
    out
}

#[test]
fn the_header_declares_exactly_the_exported_functions() {
    let rust = rust_signatures();
    let c = header_signatures();
    assert!(rust.len() >= 20, "{rust:#?}");
    let only_rust: Vec<_> = rust.difference(&c).collect();
    let only_c: Vec<_> = c.difference(&rust).collect();
    assert!(
        only_rust.is_empty() && only_c.is_empty(),
        "header and src/lib.rs disagree\nonly in Rust: {only_rust:#?}\nonly in the header: {only_c:#?}"
    );
}

#[test]
fn the_header_names_the_busy_thread_limit() {
    let line = HEADER
        .lines()
        .find(|l| l.starts_with("#define PSANIM_MAX_BUSY_THREADS"))
        .unwrap();
    let n: usize = line.rsplit(' ').next().unwrap().parse().unwrap();
    assert_eq!(n, psanim_ffi::MAX_BUSY_THREADS);
}

#[test]
fn the_header_options_struct_matches() {
    let body = |src: &str, start: &str| -> Vec<(String, String)> {
        let s = &src[src.find(start).unwrap()..];
        let s = &s[s.find('{').unwrap() + 1..s.find('}').unwrap()];
        s.lines()
            .map(|l| {
                l.split("//")
                    .next()
                    .unwrap()
                    .split("/*")
                    .next()
                    .unwrap()
                    .trim()
            })
            .filter(|l| !l.is_empty())
            .map(|l| {
                let l = l.trim_end_matches([';', ',']);
                if let Some((n, t)) = l.split_once(':') {
                    let n = n.trim().trim_start_matches("pub ").to_string();
                    (n, c_type(t.trim()))
                } else {
                    let (t, n) = l.rsplit_once(' ').unwrap();
                    (n.to_string(), t.trim().to_string())
                }
            })
            .collect()
    };
    let rust = body(LIB, "pub struct PsanimOptions");
    let c = body(HEADER, "typedef struct psanim_options");
    assert_eq!(rust, c);
    assert_eq!(rust.len(), 6);
}
