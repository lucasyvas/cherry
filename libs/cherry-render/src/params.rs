// SPDX-FileCopyrightText: 2026 Lucas Vasilakopoulos
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Query-parameter binding: `{{name}}` tokens become dialect placeholders and
//! typed bind values.
//!
//! Postgres gets `$1, $2, …`. Values are bound in token order, preserving the
//! declared primitive so an absent value can be a correctly-typed `NULL`.
//! Single braces are ordinary SQL text.

use cherry_a2ui::{ParamDefinition, ParamType, Scalar};
use regex::Regex;
use sqlx::any::AnyArguments;
use sqlx::query::Query;
use sqlx::{Any, AssertSqlSafe};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::LazyLock;

use crate::config::Dialect;

/// Raw query-string parameters, keyed by name.
pub type Params = BTreeMap<String, String>;

/// A resolved bind value, carrying the declared type so a missing value can be
/// bound as a correctly-typed `NULL`.
#[derive(Debug, Clone, PartialEq)]
pub enum ParamValue {
    /// A string (or string `NULL`).
    String(Option<String>),
    /// A number (or number `NULL`).
    Number(Option<f64>),
    /// A boolean (or boolean `NULL`).
    Bool(Option<bool>),
}

impl ParamValue {
    /// Bind this value onto a query, consuming and returning the query.
    pub(crate) fn bind<'q>(
        self,
        query: Query<'q, Any, AnyArguments>,
    ) -> Query<'q, Any, AnyArguments> {
        match self {
            Self::String(value) => query.bind(value),
            Self::Number(value) => query.bind(value),
            Self::Bool(value) => query.bind(value),
        }
    }
}

/// The `{{name}}` token pattern: `{{`, a run with no braces, then `}}`.
static PARAM_TOKEN: LazyLock<Result<Regex, String>> =
    LazyLock::new(|| Regex::new(r"\{\{([^{}]*)\}\}").map_err(|err| err.to_string()));

/// Whether `index` sits inside a single-quoted SQL string literal.
///
/// Postgres literals are single-quoted and escape an embedded quote by doubling
/// it (`''`). A `{{name}}` token written inside one is rewritten in place
/// (`'{{name}}'` → `'$1'`), binding the literal text instead of a placeholder.
fn inside_string_literal(sql: &str, index: usize) -> bool {
    let bytes = sql.as_bytes();
    let mut in_string = false;
    let mut i = 0;

    while i < index {
        if bytes[i] == b'\'' {
            if in_string && bytes.get(i + 1) == Some(&b'\'') {
                i += 2;
                continue;
            }

            in_string = !in_string;
        }

        i += 1;
    }

    in_string
}

/// Rewrite `{{name}}` tokens into dialect placeholders, returning the SQL and
/// the parameter names in token order. Matches are visited left to right, so a
/// repeated token binds each occurrence. A malformed or empty token, or one
/// inside a string literal, is an error.
pub(crate) fn bind_template(sql: &str, dialect: Dialect) -> Result<(String, Vec<String>), String> {
    let token = PARAM_TOKEN.as_ref().map_err(Clone::clone)?;

    let mut out = String::with_capacity(sql.len());
    let mut names: Vec<String> = Vec::new();
    let mut cursor = 0;

    for captures in token.captures_iter(sql) {
        let whole = captures
            .get(0)
            .ok_or_else(|| "invalid query parameter token".to_owned())?;

        let name = captures.get(1).map_or("", |group| group.as_str()).trim();

        if name.is_empty() {
            return Err("empty query parameter name".to_owned());
        }

        if inside_string_literal(sql, whole.start()) {
            return Err(format!(
                "query parameter `{name}` must be written bare, not inside a string literal"
            ));
        }

        out.push_str(&sql[cursor..whole.start()]);
        names.push(name.to_owned());

        match dialect {
            Dialect::Postgres => out.push_str(&format!("${}", names.len())),
        }

        cursor = whole.end();
    }

    out.push_str(&sql[cursor..]);

    if out.contains("{{") || out.contains("}}") {
        return Err("unterminated query parameter token".to_owned());
    }

    Ok((out, names))
}

/// The distinct query parameter names a query references as `{{name}}` tokens.
///
/// # Errors
///
/// Returns a message for a malformed token.
pub(crate) fn referenced(sql: &str, dialect: Dialect) -> Result<BTreeSet<String>, String> {
    let (_, names) = bind_template(sql, dialect)?;
    Ok(names.into_iter().collect())
}

/// The first request parameter the query does not reference as a `{{name}}`
/// token, if any. The stored query is the source of truth for the parameters
/// it binds, so an unreferenced value would otherwise be silently ignored.
///
/// # Errors
///
/// Returns a message for a malformed token.
pub(crate) fn unused_param(
    sql: &str,
    dialect: Dialect,
    request: &Params,
) -> Result<Option<String>, String> {
    let referenced = referenced(sql, dialect)?;

    Ok(request
        .keys()
        .find(|name| !referenced.contains(*name))
        .cloned())
}

/// Resolve a request value (or the declared default, or a typed `NULL`) into a
/// bind value.
///
/// # Errors
///
/// Returns a message when a supplied value does not parse as the declared type.
pub(crate) fn resolve(
    name: &str,
    definition: &ParamDefinition,
    raw: Option<&str>,
) -> Result<ParamValue, String> {
    let Some(raw) = raw else {
        return Ok(match &definition.default {
            Some(default) => from_scalar(default),
            None => typed_null(&definition.ty),
        });
    };

    match definition.ty {
        ParamType::String => Ok(ParamValue::String(Some(raw.to_owned()))),

        ParamType::Number => raw
            .parse::<f64>()
            .map(|value| ParamValue::Number(Some(value)))
            .map_err(|_| format!("query parameter `{name}` must be a number")),

        ParamType::Bool => parse_bool(raw)
            .map(|value| ParamValue::Bool(Some(value)))
            .ok_or_else(|| format!("query parameter `{name}` must be a boolean")),
    }
}

/// Parse the accepted boolean spellings.
fn parse_bool(raw: &str) -> Option<bool> {
    match raw {
        "true" | "1" => Some(true),
        "false" | "0" => Some(false),
        _ => None,
    }
}

/// A typed `NULL` for a parameter with no value and no default.
fn typed_null(ty: &ParamType) -> ParamValue {
    match ty {
        ParamType::String => ParamValue::String(None),
        ParamType::Number => ParamValue::Number(None),
        ParamType::Bool => ParamValue::Bool(None),
    }
}

/// Convert a declared default scalar into a bind value.
fn from_scalar(scalar: &Scalar) -> ParamValue {
    match scalar {
        Scalar::String(value) => ParamValue::String(Some(value.clone())),
        Scalar::Number(value) => ParamValue::Number(Some(*value)),
        Scalar::Bool(value) => ParamValue::Bool(Some(*value)),
    }
}

/// A prepared query: placeholder SQL plus its bind values, in order.
pub(crate) struct Prepared {
    /// The template with `{{name}}` tokens replaced by placeholders.
    pub(crate) sql: String,
    /// The resolved values, in token order.
    pub(crate) values: Vec<ParamValue>,
}

impl Prepared {
    /// Build a bound query borrowing this prepared SQL.
    pub(crate) fn query(&self) -> Query<'_, Any, AnyArguments> {
        let mut query = sqlx::query(AssertSqlSafe(self.sql.as_str()));

        for value in &self.values {
            query = value.clone().bind(query);
        }

        query
    }
}

/// Rewrite a template and resolve its values into a [`Prepared`] query.
///
/// # Errors
///
/// Returns a message for a malformed token, an undeclared parameter, or a
/// supplied value that does not parse as its declared type.
pub(crate) fn prepare(
    sql: &str,
    dialect: Dialect,
    definitions: &BTreeMap<String, ParamDefinition>,
    request: &Params,
) -> Result<Prepared, String> {
    let (sql, names) = bind_template(sql, dialect)?;
    let mut values = Vec::with_capacity(names.len());

    for name in &names {
        let definition = definitions
            .get(name)
            .ok_or_else(|| format!("unknown query parameter `{name}`"))?;

        values.push(resolve(
            name,
            definition,
            request.get(name).map(String::as_str),
        )?);
    }

    Ok(Prepared { sql, values })
}

#[cfg(test)]
mod tests {
    #![expect(clippy::unwrap_used, reason = "test assertions")]

    use super::*;

    fn string_param(default: Option<Scalar>) -> ParamDefinition {
        ParamDefinition {
            description: String::new(),
            ty: ParamType::String,
            default,
        }
    }

    #[test]
    fn postgres_tokens_become_numbered_placeholders() {
        let (sql, names) = bind_template(
            "SELECT * FROM t WHERE a = {{a}} AND b = {{ b }}",
            Dialect::Postgres,
        )
        .unwrap();

        assert_eq!(sql, "SELECT * FROM t WHERE a = $1 AND b = $2");
        assert_eq!(names, vec!["a", "b"]);
    }

    #[test]
    fn repeated_tokens_bind_each_occurrence() {
        let (sql, names) = bind_template("{{a}} + {{a}}", Dialect::Postgres).unwrap();
        assert_eq!(sql, "$1 + $2");
        assert_eq!(names, vec!["a", "a"]);
    }

    #[test]
    fn referenced_collects_distinct_tokens() {
        let names = referenced("{{a}} = {{ b }} OR {{a}} = {{c}}", Dialect::Postgres).unwrap();

        assert_eq!(names.len(), 3);
        assert!(names.contains("a") && names.contains("b") && names.contains("c"));
    }

    #[test]
    fn unused_param_names_the_first_unreferenced_supplied_value() {
        let request = Params::from([
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "2".to_owned()),
            ("c".to_owned(), "3".to_owned()),
        ]);

        assert_eq!(
            unused_param("{{a}} = {{b}}", Dialect::Postgres, &request).unwrap(),
            Some("c".to_owned())
        );
    }

    #[test]
    fn referenced_supplied_values_are_allowed() {
        let request = Params::from([
            ("a".to_owned(), "1".to_owned()),
            ("b".to_owned(), "2".to_owned()),
        ]);

        assert_eq!(
            unused_param("{{a}} = {{b}}", Dialect::Postgres, &request).unwrap(),
            None
        );
    }

    #[test]
    fn empty_request_is_allowed() {
        assert_eq!(
            unused_param("{{a}}", Dialect::Postgres, &Params::new()).unwrap(),
            None
        );
    }

    #[test]
    fn token_inside_a_string_literal_is_rejected() {
        assert!(bind_template("SELECT * FROM t WHERE s = '{{x}}'", Dialect::Postgres).is_err());
    }

    #[test]
    fn token_after_a_literal_is_allowed() {
        let (sql, names) = bind_template(
            "SELECT 'literal' AS a FROM t WHERE s = {{x}}",
            Dialect::Postgres,
        )
        .unwrap();

        assert_eq!(sql, "SELECT 'literal' AS a FROM t WHERE s = $1");
        assert_eq!(names, vec!["x"]);
    }

    #[test]
    fn doubled_quote_keeps_a_token_inside_a_literal() {
        assert!(bind_template("SELECT 'it''s {{x}}'", Dialect::Postgres).is_err());
    }

    #[test]
    fn single_braces_are_literal() {
        let (sql, names) =
            bind_template("SELECT '{1,2}' AS arr, {{x}}", Dialect::Postgres).unwrap();

        assert_eq!(sql, "SELECT '{1,2}' AS arr, $1");
        assert_eq!(names, vec!["x"]);
    }

    #[test]
    fn empty_token_is_rejected() {
        assert!(bind_template("SELECT {{}}", Dialect::Postgres).is_err());
    }

    #[test]
    fn unterminated_token_is_rejected() {
        assert!(bind_template("SELECT {{oops", Dialect::Postgres).is_err());
        assert!(unused_param("SELECT {{oops", Dialect::Postgres, &Params::new()).is_err());

        assert!(
            prepare(
                "SELECT {{oops",
                Dialect::Postgres,
                &BTreeMap::new(),
                &Params::new()
            )
            .is_err()
        );
    }

    #[test]
    fn stray_closing_braces_are_rejected() {
        assert!(bind_template("SELECT a }} b", Dialect::Postgres).is_err());
    }

    #[test]
    fn missing_param_uses_the_default() {
        let definition = string_param(Some(Scalar::String("active".into())));
        assert_eq!(
            resolve("status", &definition, None).unwrap(),
            ParamValue::String(Some("active".into()))
        );
    }

    #[test]
    fn missing_param_without_default_is_a_typed_null() {
        let definition = string_param(None);
        assert_eq!(
            resolve("status", &definition, None).unwrap(),
            ParamValue::String(None)
        );
    }

    #[test]
    fn bad_number_is_rejected() {
        let definition = ParamDefinition {
            description: String::new(),
            ty: ParamType::Number,
            default: None,
        };

        assert!(resolve("age", &definition, Some("old")).is_err());
    }

    fn number_param(default: Option<Scalar>) -> ParamDefinition {
        ParamDefinition {
            description: String::new(),
            ty: ParamType::Number,
            default,
        }
    }

    fn bool_param(default: Option<Scalar>) -> ParamDefinition {
        ParamDefinition {
            description: String::new(),
            ty: ParamType::Bool,
            default,
        }
    }

    #[test]
    fn resolves_supplied_values_by_declared_type() {
        assert_eq!(
            resolve("s", &string_param(None), Some("hello")).unwrap(),
            ParamValue::String(Some("hello".into()))
        );
        assert_eq!(
            resolve("n", &number_param(None), Some("42.5")).unwrap(),
            ParamValue::Number(Some(42.5))
        );

        let boolean = bool_param(None);

        for (raw, expected) in [("true", true), ("1", true), ("false", false), ("0", false)] {
            assert_eq!(
                resolve("b", &boolean, Some(raw)).unwrap(),
                ParamValue::Bool(Some(expected))
            );
        }

        assert!(resolve("b", &boolean, Some("yes")).is_err());
    }

    #[test]
    fn missing_values_use_defaults_or_a_typed_null() {
        assert_eq!(
            resolve("s", &string_param(Some(Scalar::String("x".into()))), None).unwrap(),
            ParamValue::String(Some("x".into()))
        );
        assert_eq!(
            resolve("n", &number_param(Some(Scalar::Number(7.0))), None).unwrap(),
            ParamValue::Number(Some(7.0))
        );
        assert_eq!(
            resolve("b", &bool_param(Some(Scalar::Bool(true))), None).unwrap(),
            ParamValue::Bool(Some(true))
        );

        assert_eq!(
            resolve("n", &number_param(None), None).unwrap(),
            ParamValue::Number(None)
        );
        assert_eq!(
            resolve("b", &bool_param(None), None).unwrap(),
            ParamValue::Bool(None)
        );
    }

    #[test]
    fn prepares_placeholders_values_and_rejects_unknown_params() {
        let definitions = BTreeMap::from([
            (
                "a".to_owned(),
                string_param(Some(Scalar::String("x".into()))),
            ),
            ("b".to_owned(), number_param(None)),
            ("c".to_owned(), bool_param(None)),
        ]);

        let request = Params::from([("c".to_owned(), "true".to_owned())]);

        let prepared = prepare(
            "{{a}} {{b}} {{c}}",
            Dialect::Postgres,
            &definitions,
            &request,
        )
        .unwrap();

        assert_eq!(prepared.sql, "$1 $2 $3");
        assert_eq!(
            prepared.values,
            vec![
                ParamValue::String(Some("x".into())),
                ParamValue::Number(None),
                ParamValue::Bool(Some(true)),
            ]
        );

        // Exercises `ParamValue::bind` for each declared type.
        let _query = prepared.query();

        assert!(
            prepare(
                "{{missing}}",
                Dialect::Postgres,
                &definitions,
                &Params::new()
            )
            .is_err()
        );
    }

    #[test]
    fn prepare_rejects_a_supplied_value_that_does_not_parse() {
        let definitions = BTreeMap::from([("n".to_owned(), number_param(None))]);
        let request = Params::from([("n".to_owned(), "not-a-number".to_owned())]);

        assert!(prepare("{{n}}", Dialect::Postgres, &definitions, &request).is_err());
    }
}
