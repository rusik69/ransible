//! Native `ansible.utils.validate` JSON-schema filter (`ansible.utils.jsonschema` engine).
//!
//! Validation uses the `jsonschema` crate (Draft 4/6/7/2019-09/2020-12). Error
//! dictionaries follow ansible.utils + Python jsonschema 4.x (`message`, `data_path`,
//! `json_path`, `schema_path`, `relative_schema`, `expected`, `validator`, `found`).
use jsonschema::Draft;
use jsonschema::error::{TypeKind, ValidationErrorKind};
use minijinja::value::{Kwargs, Rest, Value as MValue};
use minijinja::{Error as MjError, ErrorKind};
use serde_json::{Map, Value};

fn err(msg: impl Into<String>) -> MjError {
    MjError::new(ErrorKind::InvalidOperation, msg.into())
}

fn py_repr(v: &Value) -> String {
    crate::pyfmt::py_repr(v)
}

fn ptr_tokens(ptr: &str) -> Vec<String> {
    if ptr.is_empty() || ptr == "/" {
        return Vec::new();
    }
    ptr.split('/')
        .skip(1)
        .map(|s| s.replace("~1", "/").replace("~0", "~"))
        .collect()
}

fn resolve_pointer<'a>(root: &'a Value, tokens: &[String]) -> Option<&'a Value> {
    let mut cur = root;
    for t in tokens {
        cur = match cur {
            Value::Object(m) => m.get(t)?,
            Value::Array(a) => {
                let i: usize = t.parse().ok()?;
                a.get(i)?
            }
            _ => return None,
        };
    }
    Some(cur)
}

fn python_message(
    kind: &ValidationErrorKind,
    instance: &Value,
    schema: &Value,
    draft: Option<Draft>,
    check_format: bool,
) -> String {
    let inst = py_repr(instance);
    match kind {
        ValidationErrorKind::Type { kind: tk } => {
            let expected = schema.get("type").cloned().unwrap_or(Value::Null);
            let types = match (&expected, tk) {
                (Value::String(s), _) => format!("'{s}'"),
                (Value::Array(a), _) => a
                    .iter()
                    .map(|v| match v {
                        Value::String(s) => format!("'{s}'"),
                        other => py_repr(other),
                    })
                    .collect::<Vec<_>>()
                    .join(", "),
                (_, TypeKind::Single(t)) => format!("'{}'", t),
                (_, TypeKind::Multiple(t)) => t
                    .iter()
                    .map(|x| format!("'{x}'"))
                    .collect::<Vec<_>>()
                    .join(", "),
            };
            format!("{inst} is not of type {types}")
        }
        ValidationErrorKind::Required { property } => {
            format!("{} is a required property", py_repr(property))
        }
        ValidationErrorKind::AdditionalProperties { unexpected } => {
            if let Some(pats) = schema.get("patternProperties").and_then(|v| v.as_object()) {
                let pats = pats
                    .keys()
                    .map(|k| format!("'{k}'"))
                    .collect::<Vec<_>>()
                    .join(", ");
                if unexpected.len() == 1 {
                    format!(
                        "{} does not match any of the regexes: {pats}",
                        py_repr(&Value::String(unexpected[0].clone()))
                    )
                } else {
                    format!("{inst} does not match any of the regexes: {pats}")
                }
            } else {
                let items = unexpected
                    .iter()
                    .map(|k| format!("'{k}'"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let verb = if unexpected.len() == 1 {
                    "was unexpected"
                } else {
                    "were unexpected"
                };
                format!("Additional properties are not allowed ({items} {verb})")
            }
        }
        ValidationErrorKind::AdditionalItems { limit } => {
            let extra = instance
                .as_array()
                .map(|a| a.iter().skip(*limit).cloned().collect::<Vec<_>>())
                .unwrap_or_default();
            let items = extra.iter().map(py_repr).collect::<Vec<_>>().join(", ");
            format!("Additional items are not allowed ({items} unexpected)")
        }
        ValidationErrorKind::Enum { options } => {
            format!("{inst} is not one of {}", py_repr(options))
        }
        ValidationErrorKind::Constant { expected_value } => {
            format!("{} was expected", py_repr(expected_value))
        }
        ValidationErrorKind::Minimum { limit } => {
            format!("{inst} is less than the minimum of {}", py_repr(limit))
        }
        ValidationErrorKind::Maximum { limit } => {
            format!("{inst} is greater than the maximum of {}", py_repr(limit))
        }
        ValidationErrorKind::ExclusiveMinimum { limit } => {
            format!(
                "{inst} is less than or equal to the minimum of {}",
                py_repr(limit)
            )
        }
        ValidationErrorKind::ExclusiveMaximum { limit } => {
            format!(
                "{inst} is greater than or equal to the maximum of {}",
                py_repr(limit)
            )
        }
        ValidationErrorKind::MultipleOf { .. } => {
            let expected = schema.get("multipleOf").cloned().unwrap_or(Value::Null);
            format!("{inst} is not a multiple of {}", py_repr(&expected))
        }
        ValidationErrorKind::MinLength { .. } => format!("{inst} is too short"),
        ValidationErrorKind::MaxLength { .. } => format!("{inst} is too long"),
        ValidationErrorKind::Pattern { pattern } => {
            format!("{inst} does not match '{pattern}'")
        }
        ValidationErrorKind::MinItems { .. } => format!("{inst} is too short"),
        ValidationErrorKind::MaxItems { .. } => format!("{inst} is too long"),
        ValidationErrorKind::UniqueItems => format!("{inst} has non-unique elements"),
        ValidationErrorKind::Contains => {
            format!("{inst} does not contain items matching the given schema")
        }
        ValidationErrorKind::MinContains { limit } => {
            format!("{inst} must contain at least {limit} items matching the given schema")
        }
        ValidationErrorKind::MaxContains { limit } => {
            format!("{inst} must contain at most {limit} items matching the given schema")
        }
        ValidationErrorKind::MinProperties { .. } => {
            format!("{inst} does not have enough properties")
        }
        ValidationErrorKind::MaxProperties { .. } => format!("{inst} has too many properties"),
        ValidationErrorKind::AnyOf { .. } | ValidationErrorKind::OneOfNotValid { .. } => {
            format!("{inst} is not valid under any of the given schemas")
        }
        ValidationErrorKind::OneOfMultipleValid { .. } => {
            let schemas = schema
                .get("oneOf")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let mut valid = Vec::new();
            for sub in &schemas {
                let mut o = jsonschema::options().should_validate_formats(check_format);
                if let Some(d) = draft {
                    o = o.with_draft(d);
                }
                if o.build(sub).map(|v| v.is_valid(instance)).unwrap_or(false) {
                    valid.push(sub.clone());
                }
            }
            if valid.is_empty() {
                valid = schemas;
            } else {
                let first = valid.remove(0);
                valid.push(first);
            }
            format!(
                "{inst} is valid under each of {}",
                valid.iter().map(py_repr).collect::<Vec<_>>().join(", ")
            )
        }
        ValidationErrorKind::Not { .. } => {
            let sub = schema.get("not").cloned().unwrap_or(Value::Null);
            format!("{inst} should not be valid under {}", py_repr(&sub))
        }
        ValidationErrorKind::FalseSchema => format!("False schema does not allow {inst}"),
        ValidationErrorKind::Format { format } => format!("{inst} is not a '{format}'"),
        ValidationErrorKind::PropertyNames { error } => error.to_string(),
        _ => format!("{inst} validation error"),
    }
}

fn keyword(kind: &ValidationErrorKind) -> String {
    match kind {
        ValidationErrorKind::FalseSchema => String::new(),
        ValidationErrorKind::BacktrackLimitExceeded { .. }
        | ValidationErrorKind::Pattern { .. } => "pattern".into(),
        _ => kind.keyword().to_string(),
    }
}

type PathKey = Vec<(u8, String, u64)>;

fn path_key(tokens: &[String]) -> PathKey {
    tokens
        .iter()
        .map(|t| match t.parse::<u64>() {
            Ok(n) => (0, String::new(), n),
            Err(_) => (1, t.clone(), 0),
        })
        .collect()
}

fn json_path(root: &Value, tokens: &[String]) -> String {
    let mut out = String::from("$");
    let mut cur = root;
    for t in tokens {
        if matches!(cur, Value::Array(_)) {
            out.push('[');
            out.push_str(t);
            out.push(']');
        } else {
            out.push('.');
            out.push_str(t);
        }
        cur = match cur {
            Value::Array(a) => t
                .parse::<usize>()
                .ok()
                .and_then(|i| a.get(i))
                .unwrap_or(&Value::Null),
            Value::Object(m) => m.get(t).unwrap_or(&Value::Null),
            _ => &Value::Null,
        };
    }
    out
}

fn validate_one(
    schema: &Value,
    data: &Value,
    draft: Option<Draft>,
    check_format: bool,
) -> Result<Vec<Value>, String> {
    let mut opts = jsonschema::options().should_validate_formats(check_format);
    if let Some(d) = draft {
        opts = opts.with_draft(d);
    }
    let validator = opts.build(schema).map_err(|e| format!("'{e}'"))?;
    let mut rows: Vec<(PathKey, Value)> = Vec::new();
    for error in validator.iter_errors(data) {
        let inst = error.instance();
        let spath = ptr_tokens(error.schema_path().as_str());
        let eval_path: Vec<String> = ptr_tokens(error.evaluation_path().as_str())
            .into_iter()
            .filter(|t| t != "$ref")
            .collect();
        let kw = keyword(error.kind());
        let bool_schema = matches!(error.kind(), ValidationErrorKind::FalseSchema);
        let schema_path = if bool_schema {
            Vec::new()
        } else {
            let mut full = eval_path;
            if full.last().map(String::as_str) != Some(kw.as_str()) && !kw.is_empty() {
                full.push(kw.clone());
            }
            full
        };
        let relative_schema = if bool_schema {
            schema.clone()
        } else {
            let mut node_path = spath;
            if node_path.last().map(String::as_str) == Some(kw.as_str()) {
                node_path.pop();
            } else if let Some(pos) = node_path.iter().rposition(|x| x == &kw) {
                node_path.truncate(pos);
            }
            resolve_pointer(schema, &node_path)
                .cloned()
                .unwrap_or(Value::Null)
        };
        let expected = if bool_schema {
            Value::Null
        } else if let Some(obj) = relative_schema.as_object() {
            obj.get(&kw).cloned().unwrap_or(Value::Null)
        } else {
            Value::Null
        };
        let tokens = ptr_tokens(error.instance_path().as_str());
        let mut obj = Map::new();
        obj.insert(
            "message".into(),
            Value::String(python_message(
                error.kind(),
                inst,
                &relative_schema,
                draft,
                check_format,
            )),
        );
        obj.insert("data_path".into(), Value::String(tokens.join(".")));
        obj.insert("json_path".into(), Value::String(json_path(data, &tokens)));
        obj.insert("schema_path".into(), Value::String(schema_path.join(".")));
        obj.insert("relative_schema".into(), relative_schema);
        obj.insert("expected".into(), expected);
        obj.insert(
            "validator".into(),
            if bool_schema {
                Value::Null
            } else {
                Value::String(kw)
            },
        );
        obj.insert("found".into(), inst.as_ref().clone());
        rows.push((path_key(&tokens), Value::Object(obj)));
    }
    rows.sort_by(|a, b| a.0.cmp(&b.0));
    Ok(rows.into_iter().map(|(_, v)| v).collect())
}

fn draft_from_name(name: Option<&str>) -> Option<Draft> {
    match name {
        Some("draft7") => Some(Draft::Draft7),
        Some("draft6") => Some(Draft::Draft6),
        Some("draft4") => Some(Draft::Draft4),
        Some("2019-09") => Some(Draft::Draft201909),
        Some("2020-12") => Some(Draft::Draft202012),
        _ => None,
    }
}

/// `ansible.utils.validate(data, criteria, engine='ansible.utils.jsonschema', ...)`.
pub fn validate_from_filter(
    data: &MValue,
    rest: &Rest<MValue>,
    kw: &Kwargs,
) -> Result<MValue, MjError> {
    let Some(criteria) = rest.first() else {
        return Err(err(
            "Missing either 'data' or 'criteria' value in filter input, refer 'ansible.utils.validate' filter plugin documentation for details",
        ));
    };
    if let Ok(engine) = kw.get::<String>("engine")
        && engine != "ansible.utils.jsonschema"
        && engine != "jsonschema"
    {
        if !engine.contains('.') {
            return Err(err(
                "validate lookup plugin failed with errors: Parser name should be provided as a full name including collection",
            ));
        }
        return Err(err(format!(
            "validate lookup plugin failed with errors: For engine '{engine}' error loading the corresponding validate plugin: No module named 'ansible_collections.{}...'",
            engine.rsplit_once('.').map(|(a, _)| a).unwrap_or("")
        )));
    }
    let data_j: Value = serde_json::to_value(data).unwrap_or(Value::Null);
    let data_owned = match data_j {
        Value::String(s) => serde_json::from_str::<Value>(&s).map_err(|e| {
            err(format!(
                "'data' option value is invalid, value should a valid JSON. Failed to read with error '{e}'"
            ))
        })?,
        other => other,
    };
    let criteria_j: Value = serde_json::to_value(criteria).unwrap_or(Value::Null);
    let items: Vec<Value> = match criteria_j {
        Value::Array(a) => a,
        other => vec![other],
    };
    let mut schemas = Vec::new();
    for item in items {
        if let Value::String(s) = &item {
            let parsed: Value = serde_json::from_str(s).map_err(|e| {
                err(format!(
                    "'criteria' option value is invalid, value should a valid JSON. Failed to read with error '{e}'"
                ))
            })?;
            schemas.push(parsed);
        } else {
            schemas.push(item);
        }
    }
    let kw_draft = kw.get::<String>("draft").ok();
    let kw_check_format = kw.get::<MValue>("check_format").ok().map(|v| v.is_true());
    let (draft_name, check_format) = crate::template::with_vars(|vars| {
        let var_draft = vars
            .get("ansible_validate_jsonschema_draft")
            .and_then(Value::as_str)
            .map(String::from);
        let env_draft = std::env::var("ANSIBLE_VALIDATE_JSONSCHEMA_DRAFT").ok();
        let var_fmt = vars
            .get("ansible_validate_jsonschema_check_format")
            .map(crate::template::truthy_json);
        let env_fmt = std::env::var("ANSIBLE_VALIDATE_JSONSCHEMA_CHECK_FORMAT")
            .ok()
            .map(|v| crate::config::truthy(&v));
        (
            kw_draft.clone().or(var_draft).or(env_draft),
            kw_check_format.or(var_fmt).or(env_fmt).unwrap_or(true),
        )
    });
    let draft = draft_from_name(draft_name.as_deref());
    let mut all = Vec::new();
    for schema in schemas {
        let mut part = validate_one(&schema, &data_owned, draft, check_format).map_err(err)?;
        all.append(&mut part);
    }
    Ok(MValue::from(minijinja::value::Serde(Value::Array(all))))
}
