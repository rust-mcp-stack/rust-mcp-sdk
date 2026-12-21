use rust_mcp_macros::JsonSchema;
use serde_json::{json, Number, Value};

#[test]
fn test_schema_number() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    struct TestStruct {
        pub b: Number,
    }

    assert_eq!(
        serde_json::to_string(&TestStruct::json_schema()).unwrap(),
        r#"{"properties":{"b":{"type":"number"}},"required":["b"],"type":"object"}"#
    )
}

#[test]
fn test_schema_value_accepts_any_json_value() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    struct TestStruct {
        imported: Value,
        qualified: serde_json::Value,
    }

    let schema = TestStruct::json_schema();
    let properties = schema["properties"].as_object().unwrap();

    assert_eq!(properties["imported"], json!({}));
    assert_eq!(properties["qualified"], json!({}));
}

/// Recursively assert that no schema object emits an array-valued `type`.
fn assert_no_array_type(value: &Value) {
    match value {
        Value::Object(map) => {
            if let Some(ty) = map.get("type") {
                assert!(
                    !ty.is_array(),
                    "derived schema must not emit an array-valued `type`: {value}"
                );
            }
            for child in map.values() {
                assert_no_array_type(child);
            }
        }
        Value::Array(items) => {
            for item in items {
                assert_no_array_type(item);
            }
        }
        _ => {}
    }
}

/// The `Option<T>` null encoding, asserted on the raw emitted schema.
///
/// This pins the schema a tool's `inputSchema` carries. Nullability must use
/// single-type `anyOf` branches, not an array-valued `type` (which portability
/// checkers such as MCP Inspector reject or warn about). The elicit form test is
/// deliberately not a substitute: that path projects the wrapper back to a scalar
/// before its assertions, so it cannot see whether the wrapper was applied at all.
///
/// The whole schema is compared by equality rather than field by field. Keywords in
/// one schema object are conjunctive, so a stray sibling assertion — an `enum` beside
/// a wrapper, or a top-level `oneOf` beside the `anyOf` wrapper — makes `null` invalid
/// again while every targeted assertion still passes. Only exact equality rules that
/// out.
#[test]
fn test_option_null_encoding_per_inner_shape() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    enum Colour {
        Red,
        Green,
    }

    #[allow(unused)]
    #[derive(JsonSchema)]
    struct Inner {
        pub a: String,
    }

    #[allow(unused)]
    #[derive(JsonSchema)]
    struct AllOptionShapes {
        pub text: Option<String>,
        pub number: Option<i32>,
        pub big: Option<i64>,
        pub ratio: Option<f64>,
        pub flag: Option<bool>,
        pub list: Option<Vec<String>>,
        pub nested: Option<Inner>,
        pub colour: Option<Colour>,
        pub double: Option<Option<String>>,
        pub triple: Option<Option<Option<String>>>,
    }

    let schema = serde_json::Value::Object(AllOptionShapes::json_schema());

    assert_eq!(
        schema,
        serde_json::json!({
            "type": "object",
            "properties": {
                // Every inner shape gets a single-type non-null branch plus a null branch.
                "text": {
                    "anyOf": [ { "type": "string" }, { "type": "null" } ]
                },
                "number": {
                    "anyOf": [ { "type": "integer" }, { "type": "null" } ]
                },
                "big": {
                    "anyOf": [ { "type": "integer" }, { "type": "null" } ]
                },
                "ratio": {
                    "anyOf": [ { "type": "number" }, { "type": "null" } ]
                },
                "flag": {
                    "anyOf": [ { "type": "boolean" }, { "type": "null" } ]
                },
                "list": {
                    "anyOf": [
                        { "type": "array", "items": { "type": "string" } },
                        { "type": "null" }
                    ]
                },
                "nested": {
                    "anyOf": [
                        {
                            "type": "object",
                            "properties": { "a": { "type": "string" } },
                            "required": ["a"]
                        },
                        { "type": "null" }
                    ]
                },

                // A derived enum has no top-level `type`; the wrapper keeps its `oneOf`
                // assertions intact.
                "colour": {
                    "anyOf": [
                        { "oneOf": [ { "enum": ["Red"] }, { "enum": ["Green"] } ] },
                        { "type": "null" }
                    ]
                },

                // Nested syntactic options flatten to one wrapper and one null branch.
                "double": {
                    "anyOf": [ { "type": "string" }, { "type": "null" } ]
                },
                "triple": {
                    "anyOf": [ { "type": "string" }, { "type": "null" } ]
                }
            }
        }),
        "raw Option<T> schema drifted"
    );

    assert_no_array_type(&schema);

    // Optionality stays encoded by `required`, which no optional field joins.
    assert!(schema.get("required").is_none());
}

/// A type whose hand-written schema already carries an *array* `type`.
///
/// The derive recurses into this via `Option<MultiType>` (it calls the inherent
/// `MultiType::json_schema()`), so the resulting `{"type":["string","integer"]}`
/// reaches the array-`type` append arm in `type_to_json_schema`. That arm is the
/// only place a pre-existing type *array* is widened with `"null"`; every derived
/// inner shape emits either a scalar `type` (widened by the string arm) or an
/// already-null-bearing `Option<Option<T>>` (the uniqueness path). Without this
/// fixture the append arm can be neutered to a no-op and the suite still passes.
struct MultiType;

impl MultiType {
    pub fn json_schema() -> serde_json::Map<String, serde_json::Value> {
        match serde_json::json!({ "type": ["string", "integer"] }) {
            serde_json::Value::Object(map) => map,
            _ => unreachable!("object literal"),
        }
    }
}

/// Pins the custom multi-type inner schema behavior: the derive only layers
/// nullability around the author's schema and does not rewrite an array-valued
/// `type` inside the non-null branch. Derived types never emit type arrays, but
/// hand-written multi-type schemas remain the author's responsibility.
#[test]
fn test_option_wraps_custom_array_type_schema_in_anyof() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    struct Holder {
        pub multi: Option<MultiType>,
    }

    let schema = serde_json::Value::Object(Holder::json_schema());
    let field = schema
        .pointer("/properties/multi")
        .expect("multi field present");

    assert_eq!(
        field,
        &serde_json::json!({
            "anyOf": [
                { "type": ["string", "integer"] },
                { "type": "null" }
            ]
        }),
        "custom inner type array must stay untouched inside the non-null branch"
    );
}

/// Field-level annotations belong on the wrapper once; the non-null branch must
/// not repeat them.
#[test]
fn test_option_annotations_stay_on_wrapper_once() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    struct Holder {
        /// Email address.
        #[json_schema(
            title = "Email",
            description = "The email address",
            format = "email",
            min_length = 5,
            max_length = 255,
            default = "none@example.com"
        )]
        pub email: Option<String>,

        #[json_schema(title = "Age", minimum = 0, maximum = 150, default = 18)]
        pub age: Option<i64>,

        #[json_schema(title = "Name")]
        pub name: Option<Option<String>>,
    }

    let schema = serde_json::Value::Object(Holder::json_schema());
    assert_eq!(
        schema["properties"],
        serde_json::json!({
            "email": {
                "anyOf": [ { "type": "string" }, { "type": "null" } ],
                "title": "Email",
                "description": "The email address",
                "format": "email",
                "minLength": 5,
                "maxLength": 255,
                "default": "none@example.com"
            },
            "age": {
                "anyOf": [ { "type": "integer" }, { "type": "null" } ],
                "title": "Age",
                "minimum": 0,
                "maximum": 150,
                "default": 18
            },
            "name": {
                "anyOf": [ { "type": "string" }, { "type": "null" } ],
                "title": "Name"
            }
        })
    );
    assert_no_array_type(&schema);
}

/// `Option<Vec<T>>` length constraints still reach the array branch as
/// `minItems`/`maxItems` (just like `Vec<T>`), while the wrapper keeps the
/// existing `minLength`/`maxLength` siblings for parity with prior output.
#[test]
fn test_option_vec_length_constraints_map_to_items() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    struct Holder {
        #[json_schema(
            title = "Tags",
            description = "List of tags",
            min_length = 1,
            max_length = 5
        )]
        pub tags: Option<Vec<String>>,
    }

    let schema = serde_json::Value::Object(Holder::json_schema());
    assert_eq!(
        schema["properties"]["tags"],
        serde_json::json!({
            "anyOf": [
                {
                    "type": "array",
                    "items": { "type": "string" },
                    "minItems": 1,
                    "maxItems": 5
                },
                { "type": "null" }
            ],
            "title": "Tags",
            "description": "List of tags",
            "minLength": 1,
            "maxLength": 5
        })
    );
    assert_no_array_type(&schema);
}

/// A hand-written schema that is already nullable must not be wrapped a second
/// time when used inside `Option<T>`.
#[test]
fn test_option_reuses_existing_nullable_anyof_wrapper() {
    struct AlreadyNullable;

    impl AlreadyNullable {
        pub fn json_schema() -> serde_json::Map<String, serde_json::Value> {
            match serde_json::json!({
                "anyOf": [
                    { "type": "string" },
                    { "type": "null" }
                ]
            }) {
                serde_json::Value::Object(map) => map,
                _ => unreachable!("object literal"),
            }
        }
    }

    #[allow(unused)]
    #[derive(JsonSchema)]
    struct Holder {
        pub value: Option<AlreadyNullable>,
    }

    let schema = serde_json::Value::Object(Holder::json_schema());
    assert_eq!(
        schema["properties"]["value"],
        serde_json::json!({
            "anyOf": [ { "type": "string" }, { "type": "null" } ]
        })
    );
}

/// The schema change must not alter serde behavior: omitted and explicit `null`
/// optional fields still deserialize to `None`.
#[test]
fn serde_behavior_unchanged_for_optional_fields() {
    #[allow(unused)]
    #[derive(serde::Deserialize, JsonSchema)]
    struct Payload {
        pub name: Option<String>,
    }

    let omitted: Payload = serde_json::from_str("{}").unwrap();
    assert_eq!(omitted.name, None);

    let explicit_null: Payload = serde_json::from_str(r#"{"name": null}"#).unwrap();
    assert_eq!(explicit_null.name, None);

    let present: Payload = serde_json::from_str(r#"{"name": "Ada"}"#).unwrap();
    assert_eq!(present.name.as_deref(), Some("Ada"));
}

/// `x-mcp-header` stays a sibling of the `anyOf` wrapper rather than landing
/// inside the non-null branch.
#[test]
fn test_option_x_mcp_header_sibling() {
    #[allow(unused)]
    #[derive(JsonSchema)]
    struct Holder {
        #[json_schema(x_mcp_header = "Region")]
        pub region: Option<String>,
    }

    let schema = serde_json::Value::Object(Holder::json_schema());
    assert_eq!(
        schema["properties"]["region"],
        serde_json::json!({
            "anyOf": [ { "type": "string" }, { "type": "null" } ],
            "x-mcp-header": "Region"
        })
    );
    assert!(schema.get("required").is_none());
}
