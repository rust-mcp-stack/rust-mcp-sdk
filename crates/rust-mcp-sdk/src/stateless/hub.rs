use super::stream::{push_event, StreamState};
use crate::mcp_traits::notification_matches_filter;
use crate::schema::{
    schema_utils::{FromMessage, MessageFromServer, ServerMessage},
    CustomNotification, NotificationFromServer, NotificationMetaObject, RequestId,
    SubscriptionFilter,
};
use std::sync::{Arc, Mutex};

struct Listener {
    subscription_id: RequestId,
    filter: SubscriptionFilter,
    stream: Arc<Mutex<StreamState>>,
}

/// Isolate-local registry of active `subscriptions/listen` streams.
///
/// Streams live only inside one Worker isolate; use Durable Objects or an
/// external broker for cross-isolate notification delivery.
#[derive(Default)]
pub struct SubscriptionHub {
    listeners: Mutex<Vec<Listener>>,
}

impl SubscriptionHub {
    /// Creates an empty subscription hub.
    pub fn new() -> Self {
        Self::default()
    }

    /// Returns the number of active subscriptions.
    pub fn listener_count(&self) -> usize {
        self.listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .len()
    }

    pub(crate) fn subscribe(
        &self,
        subscription_id: RequestId,
        filter: SubscriptionFilter,
        stream: Arc<Mutex<StreamState>>,
    ) {
        let mut listeners = self
            .listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        listeners.retain(|listener| !Arc::ptr_eq(&listener.stream, &stream));
        listeners.push(Listener {
            subscription_id,
            filter,
            stream,
        });
    }

    pub(crate) fn unsubscribe(&self, stream: &Arc<Mutex<StreamState>>) {
        let mut listeners = self
            .listeners
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        listeners.retain(|listener| !Arc::ptr_eq(&listener.stream, stream));
    }

    pub(crate) fn publish(&self, notification: NotificationFromServer) {
        let targets: Vec<(RequestId, Arc<Mutex<StreamState>>)> = {
            let listeners = self
                .listeners
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner());
            listeners
                .iter()
                .filter(|listener| notification_matches_filter(&listener.filter, &notification))
                .map(|listener| {
                    (
                        listener.subscription_id.clone(),
                        Arc::clone(&listener.stream),
                    )
                })
                .collect()
        };

        for (subscription_id, stream) in targets {
            let notification = with_subscription_id(notification.clone(), &subscription_id);
            let Ok(bytes) = serialize_notification(notification) else {
                continue;
            };
            push_event(&stream, &bytes);
        }
    }
}

fn serialize_notification(
    notification: NotificationFromServer,
) -> Result<Vec<u8>, crate::schema::RpcError> {
    let message = ServerMessage::from_message(
        MessageFromServer::NotificationFromServer(notification),
        None,
    )?;
    serde_json::to_vec(&message).map_err(|error| {
        crate::schema::RpcError::internal_error().with_message(format!(
            "failed to serialize subscription notification: {error}"
        ))
    })
}

fn with_subscription_id(
    notification: NotificationFromServer,
    subscription_id: &RequestId,
) -> NotificationFromServer {
    let set_meta = |meta: &mut Option<NotificationMetaObject>| {
        meta.get_or_insert_with(NotificationMetaObject::default)
            .io_modelcontextprotocol_subscription_id = Some(subscription_id.clone());
    };
    match notification {
        NotificationFromServer::ResourceUpdatedNotification(mut params) => {
            set_meta(&mut params.meta);
            NotificationFromServer::ResourceUpdatedNotification(params)
        }
        NotificationFromServer::ResourceListChangedNotification(params) => {
            let mut params = params.unwrap_or_default();
            set_meta(&mut params.meta);
            NotificationFromServer::ResourceListChangedNotification(Some(params))
        }
        NotificationFromServer::PromptListChangedNotification(params) => {
            let mut params = params.unwrap_or_default();
            set_meta(&mut params.meta);
            NotificationFromServer::PromptListChangedNotification(Some(params))
        }
        NotificationFromServer::ToolListChangedNotification(params) => {
            let mut params = params.unwrap_or_default();
            set_meta(&mut params.meta);
            NotificationFromServer::ToolListChangedNotification(Some(params))
        }
        NotificationFromServer::SubscriptionsAcknowledgedNotification(mut params) => {
            set_meta(&mut params.meta);
            NotificationFromServer::SubscriptionsAcknowledgedNotification(params)
        }
        NotificationFromServer::CustomNotification(mut custom) => {
            let subscription_id =
                serde_json::to_value(subscription_id).unwrap_or(serde_json::Value::Null);
            let params = custom.params.get_or_insert_with(Default::default);
            let meta = params
                .entry("_meta".to_string())
                .or_insert_with(|| serde_json::json!({}));
            if let Some(meta) = meta.as_object_mut() {
                meta.insert(
                    "io.modelcontextprotocol/subscriptionId".to_string(),
                    subscription_id,
                );
            }
            NotificationFromServer::CustomNotification(CustomNotification {
                method: custom.method,
                params: custom.params,
            })
        }
        other => other,
    }
}
