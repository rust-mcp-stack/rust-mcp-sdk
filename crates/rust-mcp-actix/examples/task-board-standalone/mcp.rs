//! Framework-independent MCP tools, resources, prompts, and ServerHandler.

use crate::store::{Task, TaskStatus, TaskStore};
use async_trait::async_trait;
use rust_mcp_sdk::{
    macros::{mcp_prompt, mcp_resource, mcp_resource_template, mcp_tool, JsonSchema},
    mcp_server::ServerHandler,
    schema::{
        schema_utils::CallToolError, CallToolRequestParams, CallToolResult, ContentBlock,
        GetPromptRequestParams, GetPromptResult, Implementation, ListPromptsResult,
        ListPromptsResultCacheScope, ListResourceTemplatesResult,
        ListResourceTemplatesResultCacheScope, ListResourcesResult, ListResourcesResultCacheScope,
        ListToolsResult, ListToolsResultCacheScope, PaginatedRequestParams, PromptMessage,
        ReadResourceRequestParams, ReadResourceResult, ReadResourceResultCacheScope, Role,
        RpcError, ServerCapabilities, ServerCapabilitiesPrompts, ServerCapabilitiesResources,
        ServerCapabilitiesTools, ServerResult, TextContent, TextResourceContents,
    },
    tool_box, McpServer, RequestContext, ServerDetails,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatusArg {
    Open,
    InProgress,
    Done,
}

impl From<TaskStatusArg> for TaskStatus {
    fn from(value: TaskStatusArg) -> Self {
        match value {
            TaskStatusArg::Open => TaskStatus::Open,
            TaskStatusArg::InProgress => TaskStatus::InProgress,
            TaskStatusArg::Done => TaskStatus::Done,
        }
    }
}

#[mcp_tool(
    name = "create_task",
    description = "Create a new task on the in-memory task board."
)]
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct CreateTaskTool {
    /// Short, non-empty task title.
    pub title: String,
    /// Optional task details.
    pub description: Option<String>,
    /// Optional assignee handle.
    pub assignee: Option<String>,
}

#[mcp_tool(
    name = "update_task_status",
    description = "Update the status of an existing task by ID."
)]
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct UpdateTaskStatusTool {
    /// Task identifier (for example `task-1`).
    pub id: String,
    /// New status: `open`, `in_progress`, or `done`.
    pub status: TaskStatusArg,
}

#[mcp_tool(
    name = "search_tasks",
    description = "Search tasks by optional keyword and/or status filter."
)]
#[derive(Debug, Serialize, Deserialize, JsonSchema)]
pub struct SearchTasksTool {
    /// Case-insensitive substring matched against title and description.
    pub query: Option<String>,
    /// Optional status filter: `open`, `in_progress`, or `done`.
    pub status: Option<TaskStatusArg>,
}

tool_box!(
    TaskBoardTools,
    [CreateTaskTool, UpdateTaskStatusTool, SearchTasksTool]
);

#[mcp_resource(
    name = "taskboard-guide",
    title = "Task Board Guide",
    description = "Usage guide for the team task-board MCP server.",
    mime_type = "text/markdown",
    uri = "taskboard://guide"
)]
pub struct GuideResource;

#[mcp_resource_template(
    name = "task",
    title = "Task Detail",
    description = "Read a single task as JSON by its ID.",
    mime_type = "application/json",
    uri_template = "taskboard://tasks/{id}"
)]
pub struct TaskResourceTemplate;

#[mcp_prompt(
    name = "triage_open_tasks",
    description = "Review open and in-progress tasks and propose priorities and next steps."
)]
#[derive(Debug, Serialize, Deserialize)]
pub struct TriageOpenTasksPrompt {
    #[prompt_argument(description = "Optional triage focus (for example an assignee or area)")]
    pub focus: Option<String>,
}

fn json_tool_result<T: Serialize>(value: &T) -> Result<CallToolResult, CallToolError> {
    let json = serde_json::to_value(value).map_err(CallToolError::new)?;
    let text = serde_json::to_string_pretty(&json).map_err(CallToolError::new)?;

    Ok(CallToolResult {
        content: vec![ContentBlock::from(TextContent::new(text, None, None))],
        structured_content: Some(json),
        is_error: None,
        meta: None,
        result_type: "complete".to_string(),
    })
}

fn list_tool_result(tasks: &[Task]) -> Result<CallToolResult, CallToolError> {
    let payload = serde_json::json!({ "tasks": tasks });
    json_tool_result(&payload)
}

pub fn server_details() -> ServerDetails {
    ServerDetails {
        server_info: Implementation {
            name: "task-board-actix-standalone".into(),
            version: env!("CARGO_PKG_VERSION").into(),
            title: Some("Team Task Board MCP Server (Actix Standalone)".into()),
            description: Some(
                "Standalone Actix Web MCP 2026-07-28 server with tools, resources, and prompts."
                    .into(),
            ),
            icons: vec![],
            website_url: Some("https://github.com/rust-mcp-stack/rust-mcp-sdk".into()),
        },
        capabilities: ServerCapabilities {
            tools: Some(ServerCapabilitiesTools { list_changed: None }),
            resources: Some(ServerCapabilitiesResources {
                list_changed: None,
                subscribe: None,
            }),
            prompts: Some(ServerCapabilitiesPrompts { list_changed: None }),
            ..Default::default()
        },
        meta: None,
        instructions: Some(
            "Use create_task, update_task_status, and search_tasks to manage the in-memory board. \
             Read taskboard://guide for usage details or taskboard://tasks/{id} for a single task."
                .into(),
        ),
    }
}

pub struct TaskBoardHandler {
    store: Arc<TaskStore>,
}

impl TaskBoardHandler {
    pub fn new(store: Arc<TaskStore>) -> Self {
        Self { store }
    }
}

#[async_trait]
impl ServerHandler for TaskBoardHandler {
    async fn handle_list_tools_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListToolsResult, RpcError> {
        Ok(ListToolsResult {
            tools: TaskBoardTools::tools(),
            meta: None,
            next_cursor: None,
            cache_scope: ListToolsResultCacheScope::Private,
            result_type: "complete".to_string(),
            ttl_ms: 0,
        })
    }

    async fn handle_call_tool_request(
        &self,
        params: CallToolRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, CallToolError> {
        let tool = TaskBoardTools::try_from(params).map_err(CallToolError::new)?;

        let result = match tool {
            TaskBoardTools::CreateTaskTool(args) => {
                let task = self
                    .store
                    .create(
                        &args.title,
                        args.description.as_deref(),
                        args.assignee.as_deref(),
                    )
                    .await
                    .map_err(|e| CallToolError::from_message(e.to_string()))?;
                json_tool_result(&task)?
            }
            TaskBoardTools::UpdateTaskStatusTool(args) => {
                let task = self
                    .store
                    .update_status(&args.id, args.status.into())
                    .await
                    .map_err(|e| CallToolError::from_message(e.to_string()))?;
                json_tool_result(&task)?
            }
            TaskBoardTools::SearchTasksTool(args) => {
                let tasks = self
                    .store
                    .search(args.query.as_deref(), args.status.map(Into::into))
                    .await;
                list_tool_result(&tasks)?
            }
        };

        Ok(result.into())
    }

    async fn handle_list_resources_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListResourcesResult, RpcError> {
        Ok(ListResourcesResult {
            resources: vec![GuideResource::resource()],
            meta: None,
            next_cursor: None,
            cache_scope: ListResourcesResultCacheScope::Public,
            result_type: "complete".to_string(),
            ttl_ms: 0,
        })
    }

    async fn handle_list_resource_templates_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListResourceTemplatesResult, RpcError> {
        Ok(ListResourceTemplatesResult {
            resource_templates: vec![TaskResourceTemplate::resource_template()],
            meta: None,
            next_cursor: None,
            cache_scope: ListResourceTemplatesResultCacheScope::Public,
            result_type: "complete".to_string(),
            ttl_ms: 0,
        })
    }

    async fn handle_read_resource_request(
        &self,
        params: ReadResourceRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, RpcError> {
        if params.uri == GuideResource::resource_uri() {
            let guide = "# Team Task Board Guide\n\
                         \n\
                         - `create_task`: add a task (title required)\n\
                         - `update_task_status`: set status to `open`, `in_progress`, or `done`\n\
                         - `search_tasks`: filter by keyword or status\n\
                         - `taskboard://tasks/{id}`: read a single task as JSON\n\
                         - `triage_open_tasks`: prompt for prioritizing active tasks\n";
            return Ok(ReadResourceResult {
                contents: vec![TextResourceContents {
                    uri: params.uri,
                    mime_type: Some("text/markdown".into()),
                    text: guide.into(),
                    meta: None,
                }
                .into()],
                cache_scope: ReadResourceResultCacheScope::Public,
                result_type: "complete".to_string(),
                ttl_ms: 0,
                meta: None,
            }
            .into());
        }

        if let Some(id) = params.uri.strip_prefix("taskboard://tasks/") {
            let task = self.store.get(id).await.ok_or_else(|| {
                RpcError::invalid_params().with_message(format!("Task '{id}' not found."))
            })?;
            let text = serde_json::to_string_pretty(&task)
                .map_err(|err| RpcError::internal_error().with_message(err.to_string()))?;
            return Ok(ReadResourceResult {
                contents: vec![TextResourceContents {
                    uri: params.uri,
                    mime_type: Some("application/json".into()),
                    text,
                    meta: None,
                }
                .into()],
                cache_scope: ReadResourceResultCacheScope::Private,
                result_type: "complete".to_string(),
                ttl_ms: 0,
                meta: None,
            }
            .into());
        }

        Err(RpcError::invalid_params()
            .with_message(format!("Unknown resource URI '{}'.", params.uri)))
    }

    async fn handle_list_prompts_request(
        &self,
        _params: Option<PaginatedRequestParams>,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ListPromptsResult, RpcError> {
        Ok(ListPromptsResult {
            prompts: vec![TriageOpenTasksPrompt::prompt()],
            meta: None,
            next_cursor: None,
            cache_scope: ListPromptsResultCacheScope::Private,
            result_type: "complete".to_string(),
            ttl_ms: 0,
        })
    }

    async fn handle_get_prompt_request(
        &self,
        params: GetPromptRequestParams,
        _context: &RequestContext,
        _runtime: Arc<dyn McpServer>,
    ) -> Result<ServerResult, RpcError> {
        if params.name != TriageOpenTasksPrompt::prompt_name() {
            return Err(RpcError::invalid_params()
                .with_message(format!("Unknown prompt '{}'.", params.name)));
        }

        let prompt_args = TriageOpenTasksPrompt::from_arguments(params.arguments.as_ref())?;
        let active: Vec<Task> = self
            .store
            .list()
            .await
            .into_iter()
            .filter(|t| t.status != TaskStatus::Done)
            .collect();

        let focus_line = prompt_args
            .focus
            .as_deref()
            .filter(|s| !s.trim().is_empty())
            .map(|f| format!("Focus: {f}\n"))
            .unwrap_or_default();

        let task_lines = if active.is_empty() {
            "- (no open or in-progress tasks)".to_string()
        } else {
            active
                .iter()
                .map(|t| {
                    let assignee = t.assignee.as_deref().unwrap_or("unassigned");
                    format!("- [{}] {} ({:?}, {})", t.id, t.title, t.status, assignee)
                })
                .collect::<Vec<_>>()
                .join("\n")
        };

        let text = format!(
            "Triage the following active tasks and recommend priority order and concrete next steps.\n\
             {focus_line}\n\
             {task_lines}"
        );

        Ok(GetPromptResult {
            description: Some("Triage plan for open and in-progress tasks.".into()),
            messages: vec![PromptMessage {
                role: Role::User,
                content: ContentBlock::from(TextContent::new(text, None, None)),
            }],
            meta: None,
            result_type: "complete".to_string(),
        }
        .into())
    }
}
