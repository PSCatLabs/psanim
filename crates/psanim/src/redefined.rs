//! What an error's hint says when the movie has given its own definition to
//! the operator its failing code uses: a box named `/sub`, and later
//! `0.3 sub` (#784). The error then names the word that was handed the box,
//! which has nothing wrong with it.
//!
//! The interpreter knows what a name means now, and where in a procedure it
//! was; only the text says what the code meant and on which line the name
//! was taken. So this reads the movie's own text, once per movie and only
//! after an error: a frame that draws costs nothing here. When the text and
//! the interpreter's trace do not agree, or a use cannot have been meant as
//! the operator (`(text) sub`, where `sub` is the box), it says nothing.

use std::cell::OnceCell;
use std::collections::{HashMap, HashSet, VecDeque};

/// How far a name in the failing code is followed through the movie's own
/// definitions: `x` in `x 3 mul`, to `/x 10 4 sub def`.
const DEPTH: usize = 3;

/// How many elements before the one that failed are looked at.
const WINDOW: usize = 200;

/// How deep procedures are read for what they take and leave.
const NESTING: usize = 8;

/// The movie's text, read the first time an error asks.
pub(crate) struct Program {
    text: String,
    parsed: OnceCell<Parsed>,
}

/// One thing in a procedure's body: one element of the array it becomes.
#[derive(Debug, PartialEq)]
enum Item {
    /// A name to run, `[`, `]`, `<<` and `>>` among them.
    Name(String),
    /// `/name`
    Literal(String),
    Number,
    /// A string, or a `//name`.
    Other,
    /// `{ ... }`: the index of its body.
    Proc(usize),
}

struct Token {
    item: Item,
    line: usize,
}

/// A procedure's body, or (the first) the top level of the program.
#[derive(Default)]
struct Body {
    tokens: Vec<Token>,
    /// Where it stands: the body it is in and its place there.
    parent: Option<(usize, usize)>,
}

/// `/name ... def`: the body it is in, and the places of the name and `def`.
#[derive(Clone, Copy)]
struct Def {
    body: usize,
    from: usize,
    to: usize,
}

struct Parsed {
    bodies: Vec<Body>,
    defs: HashMap<String, Vec<Def>>,
}

/// A procedure that was running, as the interpreter's trace has it.
pub(crate) struct Running<'a> {
    pub procedure: Option<&'a str>,
    /// The place in its body of what was running, the line that is on, and
    /// the text around it (`3 -1 >>> roll <<< /Box head`).
    pub element: usize,
    pub line: usize,
    pub excerpt: &'a str,
}

/// What failed.
pub(crate) enum Failure<'a> {
    /// A name with no definition.
    Undefined(&'a str),
    /// `command`, an operator or a word, could not use what it was handed.
    /// `outer` is the outermost procedure that was running, a library's or
    /// the movie's; `line`, for an error in setup, the top level's.
    Operand {
        command: Option<&'a str>,
        outer: Option<&'a str>,
        line: Option<usize>,
    },
    /// A budget, or the interpreter's own stack: code that never ends.
    Endless,
    /// Operands left on the stack by this procedure.
    Left(&'a str),
}

/// What a name is, for the code that failed.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Number,
    Text,
    /// An array, a name, a dictionary, ...
    Data,
    /// A procedure or an operator: what it gives is not known.
    Code,
}

/// The interpreter's side of it, asked by name.
pub(crate) trait Names {
    /// Whether a name is now something other than the operator or the
    /// psanim word it was.
    fn redefined(&mut self, name: &str) -> bool;
    fn kind(&mut self, name: &str) -> Option<Kind>;
}

impl Program {
    pub(crate) fn new(text: &str) -> Program {
        Program {
            text: text.to_string(),
            parsed: OnceCell::new(),
        }
    }

    /// The sentence for `failure` with `running` the movie's own procedures,
    /// innermost first, if the code that failed uses a name the movie has
    /// redefined.
    pub(crate) fn hint(
        &self,
        failure: &Failure,
        running: &[Running],
        names: &mut dyn Names,
    ) -> Option<String> {
        let p = self.parsed.get_or_init(|| Parsed::read(&self.text));
        if let Failure::Operand { .. } | Failure::Endless = failure
            && let Some(name) = p.calls_itself(running, matches!(failure, Failure::Endless), names)
        {
            return Some(format!(
                "`{name}` is redefined by this movie ({}), and its own body calls `{name}`, which is now that same procedure, without end, and {}. Give the movie's own another name, such as /{name}-x.",
                p.lines_of(&name),
                what_it_was(&name).1,
            ));
        }
        let mut reader = Reader {
            p,
            names,
            effects: HashMap::new(),
            seen: HashSet::new(),
        };
        let name = match failure {
            Failure::Endless => None,
            // `/x 10 4 sub def` with `sub` a box never defines x: it is x's
            // own definition that says so.
            Failure::Undefined(name) => reader.definition(name, 1),
            Failure::Left(name) => reader.left_by(name),
            Failure::Operand {
                command,
                outer,
                line,
            } => reader.operand(running, *command, *outer, *line),
        }?;
        Some(format!(
            "`{name}` is redefined by this movie ({}), so {}. Give the movie's own another name, such as /{name}-x.",
            p.lines_of(&name),
            what_it_was(&name).0,
        ))
    }
}

/// What a redefined operator no longer does, and what it is not, for the
/// ones a film is likely to take the name of.
fn what_it_was(name: &str) -> (String, String) {
    let does = match name {
        "add" => "adds",
        "sub" => "subtracts",
        "mul" => "multiplies",
        "div" | "idiv" => "divides",
        "mod" => "gives a remainder",
        "neg" => "negates",
        "abs" => "drops a sign",
        "round" | "ceiling" | "floor" | "truncate" => "rounds a number",
        "log" | "ln" => "takes a logarithm",
        "exp" => "raises to a power",
        "sqrt" => "takes a square root",
        "min" | "max" => "compares two numbers",
        "roll" => "rolls the stack",
        "dup" | "index" | "copy" => "copies from the stack",
        "exch" => "swaps two operands",
        "pop" => "drops an operand",
        "get" => "reads an element",
        "put" => "stores an element",
        "length" => "counts elements",
        "show" => "shows text",
        "fill" => "fills the path",
        "stroke" => "strokes the path",
        "scale" => "scales the canvas",
        "rotate" => "turns the canvas",
        "translate" => "moves the origin",
        _ => {
            let whose = if crate::api::lookup(name).is_some() {
                "psanim's word"
            } else {
                "the PostScript operator"
            };
            return (format!("here it is not {whose}"), format!("not {whose}"));
        }
    };
    (
        format!("it no longer {does}"),
        format!("not the operator that {does}"),
    )
}

/// What an operator takes from the top of the stack: with anything else
/// right before it, its name means the movie's own definition.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Takes {
    Nothing,
    Number,
    Text,
    Any,
}

fn takes(name: &str) -> Takes {
    match name {
        "add" | "sub" | "mul" | "div" | "idiv" | "mod" | "neg" | "abs" | "round" | "ceiling"
        | "floor" | "truncate" | "log" | "ln" | "exp" | "sqrt" | "sin" | "cos" | "atan" | "min"
        | "max" | "gt" | "ge" | "lt" | "le" | "roll" | "index" | "scale" | "rotate"
        | "translate" | "moveto" | "lineto" | "rmoveto" | "rlineto" | "curveto" | "rcurveto"
        | "arc" | "arcn" | "setgray" | "setrgbcolor" | "sethsbcolor" | "setlinewidth"
        | "setalpha" | "array" | "string" | "dict" => Takes::Number,
        "show" | "print" | "run" | "stringwidth" | "cvn" => Takes::Text,
        "mark" | "count" | "clear" | "rand" | "matrix" | "newpath" | "closepath" | "gsave"
        | "grestore" | "fill" | "stroke" | "clip" | "end" | "save" => Takes::Nothing,
        _ if name.starts_with("current") => Takes::Nothing,
        _ if crate::api::lookup(name).is_some_and(|w| w.stack.starts_with("- ")) => Takes::Nothing,
        _ => Takes::Any,
    }
}

/// How many operands a word takes and how many it leaves, by the reference
/// (`api.rs`) or by PostScript's manual; `None`: not known, or not fixed.
fn takes_and_leaves(name: &str) -> Option<(usize, usize)> {
    if let Some(w) = crate::api::lookup(name) {
        let (before, after) = w.stack.split_once(&format!("{name}  "))?;
        return Some((operands(before)?, operands(after)?));
    }
    Some(match name {
        "newpath" | "closepath" | "gsave" | "grestore" | "fill" | "eofill" | "stroke" | "clip"
        | "eoclip" | "end" | "initgraphics" | "flush" => (0, 0),
        "mark" | "count" | "rand" | "matrix" | "currentlinewidth" | "currentgray"
        | "currentdict" | "currentfont" | "currentalpha" | "true" | "false" | "null" | "save" => {
            (0, 1)
        }
        "currentpoint" => (0, 2),
        "currentrgbcolor" | "currenthsbcolor" => (0, 3),
        "pathbbox" => (0, 4),
        "pop" | "show" | "print" | "=" | "==" | "begin" | "setfont" | "setgray" | "rotate"
        | "setlinewidth" | "setlinecap" | "setlinejoin" | "setalpha" | "setmatrix" | "concat"
        | "run" | "srand" | "setmiterlimit" => (1, 0),
        "neg" | "abs" | "round" | "ceiling" | "floor" | "truncate" | "sqrt" | "sin" | "cos"
        | "ln" | "log" | "not" | "length" | "cvi" | "cvr" | "cvn" | "cvx" | "cvlit" | "type"
        | "xcheck" | "load" | "array" | "string" | "dict" | "findfont" => (1, 1),
        "stringwidth" => (1, 2),
        "setdash" | "def" | "store" | "moveto" | "lineto" | "rmoveto" | "rlineto" | "translate"
        | "scale" | "selectfont" => (2, 0),
        "add" | "sub" | "mul" | "div" | "idiv" | "mod" | "exp" | "atan" | "min" | "max" | "eq"
        | "ne" | "gt" | "ge" | "lt" | "le" | "and" | "or" | "xor" | "bitshift" | "get"
        | "known" | "cvs" | "scalefont" | "makefont" => (2, 1),
        "transform" | "itransform" | "dtransform" | "idtransform" => (2, 2),
        "put" | "putinterval" | "setrgbcolor" | "sethsbcolor" | "ashow" => (3, 0),
        "getinterval" | "cvrs" => (3, 1),
        "rectfill" | "rectstroke" | "rectclip" | "setcmykcolor" => (4, 0),
        "arc" | "arcn" | "arct" => (5, 0),
        "curveto" | "rcurveto" => (6, 0),
        _ => return None,
    })
}

/// How many operands one side of a stack note lists: `box [ v0 v1 ] opts`
/// is three, `-` none. `None` when it depends (`x | null`, `t v ...`).
fn operands(side: &str) -> Option<usize> {
    let (mut depth, mut n) = (0i32, 0);
    for word in side.split_whitespace() {
        if depth == 0 {
            match word {
                "-" => continue,
                "|" | "or" | "..." => return None,
                _ => n += 1,
            }
        }
        depth += word.matches(['[', '(']).count() as i32 + word.matches("<<").count() as i32;
        depth -= word.matches([']', ')']).count() as i32 + word.matches(">>").count() as i32;
    }
    Some(n)
}

impl Parsed {
    fn read(text: &str) -> Parsed {
        let bodies = read_bodies(text);
        let mut defs: HashMap<String, Vec<Def>> = HashMap::new();
        for (body, b) in bodies.iter().enumerate() {
            for (from, t) in b.tokens.iter().enumerate() {
                if let Item::Literal(name) = &t.item
                    && let Some(to) = def_of(&b.tokens, from)
                {
                    let def = Def { body, from, to };
                    defs.entry(name.clone()).or_default().push(def);
                }
            }
        }
        Parsed { bodies, defs }
    }

    /// Where a frame of the interpreter's trace is in the text: the one
    /// place that has what was running at that element, on that line.
    /// (Two procedures on one line can both fit: then it is not known.)
    fn place(&self, r: &Running) -> Option<(usize, usize)> {
        let shown = r.excerpt.split_once(">>> ")?.1.split_once(" <<<")?.0;
        let mut fits = self.bodies.iter().enumerate().skip(1).filter(|(_, b)| {
            b.tokens.get(r.element).is_some_and(|t| {
                t.line == r.line
                    && match &t.item {
                        Item::Name(n) => {
                            shown == n
                                || shown
                                    .strip_prefix("--")
                                    .and_then(|s| s.strip_suffix("--"))
                                    .is_some_and(|s| s == n)
                        }
                        Item::Literal(n) => shown.strip_prefix('/') == Some(n),
                        Item::Proc(_) => shown.starts_with('{'),
                        Item::Number | Item::Other => true,
                    }
            })
        });
        let (body, _) = fits.next()?;
        fits.next().is_none().then_some((body, r.element))
    }

    /// Where the top level was on `line`: at `name`, or the line's end.
    fn top_level(&self, line: usize, name: Option<&str>) -> Option<usize> {
        let tokens = &self.bodies.first()?.tokens;
        let on = |t: &&(usize, &Token)| t.1.line == line;
        let all: Vec<(usize, &Token)> = tokens.iter().enumerate().collect();
        all.iter()
            .filter(on)
            .find(|(_, t)| matches!(&t.item, Item::Name(n) if Some(n.as_str()) == name))
            .or_else(|| all.iter().rfind(on))
            .map(|(k, _)| *k)
    }

    /// The one procedure whose last word is `name`, and that word's place.
    fn ends_in(&self, name: &str) -> Option<(usize, usize)> {
        let mut found = self.bodies.iter().enumerate().skip(1).filter_map(|(k, b)| {
            let last = b.tokens.len().checked_sub(1)?;
            let calls = matches!(&b.tokens[last].item, Item::Name(n) if n == name);
            calls.then_some((k, last))
        });
        let one = found.next()?;
        found.next().is_none().then_some(one)
    }

    /// Whether a name in this body is looked up when it runs. `bind` put
    /// the operator itself in the body, unless the movie had taken the name
    /// before: at the top level, further up.
    fn looked_up(&self, body: usize, name: &str) -> bool {
        let mut at = self.bodies[body].parent;
        while let Some((outer, place)) = at {
            let next = self.bodies[outer].tokens.get(place + 1).map(|t| &t.item);
            if matches!(next, Some(Item::Name(n)) if n == "bind") {
                let mut top = (outer, place);
                while let Some(up) = self.bodies[top.0].parent {
                    top = up;
                }
                let defs = self.defs.get(name).map_or(&[][..], Vec::as_slice);
                return defs.iter().any(|d| d.body == 0 && d.to < top.1);
            }
            at = self.bodies[outer].parent;
        }
        true
    }

    /// The redefined procedure that was running and calls its own name:
    /// that call was running or, with `anywhere`, is somewhere in it (when
    /// it is the last thing there, the trace shows what came before).
    fn calls_itself(
        &self,
        running: &[Running],
        anywhere: bool,
        names: &mut dyn Names,
    ) -> Option<String> {
        running.iter().find_map(|r| {
            let name = r.procedure?;
            let (body, at) = self.place(r)?;
            let runs = |t: &Token| matches!(&t.item, Item::Name(n) if n == name);
            let tokens = &self.bodies[body].tokens;
            ((runs(&tokens[at]) || anywhere && tokens.iter().any(runs))
                && self.is_body_of(body, name)
                && self.looked_up(body, name)
                && names.redefined(name))
            .then(|| name.to_string())
        })
    }

    fn is_body_of(&self, body: usize, name: &str) -> bool {
        let parent = self.bodies[body].parent;
        let defs = self.defs.get(name).map_or(&[][..], Vec::as_slice);
        defs.iter()
            .any(|d| parent.is_some_and(|(b, at)| b == d.body && (d.from..d.to).contains(&at)))
    }

    /// `line 3`, or `lines 3 and 9`, or the first three and how many more.
    fn lines_of(&self, name: &str) -> String {
        let defs = self.defs.get(name).map_or(&[][..], Vec::as_slice);
        let mut lines: Vec<usize> = defs
            .iter()
            .map(|d| self.bodies[d.body].tokens[d.from].line)
            .collect();
        lines.sort_unstable();
        lines.dedup();
        match lines[..] {
            [one] => format!("line {one}"),
            [a, b] => format!("lines {a} and {b}"),
            [a, b, c] => format!("lines {a}, {b} and {c}"),
            [a, b, c, ..] => format!("lines {a}, {b}, {c} and {} more", lines.len() - 3),
            [] => String::from("in its setup"),
        }
    }
}

/// Follows the operands of what failed back through the text.
struct Reader<'a> {
    p: &'a Parsed,
    names: &'a mut dyn Names,
    /// What each procedure takes and leaves, once read.
    effects: HashMap<usize, Option<(usize, usize)>>,
    /// The searches made: the body, and where in it the operands went.
    seen: HashSet<(usize, usize)>,
}

impl<'a> Reader<'a> {
    fn item(&self, body: usize, at: usize) -> Option<&'a Item> {
        let p: &'a Parsed = self.p;
        p.bodies[body].tokens.get(at).map(|t| &t.item)
    }

    /// The redefined name that gave what failed one of its operands. From
    /// the innermost procedure out, as long as the operands can have been
    /// the caller's.
    fn operand(
        &mut self,
        running: &[Running],
        command: Option<&str>,
        outer: Option<&str>,
        line: Option<usize>,
    ) -> Option<String> {
        let mut inner: Option<&Running> = None;
        for r in running {
            let (body, at) = self.p.place(r)?;
            // A body run by a loop or a scope finds the caller's operands
            // under those of the word that runs it.
            let under = usize::from(inner.is_some_and(|i| i.procedure.is_none()));
            if let Some(name) = self.source(body, at, under, 0) {
                return Some(name);
            }
            if !self.callers(body, at, under) {
                return None;
            }
            inner = Some(r);
        }
        // The top level called them, or failed itself. A frame has no such
        // line: there, a procedure that ended in the call has been left,
        // and only the text knows it.
        let (body, at) = match line {
            Some(line) => (0, self.p.top_level(line, outer.or(command))?),
            None => self.p.ends_in(outer?)?,
        };
        self.source(body, at, 0, 0)
    }

    /// The redefined name whose value `to`, an element of `body` or its end,
    /// takes as an operand (or leaves alone, `under` its own), nearest
    /// first, then in the definitions of the names that gave the others.
    fn source(&mut self, body: usize, to: usize, under: usize, depth: usize) -> Option<String> {
        if depth > DEPTH || !self.seen.insert((body, to)) {
            return None;
        }
        let from = self.statement(body, to);
        let mut next: Vec<&str> = Vec::new();
        let mut blocks = Vec::new();
        // What failed is itself such a name: not for a word that takes
        // nothing, which cannot have been handed the wrong thing.
        if let Some(Item::Name(n)) = self.item(body, to)
            && takes(n) != Takes::Nothing
            && self.p.defs.contains_key(n)
            && self.names.redefined(n)
            && self.meant_as_the_operator(body, to, n)
            && self.p.looked_up(body, n)
        {
            return Some(n.clone());
        }
        for at in (from..to).rev() {
            let Some(Item::Name(name)) = self.item(body, at) else {
                continue;
            };
            let runs = matches!(name.as_str(), "if" | "ifelse" | "exec");
            let ours = self.p.defs.contains_key(name);
            if !(runs || ours) || !self.reaches(body, Some(at), to, under) {
                continue;
            }
            if ours && self.names.redefined(name) {
                if self.meant_as_the_operator(body, at, name) && self.p.looked_up(body, name) {
                    return Some(name.clone());
                }
            } else if self.effect(body, at, 0).is_some_and(|e| e.1 == 0) {
                // It left nothing to take.
            } else if ours {
                next.push(name);
            } else {
                let given = (at.saturating_sub(2)..at).filter_map(|k| match self.item(body, k) {
                    Some(Item::Proc(b)) => Some(*b),
                    _ => None,
                });
                blocks.extend(given);
            }
        }
        for b in blocks {
            let end = self.p.bodies[b].tokens.len();
            if let Some(name) = self.source(b, end, 0, depth + 1) {
                return Some(name);
            }
        }
        next.into_iter()
            .find_map(|name| self.definition(name, depth + 1))
    }

    /// The redefined name in what a name of the movie's is defined as.
    fn definition(&mut self, name: &str, depth: usize) -> Option<String> {
        let p = self.p;
        let defs = p.defs.get(name)?;
        defs.iter()
            .find_map(|d| match self.item(d.body, d.from + 1) {
                Some(Item::Proc(b)) => self.source(*b, p.bodies[*b].tokens.len(), 0, depth),
                _ => self.source(d.body, d.to, 0, depth),
            })
    }

    /// Whether what `to` takes can be the caller's: more than the body gave
    /// it, or a name the body gave an operand of the caller's (`/r exch
    /// def`).
    fn callers(&mut self, body: usize, to: usize, under: usize) -> bool {
        self.reaches(body, None, to, under)
            || (0..to).rev().take(WINDOW).any(|at| {
                let Some(Item::Name(name)) = self.item(body, at) else {
                    return false;
                };
                let defs = self.p.defs.get(name).map_or(&[][..], Vec::as_slice);
                defs.iter().any(|d| {
                d.to == d.from + 2
                    && matches!(self.item(d.body, d.from + 1), Some(Item::Name(n)) if n == "exch")
            }) && self.reaches(body, Some(at), to, under)
            })
    }

    /// Whether the value on top of the stack after the element at `from`
    /// (or as the body starts) is one `to` takes. At the body's end: the
    /// value the body leaves on top. Unknown words in between: no.
    fn reaches(&mut self, body: usize, from: Option<usize>, to: usize, under: usize) -> bool {
        // How many values are on top of it, and how many were when each
        // open bracket was pushed.
        let mut above = 0usize;
        let mut marks: Vec<usize> = Vec::new();
        for k in from.map_or(0, |f| f + 1)..to {
            match self.item(body, k) {
                Some(Item::Name(n)) if n == "[" || n == "<<" => {
                    marks.push(above);
                    above += 1;
                    continue;
                }
                Some(Item::Name(n)) if n == "]" || n == ">>" => {
                    // Its own array, or one that now holds the value.
                    above = marks.pop().map_or(0, |m| m + 1);
                    continue;
                }
                Some(Item::Name(n)) if n == "exch" && above < 2 => {
                    above = 1 - above;
                    continue;
                }
                Some(Item::Name(n)) if n == "dup" => {
                    above += usize::from(above > 0);
                    continue;
                }
                Some(Item::Name(n)) if n == "roll" || n == "index" => {
                    let deep = k.checked_sub(if n == "roll" { 2 } else { 1 });
                    let (gone, left) = if n == "roll" { (2, 0) } else { (1, 1) };
                    if above < gone || deep.is_none() {
                        return false;
                    }
                    above = above - gone + left;
                    continue;
                }
                _ => {}
            }
            let Some((takes, leaves)) = self.effect(body, k, 0) else {
                return false;
            };
            if takes > above {
                if leaves == 0 {
                    return false;
                }
                // It is in what this word made of it.
                above = 0;
            } else {
                above = above - takes + leaves;
            }
        }
        if to >= self.p.bodies[body].tokens.len() {
            return above == 0;
        }
        let takes = match self.item(body, to) {
            Some(Item::Name(n)) if n == "for" => 4,
            Some(Item::Name(n)) if n == "ifelse" => 3,
            Some(Item::Name(n)) if matches!(n.as_str(), "if" | "forall" | "repeat") => 2,
            _ => self.effect(body, to, 0).map_or(1, |e| e.0),
        };
        takes + under > above
    }

    /// What an element takes and leaves; `None`: not known.
    fn effect(&mut self, body: usize, at: usize, nesting: usize) -> Option<(usize, usize)> {
        let Item::Name(name) = self.item(body, at)? else {
            return Some((0, 1));
        };
        let block = |me: &Self, back: usize| match me.item(body, at.checked_sub(back)?) {
            Some(Item::Proc(b)) => Some(*b),
            _ => None,
        };
        match name.as_str() {
            // As many as the array has: known only from `aload pop
            // setrgbcolor`, by what takes them.
            "aload" => {
                let pop = matches!(self.item(body, at + 1), Some(Item::Name(n)) if n == "pop");
                if !pop || matches!(self.item(body, at + 2), Some(Item::Name(n)) if n == "aload") {
                    return None;
                }
                return Some((1, self.effect(body, at + 2, nesting + 1)?.0 + 1));
            }
            "ifelse" => {
                let yes = self.body_effect(block(self, 2)?, nesting + 1)?;
                let no = self.body_effect(block(self, 1)?, nesting + 1)?;
                // The branches may reach down differently for the same sum.
                let takes = yes.0.max(no.0);
                let leaves = takes - yes.0 + yes.1;
                return (leaves == takes - no.0 + no.1).then_some((takes + 3, leaves));
            }
            // Known when their procedure leaves the stack as high as it was.
            "if" => {
                let (takes, leaves) = self.body_effect(block(self, 1)?, nesting + 1)?;
                return (takes == leaves).then_some((takes + 2, leaves));
            }
            "for" | "forall" | "repeat" | "loop" => {
                let (own, given) = match name.as_str() {
                    "for" => (4, 1),
                    "forall" => (2, 1),
                    "repeat" => (2, 0),
                    _ => (1, 0),
                };
                let effect = self.body_effect(block(self, 1)?, nesting + 1)?;
                return (effect == (given, 0)).then_some((own, 0));
            }
            "exec" => {
                let b = block(self, 1)?;
                let (takes, leaves) = self.body_effect(b, nesting + 1)?;
                return Some((takes + 1, leaves));
            }
            _ => {}
        }
        let ours = self.p.defs.contains_key(name);
        match self.names.kind(name) {
            Some(Kind::Number | Kind::Text | Kind::Data) => Some((0, 1)),
            Some(Kind::Code) if !ours => takes_and_leaves(name),
            _ => {
                if let Some(known) = takes_and_leaves(name)
                    && !self.names.redefined(name)
                {
                    return Some(known);
                }
                let d = *self.p.defs.get(name)?.last()?;
                match self.item(d.body, d.from + 1) {
                    Some(Item::Proc(b)) => self.body_effect(*b, nesting + 1),
                    _ => Some((0, 1)),
                }
            }
        }
    }

    fn body_effect(&mut self, body: usize, nesting: usize) -> Option<(usize, usize)> {
        if nesting > NESTING {
            return None;
        }
        if let Some(known) = self.effects.get(&body) {
            return *known;
        }
        // For one that calls itself.
        self.effects.insert(body, None);
        let effect = self.read_effect(body, 0, self.p.bodies[body].tokens.len(), nesting);
        self.effects.insert(body, effect);
        effect
    }

    /// What the elements of `body` from `from` to before `to` take and leave.
    fn read_effect(
        &mut self,
        body: usize,
        from: usize,
        to: usize,
        nesting: usize,
    ) -> Option<(usize, usize)> {
        let (mut takes, mut has) = (0usize, 0usize);
        let mut marks = Vec::new();
        for k in from..to {
            let (t, l) = match self.item(body, k)? {
                Item::Name(n) if n == "[" || n == "<<" => {
                    marks.push(has);
                    (0, 1)
                }
                Item::Name(n) if n == "]" || n == ">>" => {
                    has = marks.pop()?;
                    (0, 1)
                }
                Item::Name(n) if n == "exch" => (2, 2),
                Item::Name(n) if n == "dup" => (1, 2),
                Item::Name(n) if n == "index" => (1, 1),
                Item::Name(n) if n == "roll" => (2, 0),
                _ => self.effect(body, k, nesting)?,
            };
            takes += t.saturating_sub(has);
            has = has.saturating_sub(t) + l;
        }
        Some((takes, has))
    }

    /// Whether the movie's own procedure is called for what it is: with all
    /// it takes in the statement before it, unless that is what the operator
    /// takes too. One that cannot be read counts as called so.
    fn called_as_itself(&mut self, body: usize, at: usize, name: &str) -> bool {
        let Some((takes, _)) = self.effect(body, at, 0) else {
            return true;
        };
        if takes_and_leaves(name).is_some_and(|e| e.0 == takes) {
            return false;
        }
        let from = self.statement(body, at);
        match self.read_effect(body, from, at, 0) {
            Some((0, has)) => has == takes,
            Some(_) => false,
            None => true,
        }
    }

    /// Where the statement `to` is in starts: a `def` before it took what
    /// was there.
    fn statement(&self, body: usize, to: usize) -> usize {
        self.p.bodies[body].tokens[..to]
            .iter()
            .rposition(|t| is_def(&t.item))
            .map_or(0, |k| k + 1)
            .max(to.saturating_sub(WINDOW))
    }

    /// Whether `name` at `at` can have been written for the operator, by
    /// what stands before it.
    fn meant_as_the_operator(&mut self, body: usize, at: usize, name: &str) -> bool {
        let takes = takes(name);
        if takes == Takes::Nothing {
            // A number in place of `width` or `count` fits where that did.
            return self.names.kind(name) != Some(Kind::Number);
        }
        if self.names.kind(name) == Some(Kind::Code) && self.called_as_itself(body, at, name) {
            return false;
        }
        // An operand of the caller's, if it is the procedure's first.
        let Some(before) = at.checked_sub(1) else {
            return body != 0;
        };
        let kind = match self.item(body, before) {
            Some(Item::Number) => Kind::Number,
            Some(Item::Other) => Kind::Text,
            Some(Item::Name(n)) => match n.as_str() {
                "[" | "<<" => return false,
                "]" | ">>" => Kind::Data,
                n => match self.names.kind(n) {
                    Some(Kind::Code) | None => {
                        // A word that leaves nothing: a statement starts here.
                        if self.effect(body, before, 0).is_some_and(|e| e.1 == 0) {
                            return false;
                        }
                        Kind::Code
                    }
                    Some(kind) => kind,
                },
            },
            _ => Kind::Data,
        };
        match kind {
            Kind::Number => takes != Takes::Text,
            Kind::Code => true,
            Kind::Text => takes != Takes::Number,
            Kind::Data => takes == Takes::Any,
        }
    }

    /// For operands `name` left on the stack: the operator that wants a
    /// number, has one before it, and is now a value that takes nothing.
    fn left_by(&mut self, name: &str) -> Option<String> {
        let p = self.p;
        let of = |name: &str| {
            let defs = p.defs.get(name).map_or(&[][..], Vec::as_slice);
            defs.iter()
                .filter_map(|d| match p.bodies[d.body].tokens[d.from + 1].item {
                    Item::Proc(b) => Some(b),
                    _ => None,
                })
                .collect::<Vec<usize>>()
        };
        let mut queue: VecDeque<usize> = of(name).into();
        let mut seen = HashSet::new();
        while let Some(body) = queue.pop_front() {
            if !seen.insert(body) {
                continue;
            }
            for (at, t) in p.bodies[body].tokens.iter().enumerate() {
                match &t.item {
                    Item::Proc(b) => queue.push_back(*b),
                    Item::Name(n) if p.defs.contains_key(n) => {
                        let number = at
                            .checked_sub(1)
                            .is_some_and(|k| p.bodies[body].tokens[k].item == Item::Number);
                        if number
                            && takes(n) == Takes::Number
                            && self.names.kind(n) != Some(Kind::Code)
                            && self.names.redefined(n)
                            && p.looked_up(body, n)
                        {
                            return Some(n.clone());
                        }
                        queue.extend(of(n));
                    }
                    _ => {}
                }
            }
        }
        None
    }
}

fn is_def(item: &Item) -> bool {
    matches!(item, Item::Name(n) if n == "def" || n == "store")
}

/// The place of the `def` that ends the definition the literal name at
/// `from` starts, if it starts one: in the same brackets, with no other
/// line starting on a literal name in between.
fn def_of(tokens: &[Token], from: usize) -> Option<usize> {
    let mut depth = 0usize;
    for (k, t) in tokens.iter().enumerate().skip(from + 1) {
        match &t.item {
            Item::Name(n) if n == "[" || n == "<<" => depth += 1,
            Item::Name(n) if n == "]" || n == ">>" => depth = depth.checked_sub(1)?,
            Item::Name(n) if depth == 0 => {
                if is_def(&t.item) {
                    return Some(k);
                }
                // `/name load`, `/name use`: the name is an operand.
                let asks = matches!(n.as_str(), "load" | "known" | "where" | "use" | "get");
                if asks && k == from + 1 {
                    return None;
                }
            }
            Item::Literal(_) if depth == 0 && t.line > tokens[k - 1].line => return None,
            _ => {}
        }
    }
    None
}

/// The program's procedures, each a list of what it holds, as the
/// interpreter's scanner makes them. The first is the top level. Text that
/// does not scan (it did, to get this far, or holds data) ends the reading.
fn read_bodies(text: &str) -> Vec<Body> {
    let mut bodies = vec![Body::default()];
    let mut open = 0;
    let mut line = 1;
    let b = text.as_bytes();
    let mut k = 0;
    let blank = |c: u8| matches!(c, b' ' | b'\t' | b'\r' | b'\n' | 0x0c | 0);
    let special = |c: u8| {
        matches!(
            c,
            b'(' | b')' | b'<' | b'>' | b'[' | b']' | b'{' | b'}' | b'/' | b'%'
        )
    };
    while let Some(&c) = b.get(k) {
        let start = k;
        let at = line;
        k += 1;
        let item = match c {
            _ if blank(c) => {
                line += usize::from(ends_line(b, start));
                continue;
            }
            b'%' => {
                while b.get(k).is_some_and(|c| !matches!(c, b'\n' | b'\r')) {
                    k += 1;
                }
                continue;
            }
            b'(' => {
                let mut depth = 1;
                while depth > 0 {
                    match b.get(k) {
                        None => return bodies,
                        // The next byte is not a bracket, whatever it is; a
                        // line's end there still ends the line.
                        Some(b'\\') if b.get(k + 1).is_some_and(|c| !blank(*c)) => k += 1,
                        Some(b'(') => depth += 1,
                        Some(b')') => depth -= 1,
                        Some(_) => line += usize::from(ends_line(b, k)),
                    }
                    k += 1;
                }
                Item::Other
            }
            b'<' if b.get(k) == Some(&b'<') => {
                k += 1;
                Item::Name("<<".into())
            }
            b'>' if b.get(k) == Some(&b'>') => {
                k += 1;
                Item::Name(">>".into())
            }
            b'<' => {
                while b.get(k).is_some_and(|c| *c != b'>') {
                    line += usize::from(ends_line(b, k));
                    k += 1;
                }
                k += 1;
                Item::Other
            }
            b'[' => Item::Name("[".into()),
            b']' => Item::Name("]".into()),
            b'{' => {
                let inner = bodies.len();
                let place = bodies[open].tokens.len();
                bodies[open].tokens.push(Token {
                    item: Item::Proc(inner),
                    line: at,
                });
                bodies.push(Body {
                    tokens: Vec::new(),
                    parent: Some((open, place)),
                });
                open = inner;
                continue;
            }
            b'}' => {
                let Some((outer, _)) = bodies[open].parent else {
                    return bodies;
                };
                open = outer;
                continue;
            }
            b')' | b'>' => return bodies,
            _ => {
                let slashes = match (c, b.get(k)) {
                    (b'/', Some(b'/')) => 2,
                    (b'/', _) => 1,
                    _ => 0,
                };
                k = start + slashes;
                let from = k;
                while b.get(k).is_some_and(|c| !blank(*c) && !special(*c)) {
                    k += 1;
                }
                // Cut at ASCII bytes only, so these are whole characters.
                let word = text.get(from..k).unwrap_or_default().to_string();
                match slashes {
                    2 => Item::Other,
                    1 => Item::Literal(word),
                    _ if is_number(&word) => Item::Number,
                    _ => Item::Name(word),
                }
            }
        };
        bodies[open].tokens.push(Token { item, line: at });
    }
    bodies
}

/// Whether the byte at `k` ends a line: a newline, or a carriage return
/// with none after it.
fn ends_line(b: &[u8], k: usize) -> bool {
    b[k] == b'\n' || (b[k] == b'\r' && b.get(k + 1) != Some(&b'\n'))
}

fn is_number(word: &str) -> bool {
    let digits = word.trim_start_matches(['+', '-']);
    if !digits.starts_with(|c: char| c.is_ascii_digit() || c == '.') {
        return false;
    }
    word.parse::<f64>().is_ok()
        || word.split_once('#').is_some_and(|(base, n)| {
            base.parse::<u32>()
                .is_ok_and(|b| (2..=36).contains(&b) && u64::from_str_radix(n, b).is_ok())
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_table_says_what_a_word_takes_and_leaves() {
        for (name, effect) in [
            ("tween", Some((3, 1))),
            ("subbox", Some((5, 1))),
            ("ground", Some((0, 0))),
            ("now", Some((0, 1))),
            ("cellbounds", None),
            ("keyframes", Some((1, 1))),
        ] {
            assert_eq!(takes_and_leaves(name), effect, "{name}");
        }
        // Every note reads, but for those that say it depends.
        for w in crate::api::API {
            let depends = w
                .stack
                .split_whitespace()
                .any(|t| matches!(t, "|" | "or" | "..."));
            assert!(
                depends || takes_and_leaves(w.name).is_some(),
                "{}: {}",
                w.name,
                w.stack
            );
        }
        assert_eq!(operands("a ... b"), None);
        assert_eq!(operands("[ a ... ] << /K v >> (two words)"), Some(3));
    }
}
