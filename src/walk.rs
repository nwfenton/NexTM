//! Guided troubleshooting: which parts of a page are on show, given the
//! answers so far. The rules follow the original reader's (see MECHANICS.md):
//! a question, and what hangs on it, appears once everything before it in its
//! test has been answered; a whole test appears when its condition is met.

use std::collections::{HashMap, HashSet};

use crate::xml::Elem;

/// The gate of what a logic tree holds back until one of its ends is reached.
pub const AFTER_END: u32 = u32::MAX;

// ---- Values and expressions the page can test ----

/// A value a page's variables can hold: yes/no, whole number, real number or text.
#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Bool(bool),
    Int(i64),
    Real(f64),
    Text(String),
}

impl Value {
    /// How true the value is: false, zero and empty text count as no.
    fn truth(&self) -> bool {
        match self {
            Value::Bool(b) => *b,
            Value::Int(n) => *n != 0,
            Value::Real(n) => *n != 0.0,
            Value::Text(t) => t.eq_ignore_ascii_case("true"),
        }
    }

    /// The value as a number, if it can be one.
    fn number(&self) -> Option<f64> {
        match self {
            Value::Bool(b) => Some(f64::from(u8::from(*b))),
            Value::Int(n) => Some(*n as f64),
            Value::Real(n) => Some(*n),
            Value::Text(t) => t.trim().parse().ok(),
        }
    }

    /// The value as text.
    fn text(&self) -> String {
        match self {
            Value::Bool(b) => b.to_string(),
            Value::Int(n) => n.to_string(),
            Value::Real(n) => n.to_string(),
            Value::Text(t) => t.clone(),
        }
    }
}

/// A comparison or join between two expressions.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Op {
    Eq,
    Ne,
    Lt,
    Gt,
    Le,
    Ge,
    And,
    Or,
    Xor,
    Concat,
    Substring,
}

/// An expression of a page's rules: a value, a variable, not, empty, or two parts joined by an operator.
#[derive(Debug, Clone)]
pub enum Expr {
    Value(Value),
    Var(String),
    Not(Box<Expr>),
    Empty(Box<Expr>),
    Two(Op, Box<Expr>, Box<Expr>),
}

/// The variables of a page and their current values.
pub type Vars = HashMap<String, Value>;

impl Expr {
    /// `None` when it hangs on something not answered yet.
    pub fn eval(&self, vars: &Vars) -> Option<Value> {
        match self {
            Expr::Value(v) => Some(v.clone()),
            Expr::Var(name) => vars.get(name).cloned(),
            Expr::Not(e) => e.eval(vars).map(|v| Value::Bool(!v.truth())),
            Expr::Empty(e) => e.eval(vars).map(|v| Value::Bool(v.text().is_empty())),
            Expr::Two(op, a, b) => {
                let (a, b) = (a.eval(vars), b.eval(vars));
                if *op == Op::Concat {
                    let part = |v: Option<Value>| v.map_or(String::new(), |v| v.text());
                    return Some(Value::Text(format!("{}{}", part(a), part(b))));
                }
                let (Some(a), Some(b)) = (a.clone(), b.clone()) else {
                    // "Or" can be settled by whichever side is known.
                    return match op {
                        Op::Or | Op::Xor => a.or(b).map(|v| Value::Bool(v.truth())),
                        _ => None,
                    };
                };
                let numbers = !matches!((&a, &b), (Value::Text(_), Value::Text(_)));
                let order = || match (numbers, a.number(), b.number()) {
                    (true, Some(x), Some(y)) => x.partial_cmp(&y),
                    _ => Some(a.text().cmp(&b.text())),
                };
                use std::cmp::Ordering::{Equal, Greater, Less};
                Some(Value::Bool(match op {
                    Op::Eq => order() == Some(Equal),
                    Op::Ne => order() != Some(Equal),
                    Op::Lt => order() == Some(Less),
                    Op::Gt => order() == Some(Greater),
                    Op::Le => matches!(order(), Some(Less | Equal)),
                    Op::Ge => matches!(order(), Some(Greater | Equal)),
                    Op::And => a.truth() && b.truth(),
                    Op::Or => a.truth() || b.truth(),
                    Op::Xor => a.truth() != b.truth(),
                    Op::Substring => a.text().contains(&b.text()),
                    Op::Concat => unreachable!(),
                }))
            }
        }
    }

    /// Read an `<expression>` element or one of its operands.
    pub fn read(e: &Elem) -> Option<Expr> {
        let text = || e.text().trim().to_string();
        Some(match e.name.as_str() {
            "variableref" => Expr::Var(e.attr("name")?.to_string()),
            "boolean" => Expr::Value(Value::Bool(
                e.child("true").is_some() || text().eq_ignore_ascii_case("true"),
            )),
            "integer" => Expr::Value(Value::Int(text().parse().ok()?)),
            "real" => Expr::Value(Value::Real(text().parse().ok()?)),
            "string" => Expr::Value(Value::Text(text())),
            "expression" => {
                let mut left: Option<Expr> = None;
                let mut op: Option<Op> = None;
                let mut not = false;
                for c in e.elements() {
                    let two = match c.name.as_str() {
                        "eq" => Some(Op::Eq),
                        "ne" => Some(Op::Ne),
                        "lt" => Some(Op::Lt),
                        "gt" => Some(Op::Gt),
                        "le" => Some(Op::Le),
                        "ge" => Some(Op::Ge),
                        "and" => Some(Op::And),
                        "or" => Some(Op::Or),
                        "xor" => Some(Op::Xor),
                        "concat" => Some(Op::Concat),
                        "substring" => Some(Op::Substring),
                        _ => None,
                    };
                    if two.is_some() {
                        op = two;
                    } else if c.name == "not" {
                        not = true;
                    } else if c.name == "empty" {
                        left = left.map(|l| Expr::Empty(Box::new(l)));
                    } else if let Some(mut x) = Expr::read(c) {
                        if std::mem::take(&mut not) {
                            x = Expr::Not(Box::new(x));
                        }
                        left = Some(match (left.take(), op.take()) {
                            (Some(l), Some(o)) => Expr::Two(o, Box::new(l), Box::new(x)),
                            _ => x,
                        });
                    }
                }
                left?
            }
            _ => return None,
        })
    }
}

/// Whether a condition holds; one that is not there always does.
fn met(e: &Option<Expr>, vars: &Vars) -> bool {
    e.as_ref().is_none_or(|e| e.eval(vars).is_some_and(|v| v.truth()))
}

/// Give a variable a value.
#[derive(Debug, Clone)]
pub struct Set {
    pub name: String,
    pub value: Expr,
}

impl Set {
    /// The `<statemanipulation>` elements directly inside `e`. Ones that only
    /// record the state of a suspected fault change nothing on screen.
    pub fn read_in(e: &Elem) -> Vec<Set> {
        e.elements()
            .filter(|c| c.name == "statemanipulation")
            .filter_map(|c| {
                let name = c.child("variableref")?.attr("name")?.to_string();
                let value = Expr::read(c.child("expression")?)?;
                Some(Set { name, value })
            })
            .collect()
    }

    /// Sets (or, when its value is not yet known, clears) the variable.
    fn apply(&self, vars: &mut Vars) {
        match self.value.eval(vars) {
            Some(v) => vars.insert(self.name.clone(), v),
            None => vars.remove(&self.name),
        };
    }
}

/// The shape of a diagnostic page, as far as what shows when.
#[derive(Debug, Clone)]
pub enum Node {
    /// Parts that follow one another: each waits for the one before.
    Block { gate: Option<u32>, pre: Option<Expr>, enter: Vec<Set>, children: Vec<Node> },
    /// A question. `fill` names the variable a typed answer goes into. One
    /// with neither choices nor that is never answered.
    Ask { gate: u32, choices: Vec<Vec<Set>>, fill: Option<(String, bool)> },
    /// The automated and manual ways through a test, and what follows either.
    Tracks { id: u32, automated: Option<Box<Node>>, manual: Option<Box<Node>>, then: Vec<Node> },
    /// The arms of if / else-if / else; the first whose condition holds.
    If { arms: Vec<(Option<Expr>, Node)> },
}

// ---- The reader's way through a page ----

/// The data a page's rules start from: initial variable values and the list of tests.
#[derive(Debug, Clone, Default)]
pub struct Flow {
    pub vars: Vars,
    pub tests: Vec<Node>,
}

/// An answer to a question: the choices taken, or the text typed.
#[derive(Debug, Clone, PartialEq)]
pub enum Pick {
    Choices(Vec<usize>),
    Text(String),
}

/// The reader's way through one page.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Walk {
    /// Every step is shown, answered or not.
    pub all: bool,
    /// What was answered, in the order given.
    pub answers: Vec<(String, Pick)>,
    /// Tests switched to the automated track.
    pub automated: HashSet<u32>,
}

impl Walk {
    /// Records an answer, replacing any earlier one to the same question.
    pub fn answer(&mut self, key: &str, pick: Pick) {
        self.undo(key);
        self.answers.push((key.to_string(), pick));
    }

    /// Take back an answer and everything answered after it.
    pub fn undo(&mut self, key: &str) {
        if let Some(i) = self.answers.iter().position(|a| a.0 == key) {
            self.answers.truncate(i);
        }
    }

    /// The answer given to a question, if any.
    pub fn picked(&self, key: &str) -> Option<&Pick> {
        self.answers.iter().find(|a| a.0 == key).map(|a| &a.1)
    }

    /// Forgets every answer.
    pub fn reset(&mut self) {
        self.answers.clear();
        self.automated.clear();
    }
}

/// The key a question's answer is stored under.
pub fn ask_key(gate: u32) -> String {
    format!("ask {gate}")
}

/// One working-out of what is shown: the variables as they stand, which questions are answered, open or entered.
struct Run<'a> {
    walk: &'a Walk,
    vars: Vars,
    answered: HashSet<u32>,
    open: HashSet<u32>,
    entered: HashSet<u32>,
    entering: Vec<Set>,
}

impl Run<'_> {
    /// Whether the node is done with, so that what follows it may show.
    fn node(&mut self, n: &Node, enabled: bool) -> bool {
        match n {
            Node::Block { gate, pre, enter, children } => {
                let active = enabled && met(pre, &self.vars);
                if let (true, Some(g)) = (active, gate) {
                    self.open.insert(*g);
                    if !enter.is_empty() && self.entered.insert(*g) {
                        self.entering.extend(enter.iter().cloned());
                    }
                }
                let mut done = true;
                for c in children {
                    let next = self.node(c, active && done);
                    done &= next;
                }
                active && done
            }
            Node::Ask { gate, .. } => {
                if enabled {
                    self.open.insert(*gate);
                }
                enabled && self.answered.contains(gate)
            }
            Node::Tracks { id, automated, manual, then } => {
                let auto = manual.is_none() || self.walk.automated.contains(id);
                let mut done = true;
                if let Some(a) = automated {
                    let d = self.node(a, enabled && auto);
                    done &= d || !auto;
                }
                if let Some(m) = manual {
                    let d = self.node(m, enabled && !auto);
                    done &= d || auto;
                }
                let mut all = enabled && done;
                for t in then {
                    all &= self.node(t, enabled && done);
                }
                all
            }
            Node::If { arms } => {
                let chosen = arms.iter().position(|(c, _)| met(c, &self.vars));
                let mut done = false;
                for (i, (_, arm)) in arms.iter().enumerate() {
                    let d = self.node(arm, enabled && chosen == Some(i));
                    done |= d;
                }
                done
            }
        }
    }

    /// Repeats the working-out until nothing more opens (reaching a result can open more).
    fn settle(&mut self, flow: &Flow) {
        // Reaching a result can set values that open more of the page.
        for _ in 0..8 {
            self.open.clear();
            for t in &flow.tests {
                self.node(t, true);
            }
            if self.entering.is_empty() {
                break;
            }
            for set in std::mem::take(&mut self.entering) {
                set.apply(&mut self.vars);
            }
        }
    }
}

/// Finds the question with this number inside a node.
fn question<'a>(n: &'a Node, want: u32) -> Option<&'a Node> {
    let find = |m: &'a Node| question(m, want);
    match n {
        Node::Ask { gate, .. } => (*gate == want).then_some(n),
        Node::Block { children, .. } => children.iter().find_map(find),
        Node::Tracks { automated, manual, then, .. } => automated
            .as_deref()
            .and_then(find)
            .or_else(|| manual.as_deref().and_then(find))
            .or_else(|| then.iter().find_map(find)),
        Node::If { arms } => arms.iter().find_map(|a| find(&a.1)),
    }
}

/// The gates of a diagnostic page that are open.
pub fn open_gates(flow: &Flow, walk: &Walk) -> HashSet<u32> {
    let mut run = Run {
        walk,
        vars: flow.vars.clone(),
        answered: HashSet::new(),
        open: HashSet::new(),
        entered: HashSet::new(),
        entering: Vec::new(),
    };
    run.settle(flow);
    for (key, pick) in &walk.answers {
        let gate = key.strip_prefix("ask ").and_then(|g| g.parse::<u32>().ok());
        let Some(gate) = gate.filter(|g| run.open.contains(g)) else { continue };
        let asked = flow.tests.iter().find_map(|t| question(t, gate));
        let Some(Node::Ask { choices, fill, .. }) = asked else { continue };
        match (pick, fill) {
            (Pick::Choices(which), _) => {
                for set in which.iter().filter_map(|&i| choices.get(i)).flatten() {
                    set.apply(&mut run.vars);
                }
            }
            (Pick::Text(typed), Some((name, number))) => {
                let typed = typed.trim();
                let value = match (typed.parse::<i64>(), typed.parse::<f64>()) {
                    (Ok(n), _) if *number => Value::Int(n),
                    (_, Ok(n)) if *number => Value::Real(n),
                    _ => Value::Text(typed.to_string()),
                };
                run.vars.insert(name.clone(), value);
            }
            _ => {}
        }
        run.answered.insert(gate);
        run.settle(flow);
    }
    run.open
}

/// One block of a logic tree: its id, whether it starts the tree, whether it
/// ends it, and where each of its answers leads.
pub struct Branch<'a> {
    pub id: &'a str,
    pub origin: bool,
    pub end: bool,
    pub leads: Vec<&'a str>,
}

/// The blocks of a logic tree that are open: where it starts, and wherever an
/// answer given in an open block leads.
pub fn open_branches<'a>(tree: &[Branch<'a>], walk: &Walk) -> HashSet<&'a str> {
    // A tree that is nothing but endings shows them all.
    if tree.iter().all(|b| b.end) {
        return tree.iter().map(|b| b.id).collect();
    }
    let mut open: HashSet<&str> = tree.iter().filter(|b| b.origin).map(|b| b.id).collect();
    for (key, pick) in &walk.answers {
        let Pick::Choices(which) = pick else { continue };
        let Some(from) = tree.iter().find(|b| b.id == key && open.contains(b.id)) else {
            continue;
        };
        open.extend(which.iter().filter_map(|&i| from.leads.get(i)).copied());
    }
    open
}

#[cfg(test)]
mod tests {
    use super::*;

    fn xml(s: &str) -> Elem {
        crate::xml::parse(s, &|_| None).root
    }

    #[test]
    fn a_condition_on_something_unanswered_is_not_met() {
        let e = xml(
            "<expression><not/><expression><variableref name=\"a\"/><eq/>\
             <boolean><true/></boolean></expression></expression>",
        );
        let e = Expr::read(&e);
        let mut vars = Vars::new();
        assert!(!met(&e, &vars));
        vars.insert("a".into(), Value::Bool(false));
        assert!(met(&e, &vars));
        vars.insert("a".into(), Value::Bool(true));
        assert!(!met(&e, &vars));
    }

    #[test]
    fn a_logic_tree_opens_one_answer_at_a_time() {
        let b = |id, origin, end, leads: &[&'static str]| Branch {
            id,
            origin,
            end,
            leads: leads.to_vec(),
        };
        let tree = [
            b("o", true, false, &["t1", "e1"]),
            b("t1", false, false, &["e2"]),
            b("e1", false, true, &[]),
            b("e2", false, true, &[]),
        ];
        let mut walk = Walk::default();
        assert_eq!(open_branches(&tree, &walk).len(), 1);
        walk.answer("o", Pick::Choices(vec![0]));
        walk.answer("t1", Pick::Choices(vec![0]));
        assert_eq!(open_branches(&tree, &walk).len(), 3);
        // Taking the first answer back takes back the ones after it.
        walk.answer("o", Pick::Choices(vec![1]));
        let open = open_branches(&tree, &walk);
        assert!(open.contains("e1") && !open.contains("t1") && !open.contains("e2"));
    }
}
