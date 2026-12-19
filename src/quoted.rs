//! Elixir quoted expressions as `Code.Formatter` sees them: `{form, meta, args}` triples,
//! 2-tuples, lists and literals, with the literal encoder of `Code.format_string!/2`
//! wrapping every literal in `{:__block__, meta, [literal]}`.
//!
//! `Meta` is a keyword list, so the formatter's `meta[:key]` and `Keyword.get/3`
//! calls map onto `Meta::get`.

use crate::ast::Comment;

/// A metadata value. Keyword lists nested in metadata (such as `:closing`) are `Kw`.
#[derive(Debug, Clone, PartialEq)]
pub enum MetaValue {
    Nil,
    Int(i64),
    Bool(bool),
    Atom(String),
    Str(String),
    Kw(Meta),
    Comments(Vec<Comment>),
}

/// A keyword list of metadata, in insertion order.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Meta(pub Vec<(String, MetaValue)>);

impl Meta {
    pub fn get(&self, key: &str) -> Option<&MetaValue> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    pub fn put(&mut self, key: &str, value: MetaValue) {
        match self.0.iter_mut().find(|(k, _)| k == key) {
            Some(slot) => slot.1 = value,
            None => self.0.push((key.to_string(), value)),
        }
    }

    pub fn delete(&mut self, key: &str) {
        self.0.retain(|(k, _)| k != key);
    }

    /// `meta[key]` when the value is a nested keyword list.
    pub fn kw(&self, key: &str) -> Option<&Meta> {
        match self.get(key) {
            Some(MetaValue::Kw(m)) => Some(m),
            _ => None,
        }
    }

    pub fn int(&self, key: &str) -> Option<i64> {
        match self.get(key) {
            Some(MetaValue::Int(i)) => Some(*i),
            _ => None,
        }
    }

    pub fn bool(&self, key: &str) -> bool {
        matches!(self.get(key), Some(MetaValue::Bool(true)))
    }

    pub fn str(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(MetaValue::Str(s)) => Some(s),
            _ => None,
        }
    }

    pub fn atom(&self, key: &str) -> Option<&str> {
        match self.get(key) {
            Some(MetaValue::Atom(s)) => Some(s),
            _ => None,
        }
    }

    pub fn comments(&self, key: &str) -> Option<&Vec<Comment>> {
        match self.get(key) {
            Some(MetaValue::Comments(c)) => Some(c),
            _ => None,
        }
    }
}

/// The arguments of a `{form, meta, args}` triple: a list, or a context atom for variables.
#[derive(Debug, Clone, PartialEq)]
pub enum Args {
    List(Vec<Q>),
    Context(String),
}

/// A quoted expression.
#[derive(Debug, Clone, PartialEq)]
pub enum Q {
    /// An atom, including `nil`, `true` and `false`.
    Atom(String),
    /// An integer literal; the text is the source token.
    Integer(String),
    /// A float literal; the text is the source token.
    Float(String),
    /// A binary (string) literal, raw as written (escapes are not decoded).
    Binary(String),
    /// A charlist literal, raw as written.
    Charlist(String),
    /// A list literal inside a literal wrapper, or a keyword list.
    List(Vec<Q>),
    /// A 2-tuple literal inside a literal wrapper, or a keyword/association pair.
    Tuple2(Box<Q>, Box<Q>),
    /// `{form, meta, args}`.
    Node {
        form: Box<Q>,
        meta: Meta,
        args: Args,
    },
}

impl Q {
    /// `{form, meta, args}` with a form that is an atom.
    pub fn node(form: &str, meta: Meta, args: Vec<Q>) -> Q {
        Q::Node {
            form: Box::new(Q::Atom(form.to_string())),
            meta,
            args: Args::List(args),
        }
    }

    /// `{form, meta, args}` where the form is itself a quoted expression.
    pub fn node_form(form: Q, meta: Meta, args: Vec<Q>) -> Q {
        Q::Node {
            form: Box::new(form),
            meta,
            args: Args::List(args),
        }
    }

    /// A variable `{name, meta, context}`.
    pub fn var(name: &str, meta: Meta, context: &str) -> Q {
        Q::Node {
            form: Box::new(Q::Atom(name.to_string())),
            meta,
            args: Args::Context(context.to_string()),
        }
    }

    /// A literal wrapped by the literal encoder: `{:__block__, meta, [lit]}`.
    pub fn literal(meta: Meta, lit: Q) -> Q {
        Q::node("__block__", meta, vec![lit])
    }

    pub fn atom_name(&self) -> Option<&str> {
        match self {
            Q::Atom(a) => Some(a),
            _ => None,
        }
    }
}
