// The commands written in the documentation, against the parser that would
// read them (#710). The `postscript` fences run in
// `crates/psanim/tests/docs.rs`; here the other fences and the inline code
// of `docs/`, `skills/`, `README.md` and `plugin/README.md` are read for
// `psanim` commands, and each goes through the program's own dispatch and
// argument parsing, which stops before it does anything ([`crate::parsed`]).
// So there is no list of commands or options here to go stale.
//
// Checked: the command, every option, that an option which takes a value
// has one, and what the parser asks of a value (a number for `--fps`,
// `name=value` for `--param`). Not checked is what a command refuses after
// its arguments are read: `--count x`, `--sync-frames` without `--sync`, a
// missing program, an option every command reads and this one does not
// use.
//
// A fence is one of [`SHELLS`] or has no language. In one with `$ `
// prompts only the lines with a prompt are commands. A fence that shows
// the form of a command and not a command says so in its opening line,
// ```` ```text unchecked ````; inline code that starts as a command and is
// none is in [`NOT_COMMANDS`]. Both fail when there is nothing left to
// excuse.
//
// A command that runs one of the repository's `scripts/` is held against
// the script: it exists, its text has each option, and an option after
// which it shifts twice has a value.
//
// `src/main.rs` includes this file in its test module, since it needs the
// program's own functions. It is not in `src/`, all of which keys the
// gallery's film cache (`scripts/engine_id.py`). `cargo fmt` does not reach
// it: `rustfmt --edition 2024` with its path does.

use std::cell::Cell;
use std::path::{Path, PathBuf};

/// Inline code that starts like a command and is none: the file, the text.
const NOT_COMMANDS: &[(&str, &str)] = &[
    // The name of a token on crates.io.
    ("docs/RELEASING.md", "psanim release bootstrap"),
];

/// The languages of the fences that are read, besides none at all.
const SHELLS: &[&str] = &["sh", "bash", "zsh", "shell", "text", "console"];

/// Fewer commands than this means the reader stopped finding them. When
/// written it found 58 in fences, 292 in inline code and 43 that run a
/// script.
const AT_LEAST: Found = Found {
    fenced: 45,
    inline: 220,
    scripts: 30,
};

#[derive(Debug, Default, PartialEq)]
struct Found {
    fenced: usize,
    inline: usize,
    scripts: usize,
}

// --- asking the parser -----------------------------------------------------------

/// What a command fails with in place of running, once its arguments are read.
pub const PARSED: &str = "the arguments were read";

thread_local! {
    // For this thread alone: other tests of this binary run commands.
    static PARSE_ONLY: Cell<bool> = const { Cell::new(false) };
}

pub fn parse_only() -> bool {
    PARSE_ONLY.get()
}

/// What the program says to these arguments, `psanim` itself left out.
fn ask(words: &[String]) -> Result<(), String> {
    struct Off;
    impl Drop for Off {
        fn drop(&mut self) {
            PARSE_ONLY.set(false);
        }
    }
    let Some((command, rest)) = words.split_first() else {
        return Ok(()); // `psanim` alone prints its help
    };
    if command == "mcp" {
        return crate::mcp::takes(rest);
    }
    PARSE_ONLY.set(true);
    let _off = Off;
    match crate::dispatch(command, rest) {
        Err(crate::Fail::Usage(m)) if m == PARSED => Ok(()),
        Err(crate::Fail::Usage(m)) => Err(m),
        _ => Err("the command ran: it has to call `parsed` once its arguments are read".into()),
    }
}

/// A word that stands for another: `N`, `FILE`, `T0`, `<film>`, `...`.
fn stands_for_another(w: &str) -> bool {
    let caps = w.starts_with(|c: char| c.is_ascii_uppercase())
        && w.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_');
    caps || w == "..." || w == "…" || (w.starts_with('<') && w.ends_with('>'))
}

/// `--name` or `-o`; not `-14`, `-` or `--name=value`.
fn is_option(w: &str) -> bool {
    match w.strip_prefix("--") {
        Some(name) => !name.is_empty() && !name.contains('='),
        None => w.len() == 2 && w.starts_with('-') && w.ends_with(|c: char| c.is_alphabetic()),
    }
}

/// Whether the program reads `words`. A word that stands for another is
/// put right as the parser asks: a number where it wants one, `name=value`,
/// and `...` is dropped where nothing more fits. `mention`: inline code
/// that names no program (`psanim render --audio`) may end in an option
/// without its value.
fn check(words: &[String], mention: bool) -> Result<(), String> {
    // An option's value is the next word, whatever it is: `--count --json`
    // is a count of "--json" to the parser, and a value left out to a reader.
    if let Some((command, rest)) = words.split_first() {
        for w in rest
            .windows(2)
            .filter(|w| is_option(&w[0]) && is_option(&w[1]))
        {
            let alone = ask(&[command.clone(), w[0].clone()]);
            if alone.is_err_and(|why| why.contains("needs a value")) {
                return Err(format!("{} needs a value, and {} follows it", w[0], w[1]));
            }
        }
    }
    let mut words = words.to_vec();
    for _ in 0..2 * words.len() + 2 {
        let Err(why) = ask(&words) else {
            return Ok(());
        };
        if mention
            && why.contains("needs a value")
            && let Some((_, before)) = words.split_last().filter(|(l, _)| l.starts_with('-'))
        {
            // No program named yet: one more word is one.
            let named = [before, &["a.ps".to_string()]].concat();
            if ask(&named).is_ok() {
                return Ok(());
            }
        }
        // The word it does not like, in quotes in what it says.
        let at = words
            .iter()
            .skip(1)
            .position(|w| stands_for_another(w) && why.contains(&format!("'{w}'")))
            .map(|k| k + 1);
        match at {
            Some(k) if why.contains("unexpected argument") => {
                if !matches!(words[k].as_str(), "..." | "…") {
                    return Err(why);
                }
                words.remove(k);
            }
            Some(k) if why.contains("name=value") => words[k] = "a=1".into(),
            Some(k) => words[k] = "1".into(),
            None => return Err(why),
        }
    }
    Err("no end to what the parser asks for".into())
}

// --- reading a line of shell -------------------------------------------------------

/// The simple commands of a line of shell, each a list of words, quotes
/// taken off. Redirections and comments are left out; `[--port N]` is read
/// as if given, `[options]` as nothing; `<a film>` is one word. An error is
/// a quote or a bracket that does not close. With them, the word that ends a
/// here-document the line opens.
fn commands(line: &str) -> Result<(Vec<Vec<String>>, Option<String>), String> {
    let mut out = vec![Vec::new()];
    let mut word: Option<String> = None;
    let mut tag = None;
    let mut to = Next::Command;
    let mut optional = false; // inside `[--port N]`
    let c: Vec<char> = line.chars().collect();
    let mut i = 0;
    let mut end = |word: &mut Option<String>, out: &mut Vec<Vec<String>>, to: &mut Next| {
        if let Some(w) = word.take() {
            match std::mem::replace(to, Next::Command) {
                Next::Command => out.last_mut().unwrap().push(w),
                Next::File => {}
                Next::Tag => tag = Some(w.trim_start_matches('-').to_string()),
            }
        }
    };
    let find =
        |from: usize, what: char| c[from..].iter().position(|x| *x == what).map(|k| from + k);
    while i < c.len() {
        match c[i] {
            q @ ('\'' | '"') => {
                let w = word.get_or_insert_default();
                i += 1;
                loop {
                    match c.get(i) {
                        None => return Err(format!("a {q} that does not close")),
                        Some(x) if *x == q => break,
                        Some('\\') if q == '"' && i + 1 < c.len() => {
                            i += 1;
                            w.push(c[i]);
                        }
                        Some(x) => w.push(*x),
                    }
                    i += 1;
                }
            }
            '\\' if i + 1 < c.len() => {
                i += 1;
                word.get_or_insert_default().push(c[i]);
            }
            '#' if word.is_none() => break,
            '[' if word.is_none() && c.get(i + 1).is_some_and(|x| *x == '-') => optional = true,
            '[' if word.is_none() && c.get(i + 1).is_some_and(|x| x.is_ascii_lowercase()) => {
                i = find(i, ']').ok_or("a [ that does not close")?;
            }
            ']' if optional => {
                end(&mut word, &mut out, &mut to);
                optional = false;
            }
            '<' if c.get(i + 1).is_some_and(|x| x.is_ascii_alphabetic())
                && find(i, '>').is_some() =>
            {
                let e = find(i, '>').unwrap();
                word.get_or_insert_default().extend(&c[i..=e]);
                i = e;
            }
            '<' | '>' => {
                // `2>`: the number is the redirection's.
                if word
                    .as_ref()
                    .is_some_and(|w| w.chars().all(|x| x.is_ascii_digit()))
                {
                    word = None;
                }
                end(&mut word, &mut out, &mut to);
                while c.get(i + 1).is_some_and(|x| matches!(x, '<' | '>' | '&')) {
                    i += 1;
                }
                to = if c[..=i].ends_with(&['<', '<']) && !c[..=i].ends_with(&['<', '<', '<']) {
                    Next::Tag
                } else {
                    Next::File
                };
            }
            '|' | ';' | '&' | '(' | ')' | '`' => {
                end(&mut word, &mut out, &mut to);
                out.push(Vec::new());
            }
            '$' if word.is_none() && c.get(i + 1) == Some(&'(') => {}
            x if x.is_whitespace() => end(&mut word, &mut out, &mut to),
            x => word.get_or_insert_default().push(x),
        }
        i += 1;
    }
    end(&mut word, &mut out, &mut to);
    if optional {
        return Err("a [ that does not close".into());
    }
    out.retain(|w| !w.is_empty());
    Ok((out, tag))
}

/// What the next word of a line is: the command's, the file of a
/// redirection, or the end of a here-document.
enum Next {
    Command,
    File,
    Tag,
}

fn is_psanim(word: &str) -> bool {
    word.rsplit('/').next() == Some("psanim")
}

enum Command {
    Psanim(Vec<String>),
    Script(String, Vec<String>),
    Other,
}

/// What a simple command runs, past `X=1`, `time`, `bash` and such.
fn runs(words: &[String]) -> Command {
    let mut k = 0;
    while let Some(w) = words.get(k) {
        let set = w.split_once('=').is_some_and(|(n, _)| {
            !n.is_empty() && n.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        if is_psanim(w) {
            return Command::Psanim(words[k + 1..].to_vec());
        }
        if let Some(s) = w.trim_start_matches("./").strip_prefix("scripts/") {
            return Command::Script(format!("scripts/{s}"), words[k + 1..].to_vec());
        }
        let before = [
            "$", "time", "env", "exec", "nohup", "!", "do", "then", "if", "while", "bash", "sh",
            "python3", "node",
        ];
        if !set && !before.contains(&w.as_str()) {
            break;
        }
        k += 1;
    }
    Command::Other
}

// --- the repository's scripts --------------------------------------------------------

/// Whether the script takes these arguments, as far as its text tells.
fn check_script(root: &Path, script: &str, args: &[String]) -> Result<(), String> {
    let text = std::fs::read_to_string(root.join(script)).map_err(|_| "no such script")?;
    // What it does not know goes on to cargo (test.sh).
    let hands_on = text
        .lines()
        .any(|l| l.contains("cargo ") && l.contains("\"$@\""));
    for (k, a) in args.iter().enumerate() {
        let flag = a.split('=').next().unwrap_or(a);
        if !flag.starts_with("--") || flag == "--" {
            continue;
        }
        let known = text.match_indices(flag).any(|(at, _)| {
            !text[at + flag.len()..].starts_with(|c: char| c.is_ascii_alphanumeric() || c == '-')
        });
        if !known && hands_on {
            continue;
        }
        if !known {
            return Err(format!("{script} has no option {flag}"));
        }
        // `--pack) DIR="$2"; shift 2 ;;`
        let takes_value = text.lines().any(|l| {
            l.contains("shift 2")
                && l.split_once(')')
                    .is_some_and(|(arm, _)| arm.split('|').any(|f| f.trim() == flag))
        });
        if takes_value && !a.contains('=') && args.get(k + 1).is_none_or(|v| v.starts_with('-')) {
            return Err(format!("{flag} needs a value"));
        }
    }
    Ok(())
}

// --- reading Markdown -----------------------------------------------------------------

struct Reader<'a> {
    root: &'a Path,
    file: &'a str,
    found: Found,
    wrong: Vec<String>,
    /// The entries of [`NOT_COMMANDS`] this file used.
    excused: Vec<&'a str>,
}

impl Reader<'_> {
    fn say(&mut self, line: usize, text: &str, why: &str) {
        self.wrong
            .push(format!("{}:{line}: `{}`: {why}", self.file, text.trim()));
    }

    /// The commands of one line of shell, or of one piece of inline code.
    /// How many are psanim's or a script's.
    fn shell(&mut self, line: usize, text: &str, inline: bool) -> usize {
        let names_one = |words: &[String]| {
            words
                .windows(2)
                .any(|w| is_psanim(&w[0]) && check(&w[1..], true).is_ok())
        };
        let list = match commands(text) {
            Ok((l, _)) => l,
            Err(why) => {
                let words: Vec<String> = text.split_whitespace().map(str::to_string).collect();
                if inline || names_one(&words) {
                    self.say(line, text, &why);
                }
                return 0;
            }
        };
        let mut n = 0;
        for words in list {
            let result = match runs(&words) {
                Command::Psanim(args) => {
                    if inline {
                        self.found.inline += 1;
                    } else {
                        self.found.fenced += 1;
                    }
                    check(&args, inline)
                }
                Command::Script(script, args) => {
                    self.found.scripts += 1;
                    check_script(self.root, &script, &args)
                }
                // Not passed over in silence: `xargs psanim check`.
                Command::Other if names_one(&words) => {
                    Err("a psanim command this test cannot read (doc_commands.rs)".to_string())
                }
                Command::Other => continue,
            };
            n += 1;
            if let Err(why) = result {
                self.say(line, text, &why);
            }
        }
        n
    }

    /// A fence that opens at `line` with `info`.
    fn fence(&mut self, line: usize, info: &str, body: &[&str]) {
        let mut info = info.split_whitespace();
        let lang = info.next().unwrap_or("");
        let unchecked = info.chain([lang]).any(|w| w == "unchecked");
        if !(lang.is_empty() || lang == "unchecked" || SHELLS.contains(&lang)) {
            return;
        }
        let prompts = lang == "console" || body.iter().any(|l| l.trim_start().starts_with("$ "));
        let (found, wrong) = (std::mem::take(&mut self.found), self.wrong.len());
        let mut n = 0;
        let mut lines = body.iter().enumerate();
        while let Some((k, first)) = lines.next() {
            let mut text = first.trim_start().to_string();
            if prompts {
                match text.strip_prefix("$ ") {
                    Some(t) => text = t.to_string(),
                    None => continue,
                }
            }
            while text.ends_with('\\')
                && let Some((_, more)) = lines.next()
            {
                text.pop();
                text.push_str(more.trim_start());
            }
            n += self.shell(line + 1 + k, &text, false);
            // A here-document is no command. Its end is a plain word, where
            // PostScript in a `text` fence has `<< /Size`.
            if let Ok((_, Some(tag))) = commands(&text)
                && tag.starts_with(|c: char| c.is_ascii_alphabetic())
                && !lines.by_ref().any(|(_, l)| l.trim() == tag)
            {
                self.say(line + 1 + k, &text, "a here-document that does not end");
            }
        }
        if unchecked {
            self.found = Found::default();
            self.wrong.truncate(wrong);
            if n == 0 {
                self.say(line, "```", "`unchecked`, and there is no command in it");
            }
        }
        self.found.fenced += found.fenced;
        self.found.inline += found.inline;
        self.found.scripts += found.scripts;
    }

    /// The inline code of a paragraph that starts at `line`.
    fn paragraph(&mut self, line: usize, text: &str) {
        let mut rest = text;
        while let Some(open) = rest.find('`') {
            let ticks = rest[open..].len() - rest[open..].trim_start_matches('`').len();
            let after = &rest[open + ticks..];
            // Closed by as many.
            let mut close = None;
            let mut from = 0;
            while let Some(k) = after[from..].find('`').map(|k| from + k) {
                let run = after[k..].len() - after[k..].trim_start_matches('`').len();
                if run == ticks {
                    close = Some(k);
                    break;
                }
                from = k + run;
            }
            let Some(close) = close else {
                rest = after;
                continue;
            };
            let at = line + text[..text.len() - rest.len() + open].matches('\n').count();
            self.code(at, &after[..close]);
            rest = &after[close + ticks..];
        }
    }

    fn code(&mut self, line: usize, code: &str) {
        // Over a line's end in a quotation, `>` starts the next; in a table `|` is `\|`.
        let code = code.replace("\n>", "\n").replace("\\|", "|");
        let code = code.split_whitespace().collect::<Vec<_>>().join(" ");
        if let Some((_, text)) = NOT_COMMANDS
            .iter()
            .find(|(f, t)| *f == self.file && *t == code)
        {
            self.excused.push(text);
            return;
        }
        let list = match commands(&code) {
            Ok((list, _)) => list,
            // Told by `shell`, if it is a command.
            Err(_) => vec![code.split(' ').map(str::to_string).collect()],
        };
        let command = list.iter().any(|words| match runs(words) {
            // `psanim` alone is a name, `psanim = "0.3"` a line of Cargo.toml.
            Command::Psanim(args) => args.first().is_some_and(|a| a != "="),
            // A script's name alone may be a pattern (`scripts/ci_*`).
            Command::Script(_, args) => list.len() > 1 || !args.is_empty(),
            Command::Other => false,
        });
        if command {
            self.shell(line, &code, true);
        }
    }

    fn markdown(&mut self, text: &str) {
        let lines: Vec<&str> = text.lines().collect();
        let mut para: (usize, String) = (0, String::new());
        let mut i = 0;
        while i < lines.len() {
            let t = lines[i].trim_start();
            let ticks = t.len() - t.trim_start_matches('`').len();
            let fence = ticks >= 3 && !t[ticks..].contains('`');
            if fence || t.is_empty() {
                self.paragraph(para.0, &std::mem::take(&mut para.1));
            }
            if fence {
                let close = |l: &&str| {
                    let l = l.trim();
                    l.len() >= ticks && l.chars().all(|c| c == '`')
                };
                let n = lines[i + 1..]
                    .iter()
                    .position(close)
                    .unwrap_or(lines.len() - i - 1);
                self.fence(i + 1, &t[ticks..], &lines[i + 1..i + 1 + n]);
                i += n + 2;
                continue;
            }
            if !t.is_empty() {
                if para.1.is_empty() {
                    para.0 = i + 1;
                }
                para.1.push_str(t);
                para.1.push('\n');
            }
            i += 1;
        }
        self.paragraph(para.0, &para.1);
    }
}

fn read<'a>(root: &'a Path, file: &'a str, text: &str) -> Reader<'a> {
    let mut r = Reader {
        root,
        file,
        found: Found::default(),
        wrong: Vec::new(),
        excused: Vec::new(),
    };
    r.markdown(text);
    r
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn markdown_under(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if p.is_dir() {
            markdown_under(&p, out);
        } else if p.extension().is_some_and(|x| x == "md") {
            out.push(p);
        }
    }
}

#[test]
fn the_commands_in_the_docs_are_ones_the_program_reads() {
    let root = root();
    let mut files = vec![root.join("README.md"), root.join("plugin/README.md")];
    markdown_under(&root.join("docs"), &mut files);
    markdown_under(&root.join("skills"), &mut files);
    files.sort();
    let (mut found, mut wrong, mut excused) = (Found::default(), Vec::new(), Vec::new());
    for f in files {
        let name = f.strip_prefix(&root).unwrap().to_string_lossy();
        let name = name.replace('\\', "/");
        let r = read(&root, &name, &std::fs::read_to_string(&f).unwrap());
        found.fenced += r.found.fenced;
        found.inline += r.found.inline;
        found.scripts += r.found.scripts;
        wrong.extend(r.wrong);
        excused.extend(r.excused.iter().map(|t| (name.clone(), t.to_string())));
    }
    for (file, text) in NOT_COMMANDS {
        let n = excused
            .iter()
            .filter(|(f, t)| f == file && t == text)
            .count();
        if n != 1 {
            wrong.push(format!(
                "NOT_COMMANDS: `{text}` is in {file} {n} times, not once"
            ));
        }
    }
    assert!(
        wrong.is_empty(),
        "wrong commands in the docs, {}:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    assert!(
        found.fenced >= AT_LEAST.fenced
            && found.inline >= AT_LEAST.inline
            && found.scripts >= AT_LEAST.scripts,
        "{found:?} is fewer than {AT_LEAST:?}: is the reader still finding the commands?"
    );
}

// --- the reader and the check themselves ------------------------------------------------

/// What is wrong in `text`, as `LINE: code: why`.
fn wrong(text: &str) -> Vec<String> {
    let root = root();
    let r = read(&root, "docs/a.md", text);
    r.wrong
        .iter()
        .map(|w| w.trim_start_matches("docs/a.md:").to_string())
        .collect()
}

/// The mistakes that asked for this test (#710): two of psanim's, one of a
/// script's, each as it stood or would stand in a doc.
#[test]
fn the_mistakes_of_the_past_are_found() {
    for (text, why) in [
        (
            "```sh\npsanim mcp --json\n```",
            "2: `psanim mcp --json`: unknown option --json",
        ),
        (
            "Run `psanim mcp --json`.",
            "1: `psanim mcp --json`: unknown option --json",
        ),
        (
            "`psanim api --libs` lists them; `psanim api --lib pkmotion` lists one's words.",
            "1: `psanim api --lib pkmotion`: unknown option --lib",
        ),
        (
            "| wasm | the npm package: `scripts/build_npm.sh --pack` (its version) |",
            "1: `scripts/build_npm.sh --pack`: --pack needs a value",
        ),
        (
            "```sh\nscripts/build_npm.sh --pack --no-build\n```",
            "2: `scripts/build_npm.sh --pack --no-build`: --pack needs a value",
        ),
    ] {
        let w = wrong(text);
        assert!(w.len() == 1 && w[0].starts_with(why), "{text}\n{w:?}");
    }
}

#[test]
fn a_wrong_command_is_found_wherever_it_stands() {
    for (text, why) in [
        // A command that is not there, an option of another command.
        ("```\npsanim chekc a.ps\n```", "unknown command 'chekc'"),
        (
            "```sh\npsanim check a.ps --crf 20\n```",
            "unknown option --crf",
        ),
        (
            "```sh\npsanim voice thud --bands 3\n```",
            "voice takes NAME",
        ),
        // No value, one too many, one that is no number.
        (
            "```sh\npsanim render a.ps --audio\n```",
            "--audio needs a value",
        ),
        ("`psanim render a.ps --audio`", "--audio needs a value"),
        (
            "```sh\npsanim check a.ps --all 5\n```",
            "unexpected argument '5'",
        ),
        (
            "```sh\npsanim render a.ps --fps fast\n```",
            "--fps: 'fast' is not a valid number",
        ),
        (
            "```sh\npsanim render a.ps --param Text\n```",
            "--param wants name=value",
        ),
        ("`psanim mcp --timeout`", "--timeout needs a value"),
        (
            "```bash\npsanim sheet a.ps --count --json\n```",
            "--count needs a value, and --json",
        ),
        (
            "`psanim render --audio --no-sounds`",
            "--audio needs a value, and --no-sounds",
        ),
        (
            "`psanim voice thud --rate -o a.wav`",
            "--rate needs a value, and -o",
        ),
        // A here-document hides only its own lines.
        (
            "```sh\ncat <<EOF\npsanim oops\nEOF\npsanim info a.ps --oops\n```",
            "unknown option --oops",
        ),
        (
            "```sh\npsanim info a.ps --param 'x=<< /K 1 >>'\npsanim oops\n```",
            "unknown command 'oops'",
        ),
        ("```sh\ncat <<EOF\npsanim oops\n```", "does not end"),
        // Over a continued line, after a comment, a pipe, `&&`, a variable, a prompt.
        (
            "```sh\npsanim render a.ps \\\n  --oops 1  # why\n```",
            "unknown option --oops",
        ),
        (
            "```sh\ncat a.ps | psanim check - --oops\n```",
            "unknown option --oops",
        ),
        (
            "```sh\ncd x && ./target/release/psanim info a.ps --oops\n```",
            "unknown option --oops",
        ),
        (
            "```sh\nX=1 time psanim info a.ps --oops\n```",
            "unknown option --oops",
        ),
        (
            "```console\n$ psanim info a.ps --oops\n```",
            "unknown option --oops",
        ),
        (
            "```text\npsanim watch a.ps [--port N] [--oops]\n```",
            "unknown option --oops",
        ),
        (
            "1. In a list:\n\n   ```sh\n   psanim info a.ps --oops\n   ```",
            "unknown option --oops",
        ),
        (
            "over a line's `psanim info\na.ps --oops` end",
            "unknown option --oops",
        ),
        (
            "> quoted `psanim info\n> a.ps --oops` text",
            "unknown option --oops",
        ),
        // Behind another command, in inline code too.
        ("`cat a.ps | psanim chekc -`", "unknown command 'chekc'"),
        (
            "`cargo build && psanim info a.ps --oops`",
            "unknown option --oops",
        ),
        // A script that is not there, an option it does not have.
        ("`scripts/build_nmp.sh --pack DIR`", "no such script"),
        (
            "`X=<a b> node scripts/browser_smoke.mjs --oops`",
            "has no option --oops",
        ),
        // What cannot be read is said, not passed over.
        ("```sh\nls | xargs psanim check\n```", "cannot read"),
        (
            "```sh\npsanim render a.ps --text 'a=b\n```",
            "does not close",
        ),
        ("```sh unchecked\nls\n```", "there is no command in it"),
    ] {
        let w = wrong(text);
        assert!(w.len() == 1 && w[0].contains(why), "{text}\n{w:?}");
    }
}

#[test]
fn what_is_right_or_no_command_is_left_alone() {
    for text in [
        "```sh\npsanim watch a.ps [--port N] [--open]   # [--oops]\n```",
        "```sh\npsanim render <a film>.ps --width W --param ... --text NAME=VALUE -o OUT.mp4\n```",
        "```sh\npsanim render a.ps --param 'x=[1 2]' --text \"a=it's\" > log 2>&1\n```",
        "```sh\npsanim bench a.ps --count <every frame> -j 3 && echo 'psanim oops'\n```",
        "```sh\npsanim render a.ps --loudness -14 --audio-gain -6 --json\n```",
        "```sh\npsanim mcp --timeout SECS --out-root DIR\npsanim mcp --help\npsanim --version\n```",
        "```sh\ncargo install psanim-cli --locked   # the binary is `psanim`\nnpm install psanim\n```",
        "```sh\ncat > a.json <<'EOF'\npsanim oops\nEOF\n```",
        "```console\n$ psanim check a.ps\npsanim oops: what it printed\n```",
        "```text unchecked\npsanim <command> <program.ps> [options]\n```",
        "```js\npsanim oops\n```",
        "```\n[8 (a.ps) << /Fill true >>]\n```",
        "```sh\nscripts/test.sh -p psanim --test docs\n```",
        "`psanim render --sounds` and `psanim check --json ...`, `psanim = \"0.3\"`, `psanim`",
        "| `psanim api \\| head` | ``psanim check a.ps`` |",
    ] {
        assert_eq!(wrong(text), Vec::<String>::new(), "{text}");
    }
}
