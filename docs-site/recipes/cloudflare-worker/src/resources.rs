use rust_mcp_sdk::{
    macros::{mcp_resource, mcp_resource_template},
    schema::{
        CompleteResultCompletion, ReadResourceResult, ReadResourceResultCacheScope, ResultType,
        RpcError, TextResourceContents,
    },
};

const SUPPORTED_LANGUAGES: &[&str] = &["en", "fr", "de", "es"];

#[mcp_resource(
    name = "greeting",
    title = "Server Greeting",
    description = "The canonical greeting text served by the starter",
    mime_type = "text/plain",
    uri = "hello://greeting"
)]
pub(crate) struct GreetingResource {}

impl GreetingResource {
    pub(crate) async fn get_resource() -> Result<ReadResourceResult, RpcError> {
        Ok(ReadResourceResult {
            contents: vec![TextResourceContents {
                text: "Hello from Rust MCP SDK!".to_string(),
                uri: Self::resource_uri().to_string(),
                mime_type: Some("text/plain".to_string()),
                meta: None,
            }
            .into()],
            cache_scope: ReadResourceResultCacheScope::Public,
            result_type: ResultType::COMPLETE.to_string(),
            ttl_ms: 3_600_000,
            meta: None,
        })
    }
}

#[mcp_resource_template(
    name = "greeting-language",
    title = "Localized Greeting",
    description = "The greeting translated into a chosen language",
    mime_type = "text/plain",
    uri_template = "hello://greeting/{language}"
)]
pub(crate) struct LocalizedGreetingResource {}

impl LocalizedGreetingResource {
    pub(crate) fn matches_url(uri: &str) -> bool {
        uri.starts_with("hello://greeting/")
    }

    pub(crate) fn completion(language: &str) -> CompleteResultCompletion {
        let values: Vec<String> = SUPPORTED_LANGUAGES
            .iter()
            .filter(|code| code.starts_with(language))
            .map(|code| (*code).to_string())
            .collect();
        CompleteResultCompletion {
            has_more: Some(false),
            total: (!values.is_empty()).then_some(values.len() as i64),
            values,
        }
    }

    pub(crate) async fn get_resource(uri: &str) -> Result<ReadResourceResult, RpcError> {
        let language = uri.trim_start_matches("hello://greeting/");
        let text = match language {
            "en" => "Hello from Rust MCP SDK!",
            "fr" => "Bonjour depuis Rust MCP SDK !",
            "de" => "Hallo von Rust MCP SDK!",
            "es" => "¡Hola desde Rust MCP SDK!",
            other => {
                return Err(RpcError::invalid_params()
                    .with_message(format!("Unsupported language: {other}")))
            }
        };
        Ok(ReadResourceResult {
            contents: vec![TextResourceContents {
                text: text.to_string(),
                uri: uri.to_string(),
                mime_type: Some("text/plain".to_string()),
                meta: None,
            }
            .into()],
            cache_scope: ReadResourceResultCacheScope::Public,
            result_type: ResultType::COMPLETE.to_string(),
            ttl_ms: 3_600_000,
            meta: None,
        })
    }
}
