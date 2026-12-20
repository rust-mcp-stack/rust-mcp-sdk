//! In-memory task store (non-persistent).

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use tokio::sync::RwLock;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TaskStatus {
    Open,
    InProgress,
    Done,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Task {
    pub id: String,
    pub title: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    pub status: TaskStatus,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub assignee: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StoreError {
    BlankTitle,
    NotFound(String),
}

impl std::fmt::Display for StoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StoreError::BlankTitle => write!(f, "Task title must not be empty."),
            StoreError::NotFound(id) => write!(f, "Task '{id}' was not found."),
        }
    }
}

/// Thread-safe task store shared by HTTP routes and MCP handlers.
pub struct TaskStore {
    next_id: AtomicU64,
    tasks: RwLock<BTreeMap<String, Task>>,
}

impl Default for TaskStore {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskStore {
    pub fn new() -> Self {
        Self {
            next_id: AtomicU64::new(1),
            tasks: RwLock::new(BTreeMap::new()),
        }
    }

    pub async fn seeded() -> Self {
        let store = Self::new();
        let _ = store
            .create(
                "Review MCP 2026-07-28 headers",
                Some("Verify Mcp-Method and Mcp-Name headers on POST /mcp."),
                Some("alice"),
            )
            .await;
        store
    }

    pub async fn create(
        &self,
        title: &str,
        description: Option<&str>,
        assignee: Option<&str>,
    ) -> Result<Task, StoreError> {
        let title = title.trim();
        if title.is_empty() {
            return Err(StoreError::BlankTitle);
        }

        let id = format!("task-{}", self.next_id.fetch_add(1, Ordering::Relaxed));
        let task = Task {
            id: id.clone(),
            title: title.to_string(),
            description: description
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
            status: TaskStatus::Open,
            assignee: assignee
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string),
        };

        self.tasks.write().await.insert(id, task.clone());
        Ok(task)
    }

    pub async fn get(&self, id: &str) -> Option<Task> {
        self.tasks.read().await.get(id).cloned()
    }

    pub async fn list(&self) -> Vec<Task> {
        self.tasks.read().await.values().cloned().collect()
    }

    pub async fn update_status(&self, id: &str, status: TaskStatus) -> Result<Task, StoreError> {
        let mut tasks = self.tasks.write().await;
        let task = tasks
            .get_mut(id)
            .ok_or_else(|| StoreError::NotFound(id.to_string()))?;
        task.status = status;
        Ok(task.clone())
    }

    pub async fn search(&self, query: Option<&str>, status: Option<TaskStatus>) -> Vec<Task> {
        let needle = query
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_lowercase);

        self.tasks
            .read()
            .await
            .values()
            .filter(|task| {
                if let Some(expected) = status {
                    if task.status != expected {
                        return false;
                    }
                }
                if let Some(ref needle) = needle {
                    let in_title = task.title.to_lowercase().contains(needle);
                    let in_desc = task
                        .description
                        .as_deref()
                        .is_some_and(|d| d.to_lowercase().contains(needle));
                    return in_title || in_desc;
                }
                true
            })
            .cloned()
            .collect()
    }
}
