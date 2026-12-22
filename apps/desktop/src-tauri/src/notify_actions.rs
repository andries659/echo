//! What the buttons on a message notification do (Android): Reply sends the
//! typed text to that conversation, Mark as read acknowledges the message.
//!
//! The decision of what to do is a plain function (`plan`) so it can be tested
//! without a phone. Doing it goes through the same `ApiClient` calls as the
//! rest of the app, so the server checks permissions as always. A failure is
//! shown as a notification of its own, never swallowed.

#![cfg_attr(desktop, allow(dead_code, unused_imports))]

use crate::commands::{ACTION_MARK_READ, ACTION_REPLY, MESSAGE_ACTIONS};
use crate::state::DesktopState;
use echo_shared::Snowflake;
use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq)]
pub enum Plan {
    Reply { channel: Snowflake, text: String },
    MarkRead { channel: Snowflake, message: Snowflake },
    /// Tapping the notification itself just opens the app; nothing else to do.
    Nothing,
    /// The action can't be carried out; the string says why.
    Refuse(&'static str),
}

fn id_of(extra: &HashMap<String, serde_json::Value>, key: &str) -> Option<Snowflake> {
    extra.get(key)?.as_str()?.parse().ok()
}

pub fn plan(action: &str, input: Option<&str>, extra: &HashMap<String, serde_json::Value>) -> Plan {
    match action {
        ACTION_REPLY => {
            let Some(channel) = id_of(extra, "channel_id") else {
                return Plan::Refuse("That notification doesn't say which conversation it was about.");
            };
            match input.map(str::trim).filter(|t| !t.is_empty()) {
                Some(text) => Plan::Reply { channel, text: text.to_owned() },
                None => Plan::Refuse("There was no text to send."),
            }
        }
        ACTION_MARK_READ => match (id_of(extra, "channel_id"), id_of(extra, "message_id")) {
            (Some(channel), Some(message)) => Plan::MarkRead { channel, message },
            _ => Plan::Refuse("That notification doesn't say which message it was about."),
        },
        _ => Plan::Nothing,
    }
}

#[cfg(mobile)]
pub fn install(app: &tauri::AppHandle) {
    use tauri::Manager;
    use tauri_plugin_notification::{Action, ActionType, NotificationExt};

    let types = vec![ActionType::builder(MESSAGE_ACTIONS)
        .actions(vec![
            Action::builder(ACTION_REPLY, "Reply").input(true).build(),
            Action::builder(ACTION_MARK_READ, "Mark as read").build(),
        ])
        .build()];
    // Without these the notification would have no buttons, so say so loudly.
    if let Err(e) = app.notification().register_action_types(types) {
        tracing::error!(error = %e, "couldn't register the notification buttons");
    }
    let handle = app.clone();
    if let Err(e) = app.notification().on_action(move |performed| {
        let extra = performed.notification().map(|n| n.extra().clone()).unwrap_or_default();
        let plan = plan(performed.action_id(), performed.input_value(), &extra);
        let handle = handle.clone();
        tauri::async_runtime::spawn(async move {
            let state = handle.state::<DesktopState>();
            run(&handle, &state, plan).await;
        });
    }) {
        tracing::error!(error = %e, "couldn't listen for notification buttons");
    }
}

#[cfg(mobile)]
async fn run(app: &tauri::AppHandle, state: &DesktopState, plan: Plan) {
    let result: Result<(), String> = match plan {
        Plan::Nothing => return,
        Plan::Refuse(why) => Err(why.to_owned()),
        Plan::Reply { channel, text } => match echo_shared::validate::message_content(&text) {
            Err(e) => Err(e.to_string()),
            Ok(text) => state
                .auth
                .manager()
                .await
                .send_message(channel, &text, None, None, Vec::new(), None)
                .await
                .map(|_| ())
                .map_err(|e| e.to_string()),
        },
        Plan::MarkRead { channel, message } => {
            state.auth.manager().await.ack(channel, message).await.map_err(|e| e.to_string())
        }
    };
    if let Err(why) = result {
        tracing::warn!(error = %why, "a notification button failed");
        use tauri_plugin_notification::NotificationExt;
        let shown = app
            .notification()
            .builder()
            .title("ECHO couldn't do that")
            .body(why)
            .channel_id(crate::commands::MESSAGE_CHANNEL)
            .show();
        if let Err(e) = shown {
            tracing::error!(error = %e, "couldn't even show the failure");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn extra(pairs: &[(&str, &str)]) -> HashMap<String, serde_json::Value> {
        pairs.iter().map(|(k, v)| ((*k).to_owned(), json!(v))).collect()
    }

    #[test]
    fn reply_goes_to_the_conversation_with_trimmed_text() {
        let p = plan("reply", Some("  on my way \n"), &extra(&[("channel_id", "42")]));
        assert_eq!(p, Plan::Reply { channel: "42".parse().unwrap(), text: "on my way".into() });
    }

    #[test]
    fn empty_reply_is_refused_not_sent() {
        assert!(matches!(plan("reply", Some("   "), &extra(&[("channel_id", "42")])), Plan::Refuse(_)));
        assert!(matches!(plan("reply", None, &extra(&[("channel_id", "42")])), Plan::Refuse(_)));
    }

    #[test]
    fn mark_read_needs_both_ids() {
        let both = extra(&[("channel_id", "42"), ("message_id", "99")]);
        assert_eq!(
            plan("mark_read", None, &both),
            Plan::MarkRead { channel: "42".parse().unwrap(), message: "99".parse().unwrap() }
        );
        assert!(matches!(plan("mark_read", None, &extra(&[("channel_id", "42")])), Plan::Refuse(_)));
    }

    #[test]
    fn unknown_ids_are_refused_and_taps_do_nothing() {
        assert!(matches!(plan("reply", Some("hi"), &extra(&[("channel_id", "nope")])), Plan::Refuse(_)));
        assert!(matches!(plan("reply", Some("hi"), &HashMap::new()), Plan::Refuse(_)));
        assert_eq!(plan("tap", None, &HashMap::new()), Plan::Nothing);
    }

    #[test]
    fn what_android_hands_back_carries_the_extra() {
        // The shape TauriNotificationManager.buildIntent writes, as it reaches Rust.
        let performed: tauri_plugin_notification::ActionPerformed = serde_json::from_value(json!({
            "actionId": "reply",
            "inputValue": "hi",
            "notification": {
                "id": 7, "title": "Ann", "body": "hello", "actionTypeId": "message",
                "extra": { "channel_id": "42", "message_id": "99" }
            }
        }))
        .unwrap();
        let extra = performed.notification().map(|n| n.extra().clone()).unwrap_or_default();
        assert_eq!(
            plan(performed.action_id(), performed.input_value(), &extra),
            Plan::Reply { channel: "42".parse().unwrap(), text: "hi".into() }
        );
    }
}
