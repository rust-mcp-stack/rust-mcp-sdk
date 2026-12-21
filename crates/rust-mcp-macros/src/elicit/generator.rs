use crate::is_option;
use crate::is_vec_string;
use quote::quote;
use quote::ToTokens;
use syn::{
    punctuated::Punctuated, token::Comma, Expr, ExprLit, Ident, Lit, Meta, PathArguments, Token,
    Type,
};

fn json_field_name(field: &syn::Field) -> String {
    field
        .attrs
        .iter()
        .filter(|a| a.path().is_ident("serde"))
        .find_map(|attr| {
            // Parse everything inside #[serde(...)]
            let items = attr
                .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                .ok()?;

            for item in items {
                match item {
                    // Case 1: #[serde(rename = "field_name")]
                    Meta::NameValue(nv) if nv.path.is_ident("rename") => {
                        if let Expr::Lit(ExprLit {
                            lit: Lit::Str(lit_str),
                            ..
                        }) = nv.value
                        {
                            return Some(lit_str.value());
                        }
                    }

                    // Case 2: #[serde(rename(serialize = "a", deserialize = "b"))]
                    Meta::List(list) if list.path.is_ident("rename") => {
                        let inner_items = list
                            .parse_args_with(Punctuated::<Meta, Token![,]>::parse_terminated)
                            .ok()?;

                        for inner in inner_items {
                            if let Meta::NameValue(nv) = inner {
                                if nv.path.is_ident("serialize") || nv.path.is_ident("deserialize")
                                {
                                    if let Expr::Lit(ExprLit {
                                        lit: Lit::Str(lit_str),
                                        ..
                                    }) = nv.value
                                    {
                                        return Some(lit_str.value());
                                    }
                                }
                            }
                        }
                    }

                    _ => {}
                }
            }
            None
        })
        .unwrap_or_else(|| field.ident.as_ref().unwrap().to_string())
}

//  Form implementation generation
pub fn generate_from_impl(
    fields: &Punctuated<syn::Field, Comma>,
    base: &proc_macro2::TokenStream,
) -> (proc_macro2::TokenStream, proc_macro2::TokenStream) {
    let mut assigns = Vec::new();
    let mut idents = Vec::new();

    for field in fields {
        let ident = field.ident.as_ref().unwrap();
        let key = json_field_name(field);
        let ty = &field.ty;

        idents.push(ident);

        let block = if is_option(ty) {
            let inner = get_option_inner(ty);
            let (expected, pat, conv) = match_type(inner, &key, base);
            quote! {
                let #ident = match map.remove(#key) {
                    Some(#pat) => Some(#conv),
                    Some(other) => return Err(RpcError::parse_error().with_message(format!(
                        "Type mismatch for optional field '{}': expected {}, got {:?}",
                        #key, #expected, other
                    ))),
                    None => None,
                };
            }
        } else {
            let (expected, pat, conv) = match_type(ty, &key, base);
            quote! {
                let #ident = match map.remove(#key) {
                    Some(#pat) => #conv,
                    Some(other) => return Err(RpcError::parse_error().with_message(format!(
                        "Type mismatch for required field '{}': expected {}, got {:?}",
                        #key, #expected, other
                    ))),
                    None => return Err(RpcError::parse_error().with_message(format!("Missing required field '{}'", #key))),
                };
            }
        };

        assigns.push(block);
    }

    (quote! { #(#assigns)* }, quote! { Self { #(#idents),* } })
}

pub fn get_option_inner(ty: &Type) -> &Type {
    if let Type::Path(p) = ty {
        if let Some(seg) = p.path.segments.last() {
            if seg.ident == "Option" {
                if let PathArguments::AngleBracketed(ref args) = seg.arguments {
                    if let Some(syn::GenericArgument::Type(inner)) = args.args.first() {
                        return inner;
                    }
                }
            }
        }
    }
    panic!("Not Option<T>")
}

pub fn match_type(
    ty: &Type,
    key: &str,
    base: &proc_macro2::TokenStream,
) -> (String, proc_macro2::TokenStream, proc_macro2::TokenStream) {
    if is_vec_string(ty) {
        return (
            "string array".into(), // expected
            quote! { V::StringArray(v) },
            quote! { v },
        );
    };

    match ty {
        Type::Path(p) if p.path.is_ident("String") => (
            "string".into(),
            quote! { V::Primitive(#base::ElicitResultContentPrimitive::String(v)) },
            quote! { v.clone() },
        ),
        Type::Path(p) if p.path.is_ident("bool") => (
            "bool".into(),
            quote! { V::Primitive(#base::ElicitResultContentPrimitive::Boolean(v)) },
            quote! { v },
        ),
        Type::Path(p) if p.path.is_ident("i32") => (
            "i32".into(),
            quote! { V::Primitive(#base::ElicitResultContentPrimitive::Integer(v)) },
            quote! { (v).try_into().map_err(|_| RpcError::parse_error().with_message(format!("i32 overflow in field '{}'", #key)))? },
        ),
        Type::Path(p) if p.path.is_ident("i64") => (
            "i64".into(),
            quote! { V::Primitive(#base::ElicitResultContentPrimitive::Integer(v)) },
            quote! { v },
        ),
        _ => panic!("Unsupported type in mcp_elicit: {}", ty.to_token_stream()),
    }
}

pub fn generate_form_schema(
    struct_name: &Ident,
    base: &proc_macro2::TokenStream,
) -> proc_macro2::TokenStream {
    quote! {
        {
            // Companion to the `Option<T>` schema emission: an optional field's
            // schema is `{"anyOf": [<inner>, {"type": "null"}], ...metadata}`.
            //
            // An elicit form schema is deliberately restricted to primitive
            // definitions whose `type` is a single scalar, so
            // `PrimitiveSchemaDefinition::TryFrom` resolves it via `.as_str()`.
            // That yields `None` for an `anyOf` wrapper (and for the legacy
            // `{"type": ["X", "null"]}` union), the conversion fails, and the
            // `filter_map` below drops the property.
            //
            // Project the nullable schema back to its non-null primitive for
            // this path only. Note which schema is which: this builds the elicit
            // `requestedSchema`, so an elicitation client receives the projected
            // scalar. The tool `inputSchema` keeps the `anyOf` wrapper.
            fn __mcp_project_nullable_schema(
                obj: &serde_json::Map<String, serde_json::Value>,
            ) -> serde_json::Map<String, serde_json::Value> {
                // New shape: `anyOf` with exactly one non-null object branch
                // and at least one exact `{"type": "null"}` branch. Project to
                // the non-null branch and merge outer metadata (description,
                // title, default, ...) so form definitions keep it.
                if let Some(branches) = obj.get("anyOf").and_then(|v| v.as_array()) {
                    let is_null_branch = |b: &serde_json::Value| {
                        b.as_object()
                            .map(|o| {
                                o.len() == 1
                                    && o.get("type").and_then(|t| t.as_str()) == Some("null")
                            })
                            .unwrap_or(false)
                    };
                    let null_count = branches.iter().filter(|b| is_null_branch(b)).count();
                    let mut non_null = branches.iter().filter(|b| !is_null_branch(b));
                    let non_null_branch = match (non_null.next(), non_null.next()) {
                        (Some(branch), None) if null_count >= 1 => branch.as_object(),
                        _ => None,
                    };
                    if let Some(branch) = non_null_branch {
                        let mut out = branch.clone();
                        for (key, value) in obj {
                            if key != "anyOf" {
                                out.insert(key.clone(), value.clone());
                            }
                        }
                        return out;
                    }
                }
                // Legacy shape: exact `[T, "null"]` type union emitted by older
                // macros (and hand-written schemas). Keep collapsing it.
                let mut out = obj.clone();
                if let Some(serde_json::Value::Array(arr)) = out.get("type").cloned() {
                    // Collapse only the exact `[T, "null"]` union. A `type`
                    // union is order-independent and may legitimately carry
                    // several non-null members; picking one of those would
                    // silently change the schema's meaning. Anything else is
                    // left untouched so the conversion below rejects it.
                    let null_count = arr.iter().filter(|v| v.as_str() == Some("null")).count();
                    let non_null: Vec<&str> = arr
                        .iter()
                        .filter_map(|v| v.as_str())
                        .filter(|s| *s != "null")
                        .collect();
                    if arr.len() == 2 && null_count == 1 && non_null.len() == 1 {
                        out.insert(
                            "type".to_string(),
                            serde_json::Value::String(non_null[0].to_string()),
                        );
                    }
                }
                out
            }

            let json = #struct_name::json_schema();
            let properties = json.get("properties")
                .and_then(|v| v.as_object())
                .into_iter()
                .flatten()
                .filter_map(|(k, v)| {
                    let normalized = __mcp_project_nullable_schema(v.as_object()?);
                    #base::PrimitiveSchemaDefinition::try_from(&normalized).ok().map(|def| (k.clone(), def))
                })
                .collect();

            let required = json.get("required")
                .and_then(|v| v.as_array())
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(String::from))
                .collect();

            #base::ElicitRequestFormParamsRequestedSchema::new(properties, required, None)
        }
    }
}
