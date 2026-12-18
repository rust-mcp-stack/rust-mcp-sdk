# rust-mcp-macros

`rust-mcp-macros` provides procedural macros for the [rust-mcp-sdk](https://github.com/rust-mcp-stack/rust-mcp-sdk) ecosystem. These macros simplify the generation of `tools` and `elicitation` schemas compatible with the latest MCP protocol specifications.

> 📚 Part of the [rust-mcp-sdk](https://github.com/rust-mcp-stack/rust-mcp-sdk) ecosystem — see the [full documentation, guides & tutorials](https://rust-mcp-stack.github.io/rust-mcp-sdk/).


The available macros are:

[mcp_tool](#mcp_tool-macro): Generates a [rust_mcp_schema::Tool](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Tool.html) instance from a struct.
[mcp_elicit](#mcp_elicit): Generates elicitation logic for gathering user input based on a struct's schema, supporting [Form](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ElicitRequestFormParams.html) and [URL](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ElicitRequestUrlParams.html) modes.
[mcp_resource](#mcp_resource-macro): Generates a [rust_mcp_schema::Resource](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Resource.html) instance from compile-time metadata.
[mcp_resource_template](#mcp_resource_template-macro): Generates a [rust_mcp_schema::ResourceTemplate](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ResourceTemplate.html) instance for parameterized resources.
[mcp_prompt](#mcp_prompt-macro): Generates a [rust_mcp_schema::Prompt](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Prompt.html) instance plus prompt rendering logic from a struct.
[derive(JsonSchema)]: Derives a JSON Schema representation for structs and enums, used by the other macros for schema generation.

These macros rely on [rust_mcp_schema](https://crates.io/crates/rust-mcp-schema) and serde_json for schema handling.

Add to your `Cargo.toml`:

<!-- x-release-please-start-version -->

```toml
[dependencies]
# usually consumed through rust-mcp-sdk's `macros` feature:
rust-mcp-sdk = { version = "2.0.0", features = ["macros"] }
# or directly:
rust-mcp-macros = "2.0.0"
```

<!-- x-release-please-end -->


## ➡️ mcp_tool Macro
A procedural macro to generate a [rust_mcp_schema::Tool](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Tool.html) instance from a struct. The struct must derive **JsonSchema**.


### Generated methods:

- `tool_name()`: Returns the tool's name.
- `tool()`: Returns a [rust_mcp_schema::Tool](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Tool.html) with name, description, input schema, and optional metadata/annotations.
- `request_params()`: Returns a [CallToolRequestParams](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.CallToolRequestParams.html) pre-initialized with the tool's name, ready for building a tool call via the builder pattern.


### Attributes

- `name`: Required, non-empty string for the tool's name.
- `description`: Required, a full and detailed description of the tool’s functionality.
- `title`: Optional human readable title for the tools.
- `meta` - An optional JSON string that provides additional metadata for the tool.
- `icons`: Optional array of icons with src (required), mime_type, sizes (array of strings), theme ("light" or "dark").
- `destructive_hint` – Optional boolean, indicates whether the tool may make destructive changes to its environment.
- `idempotent_hint` – Optional boolean, indicates whether repeated calls with the same input have the same effect.
- `open_world_hint` – Optional boolean, indicates whether the tool can interact with external or unknown entities.
- `read_only_hint` – Optional boolean, indicates whether the tool makes no modifications to its environment.

> **Note:** The `execution` attribute from v1.x is gone in 2.0 — MCP 2026-07-28 has no task system.


### Usage Example

```rust
use rust_mcp_macros::{mcp_tool, JsonSchema};
use rust_mcp_schema::Tool;
#[mcp_tool(
    name = "write_file",
    title = "Write File Tool",
    description = "Create or overwrite a file with content.",
    destructive_hint = false,
    idempotent_hint = false,
    open_world_hint = false,
    read_only_hint = false,
    icons = [
        (src = "https:/mywebsite.com/write.png", mime_type = "image/png", sizes = ["128x128"], theme = "light"),
        (src = "https:/mywebsite.com/write_dark.svg", mime_type = "image/svg+xml", sizes = ["64x64","128x128"], theme = "dark")
    ],
    meta = r#"{"key": "value"}"#
)]
#[derive(JsonSchema)]
pub struct WriteFileTool {
    /// The target file's path.
    pub path: String,
    /// The string content to be written to the file
    pub content: String,
}

WriteFileTool::request_params().with_arguments(
    json!({"path":"./test.txt","content":"hello tool"})
        .as_object()
        .unwrap()
        .clone(),
)

// send a call_tool request (auto-retries on MRTR input requests):
let result = client.request_tool_call(WriteFileTool::request_params().with_arguments(
    json!({"path":"./test.txt","content":"hello tool"}).as_object().unwrap().clone(),
)).await?;

// Handle ListToolsRequest, return list of available tools as ListToolsResult
async fn handle_list_tools_request(
    &self,
    request: Option<PaginatedRequestParams>,
    context: &RequestContext,
    runtime: Arc<dyn McpServer>,
) -> std::result::Result<ListToolsResult, RpcError> {
    Ok(ListToolsResult {
        meta: None,
        next_cursor: None,
        tools: vec![WriteFileTool::tool()],
        cache_scope: ListToolsResultCacheScope::Private,
        result_type: "complete".to_string(),
        ttl_ms: 0,
    })
}

```


## ➡️ mcp_elicit Macro

The `mcp_elicit` macro generates implementations for eliciting user input based on the struct's schema. The struct must derive **JsonSchema**. It supports two modes: **form** (default) for schema-based forms and **url** for redirecting the user to an external URL to collect input.

In MCP 2026-07-28 there is no standalone server→client elicitation RPC: the server embeds the generated params in an MRTR `InputRequiredResult` and the client retries the original request with the collected answers (see the usage examples below).


### Generated methods:

- `message()`: Returns the elicitation message.
- `elicit_mode()`: Returns the declared mode (`"form"` or `"url"`).
- `requested_schema()`: *(form mode)* Returns the generated `ElicitRequestFormParamsRequestedSchema`.
- `url()`: *(url mode)* Returns the declared redirect URL.
- `elicit_form_params()`: *(form mode)* Returns [ElicitRequestFormParams](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ElicitRequestFormParams.html).
- `elicit_url_params(elicitation_id)`: *(url mode)* Returns [ElicitRequestUrlParams](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ElicitRequestUrlParams.html).
- `elicit_request_params()` / `elicit_request_params(elicitation_id)`: Returns [ElicitRequestParams](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.ElicitRequestParams.html) (Form or Url variant based on mode; the url mode takes an `elicitation_id`).
- `from_elicit_result_content(content)`: Parses user input back into the struct.


### Attributes

- `message` : Optional string (or concat!(...)), defaults to empty.
- `mode`: Optional, elicitation mode (`form`|`url`), defaults to form.
- `url` = "https://example.com/form": Required if mode = url.

### Supported Field Types

- `String`: Maps to [ElicitResultContentPrimitive::String](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.ElicitResultContentPrimitive.html).
- `bool`: Maps to [ElicitResultContentPrimitive::Boolean](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.ElicitResultContentPrimitive.html).
- `i32`: Maps to [ElicitResultContentPrimitive::Integer](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.ElicitResultContentPrimitive.html) (with bounds checking).
- `i64`: Maps to [ElicitResultContentPrimitive::Integer](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.ElicitResultContentPrimitive.html).
- `Vec<String>`: Maps to [ElicitResultContent::StringArray](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.ElicitResultContent.html).
- `Option<T>`: Supported for any of the above types, mapping to `None` if the field is missing.


### Usage Example (Form Mode)

```rust
    #[mcp_elicit(message = "Please enter your info", mode = form)]
    #[derive(JsonSchema)]
    pub struct UserInfo {
        #[json_schema(title = "Name", min_length = 5, max_length = 100)]
        pub name: String,
        #[json_schema(title = "Email", format = "email")]
        pub email: Option<String>,
        #[json_schema(title = "Age", minimum = 15, maximum = 125)]
        pub age: i32,
        #[json_schema(title = "Tags")]
        pub tags: Vec<String>,
    }

    // In a server handler, ask the client for input mid-request (MRTR):
    return Ok(ServerResult::InputRequiredResult(InputRequiredResult {
        input_requests: Some(InputRequests(BTreeMap::from([(
            "user_info".to_string(),
            InputRequest::ElicitRequest(ElicitRequest::new(UserInfo::elicit_request_params())),
        )]))),
        meta: None,
        request_state: None,
        result_type: "input_required".to_string(),
    }));

    // On the client side, `client.call_tool(params)` collects the answers and
    // retries the request automatically. The server then reads the response from
    // the retried request's input_responses and converts it into a UserInfo instance:
    let user_info = UserInfo::from_elicit_result_content(result.content)?;

    println!("name: {}", user_info.name);
    println!("age: {}", user_info.age);
    println!("email: {}", user_info.email.clone().unwrap_or("not provider".into()));
    println!("tags: {}", user_info.tags.join(","));    

```


### Usage Example (URL Mode)

```rust
#[mcp_elicit(message = "Complete the form", mode = url, url = "https://example.com/form")]
    #[derive(JsonSchema)]
    pub struct UserInfo {
        #[json_schema(title = "Name", min_length = 5, max_length = 100)]
        pub name: String,
        #[json_schema(title = "Email", format = "email")]
        pub email: Option<String>,
        #[json_schema(title = "Age", minimum = 15, maximum = 125)]
        pub age: i32,
        #[json_schema(title = "Tags")]
        pub tags: Vec<String>,
    }

    let elicit_url = UserInfo::elicit_url_params("elicit_10".into());

    // Embed it in an MRTR InputRequiredResult the same way as in form mode:
    // InputRequest::ElicitRequest(ElicitRequest::new(UserInfo::elicit_request_params("elicit_10".into())))

    // Convert the client's response content into a UserInfo instance
    let user_info = UserInfo::from_elicit_result_content(result.content)?; 
    
    println!("name: {}", user_info.name);
    println!("age: {}", user_info.age);
    println!("email: {}", user_info.email.unwrap_or_default());
    println!("tags: {}", user_info.tags.join(","));     
```


## ➡️ mcp_resource Macro

A procedural macro attribute that generates utility methods for declaring static resources. It produces a fully populated [rust_mcp_schema::Resource](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Resource.html) instance from compile-time metadata.
Useful for declaring files, images, documents, or any other static asset that your MCP server wants to expose (e.g., in ListResources responses).

Generated methods

- `resource_name()` → &'static str: Returns the resource name.
- `resource_uri()` → &'static str: Returns the resource URI.
- `resource_mime_type()` → Option<&'static str>: Returns the resource MIME type, if set.
- `resource()` → [rust_mcp_schema::Resource](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Resource.html) Constructs and returns the complete Resource struct.

Generated associated constant

- `RESOURCE_URI` → &'static str: The resource URI as an associated constant, usable in `match` patterns.

### Attributes

- `name` : Unique identifier for the resource. Must be non-empty.
- `description` : Human-readable description of what the resource is.
- `title` : Display title
- `meta` : Arbitrary metadata. Must be a valid JSON object string.
- `mime_type` : MIME type of the resource (e.g., "image/png").
- `size` : Size in bytes.
- `uri` : Publicly accessible URI for the resource.
- `audience` : Intended audiences roles (e.g., ["user", "assistant"]). Resource will use them in the resource annotation and [rust_mcp_schema::Role](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.Role.html).
- `icons` :  icons (same format as mcp_tool icons ^^).


### Usage Example


```rs
use rust_mcp_macros::mcp_resource;

#[mcp_resource(
    name = "company-logo",
    description = "Official high-resolution company logo",
    title = "Company Logo",
    mime_type = "image/png",
    size = 1024,
    uri = "https://example.com/assets/logo.png",
    audience = ["user", "assistant"],
    meta = r#"{"license": "proprietary", "author": "Design Team"}"#,
    icons = [
        ( src = "logo-192.png", sizes = ["192x192"], mime_type = "image/png" ),
        ( src = "logo-512.png", sizes = ["512x512"], mime_type = "image/png" )
    ]
)]
pub struct CompanyLogo{};

// In your server handler:
async fn handle_list_resources_request(
    &self,
    _request: Option<PaginatedRequestParams>,
    _context: &RequestContext,
    _runtime: Arc<dyn McpServer>,
) -> Result<ListResourcesResult, RpcError> {
    Ok(ListResourcesResult {
        meta: None,
        next_cursor: None,
        resources: vec![CompanyLogo::resource()],
        cache_scope: ListResourcesResultCacheScope::Private,
        result_type: "complete".to_string(),
        ttl_ms: 0,
    })
}

// Usage elsewhere:
assert_eq!(CompanyLogo::resource_name(), "company-logo");
assert_eq!(CompanyLogo::resource_uri(), "https://example.com/assets/logo.png");

let res = CompanyLogo::resource();
assert_eq!(res.mime_type.unwrap(), "image/png");
assert_eq!(res.size.unwrap(), 1024);
assert!(res.icons.len() == 2);

// The URI is also available as a constant for use in match patterns:
match uri {
    CompanyLogo::RESOURCE_URI => { /* handle the logo */ }
    _ => {}
}
```
👉 Please see [examples/common/resources.rs](https://github.com/rust-mcp-stack/rust-mcp-sdk/blob/main/crates/rust-mcp-sdk/examples/common/resources.rs) and [examples/common/example_server_handler.rs](https://github.com/rust-mcp-stack/rust-mcp-sdk/blob/main/crates/rust-mcp-sdk/examples/common/example_server_handler.rs) for a working example with text and image resources.


## ➡️ mcp_resource_template Macro

A procedural macro attribute that generates utility methods for declaring template description for parameterized resources available on the server. It produces a fully populated [rust_mcp_schema::ResourceTemplate](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ResourceTemplate.html) instance from compile-time metadata.
Resource templates allow servers to expose parameterized resources

Generated methods

- `resource_template_name()` → &'static str: Returns the resource template name.
- `resource_template_uri()` → &'static str: Returns the resource template URI .
- `resource_template_mime_type()` → Option<&'static str>: Returns the resource template MIME type, if set.
- `resource_template()` → [rust_mcp_schema::ResourceTemplate](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.ResourceTemplate.html) Constructs and returns the complete ResourceTemplate struct.

Generated associated constant

- `RESOURCE_URI_TEMPLATE` → &'static str: The resource template URI as an associated constant, usable in `match` patterns.

### Attributes

- `name` : Unique identifier for the resource. Must be non-empty.
- `description` : Human-readable description of what the resource is.
- `title` : Display title
- `meta` : Arbitrary metadata. Must be a valid JSON object string.
- `mime_type` : MIME type of the resource (e.g., "image/png").
- `uri_template` : Publicly accessible URI for the resource.
- `audience` : Intended audiences roles (e.g., ["user", "assistant"]). Resource will use them in the resource annotation and [rust_mcp_schema::Role](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/enum.Role.html).
- `icons` :  icons (same format as mcp_tool icons ^^).


👉 Please see [examples/common/resources.rs](https://github.com/rust-mcp-stack/rust-mcp-sdk/blob/main/crates/rust-mcp-sdk/examples/common/resources.rs) and [examples/common/example_server_handler.rs](https://github.com/rust-mcp-stack/rust-mcp-sdk/blob/main/crates/rust-mcp-sdk/examples/common/example_server_handler.rs) for a working example showing Pokémon sprites exposed as a dynamic resource.

## ➡️ mcp_prompt Macro

A procedural macro attribute that generates utility methods for declaring a reusable, parameterized prompt. It produces a fully populated [rust_mcp_schema::Prompt](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Prompt.html) instance plus the typed parsing and message-rendering logic used by `prompts/get`.

Generated methods

- `PROMPT_NAME` → `&'static str`: The prompt name as a const, usable in `match` patterns.
- `prompt_name()` → `&'static str`: Returns the prompt name.
- `prompt_title()` → `Option<&'static str>`: Returns the declared title, if any.
- `prompt_description()` → `Option<&'static str>`: Returns the declared description, if any.
- `prompt_meta()` → `Option<&'static str>`: Returns the raw declared meta JSON string, if any.
- `prompt_arguments()` → `Vec<PromptArgument>`: Returns the prompt arguments derived from the struct fields.
- `prompt()` → [rust_mcp_schema::Prompt](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.Prompt.html): Constructs and returns the complete Prompt struct.
- `request_params()` → [rust_mcp_schema::GetPromptRequestParams](https://docs.rs/rust-mcp-schema/latest/rust_mcp_schema/struct.GetPromptRequestParams.html): Returns request params pre-initialized with the prompt name.
- `from_arguments(Option<&BTreeMap<String, String>>)` → `Result<Self, RpcError>`: Parses and validates the raw arguments map into this typed prompt.
- `render(&self)` → `GetPromptResult`: Renders this instance into the result. Only generated when `messages` is provided.

> The `prompts/get` handler is intentionally **not** generated. Prompts that produce non-template content (images, embedded resources, dynamically-computed messages) can't be expressed as static templates. For template prompts, dispatch on `PROMPT_NAME` in a `match` and call `from_arguments(...)?.render()`.

### Attributes

- `name` : Unique identifier for the prompt. Must be non-empty.
- `description` : Human-readable description of what the prompt provides.
- `title` : Display title.
- `meta` : Arbitrary metadata. Must be a valid JSON object string.
- `icons` : Icons (same format as mcp_tool icons ^^).
- `messages` : Optional. One or more message templates, written as `(role = "user"|"assistant", content = "…")`. The `content` may reference arguments with `{arg}` placeholders. When omitted, the prompt is declaration-only and no `render` method is generated.

### Field attributes

Each struct field becomes a prompt argument. A field's Rust type encodes whether it is required: `String` is required, `Option<String>` is optional, and `String` with a `default` is optional-with-fallback. Fields may carry `#[prompt_argument(...)]`:

- `title` : Display title for the argument.
- `description` : Human-readable description of the argument.
- `default` : Fallback value used when the argument is not supplied (only on `String` fields).

### Example

```rust
use rust_mcp_macros::mcp_prompt;

#[mcp_prompt(
    name = "friendly-greeting",
    title = "Friendly Greeting",
    description = "Generate a warm, personalized greeting",
    messages = [
        (role = "user",
         content = "Write a short, warm greeting for {name}. Mention one thing that makes them awesome."),
    ]
)]
struct FriendlyGreeting {
    #[prompt_argument(description = "Who to greet", default = "friend")]
    name: String,
}

let prompt = FriendlyGreeting::prompt();
assert_eq!(prompt.name, "friendly-greeting");
assert_eq!(FriendlyGreeting::prompt_arguments().len(), 1);

// Dispatch in your handler and render from the parsed arguments.
let params = rust_mcp_schema::GetPromptRequestParams {
    name: "friendly-greeting".into(),
    arguments: None,
    meta: rust_mcp_schema::RequestMetaObject::default(),
    input_responses: None,
    request_state: None,
};
let result = FriendlyGreeting::from_arguments(params.arguments.as_ref())?.render();
assert_eq!(result.messages.len(), 1);
# Ok::<(), rust_mcp_schema::RpcError>(())
```

---

<img align="top" src="assets/rust-mcp-stack-icon.png" width="24" style="border-radius:0.2rem;"> Check out [rust-mcp-sdk](https://github.com/rust-mcp-stack/rust-mcp-sdk), a high-performance, asynchronous toolkit for building MCP servers and clients. Focus on your app's logic while [rust-mcp-sdk](https://github.com/rust-mcp-stack/rust-mcp-sdk) takes care of the rest!

---
