//! Friends, profiles, DMs and messages: thin typed wrappers over REST.
//! Results also arrive as gateway events; callers that keep state apply
//! both idempotently.

use crate::session::SessionManager;
use crate::ClientError;
use echo_shared::api::*;
use echo_shared::Snowflake;
use reqwest::Method;

const NO_BODY: Option<&()> = None;

impl SessionManager {
    pub async fn privacy(&self) -> Result<PrivacySettings, ClientError> {
        self.authed_json(Method::GET, "users/@me/privacy", NO_BODY)
            .await
    }

    pub async fn update_privacy(
        &self,
        req: &UpdatePrivacyRequest,
    ) -> Result<PrivacySettings, ClientError> {
        self.authed_json(Method::PATCH, "users/@me/privacy", Some(req))
            .await
    }

    /// Friends and DM partners who aren't offline.
    pub async fn presences(&self) -> Result<Vec<PresenceEntry>, ClientError> {
        self.authed_json(Method::GET, "users/@me/presences", NO_BODY)
            .await
    }

    pub async fn relationships(&self) -> Result<Vec<Relationship>, ClientError> {
        self.authed_json(Method::GET, "relationships", NO_BODY)
            .await
    }

    /// Send a friend request by username (accepts if they already asked you).
    pub async fn friend_request(&self, username: &str) -> Result<Relationship, ClientError> {
        let req = FriendRequest {
            username: username.into(),
        };
        self.authed_json(Method::POST, "relationships", Some(&req))
            .await
    }

    /// Send a request to, or accept one from, this user.
    pub async fn befriend(&self, user_id: Snowflake) -> Result<Relationship, ClientError> {
        self.authed_json(Method::PUT, &format!("relationships/{user_id}"), NO_BODY)
            .await
    }

    /// Remove a friend, cancel/decline a request, or unblock.
    pub async fn relationship_remove(&self, user_id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("relationships/{user_id}"), NO_BODY)
            .await
    }

    pub async fn block(&self, user_id: Snowflake) -> Result<Relationship, ClientError> {
        self.authed_json(
            Method::POST,
            &format!("relationships/{user_id}/block"),
            NO_BODY,
        )
        .await
    }

    pub async fn profile(&self, user_id: Snowflake) -> Result<UserProfile, ClientError> {
        self.authed_json(Method::GET, &format!("users/{user_id}"), NO_BODY)
            .await
    }

    pub async fn dm_channels(&self) -> Result<Vec<DmChannel>, ClientError> {
        self.authed_json(Method::GET, "users/@me/channels", NO_BODY)
            .await
    }

    pub async fn create_group(&self, recipient_ids: Vec<Snowflake>) -> Result<DmChannel, ClientError> {
        let req = CreateGroupRequest { recipient_ids };
        self.authed_json(Method::POST, "users/@me/groups", Some(&req)).await
    }

    pub async fn rename_group(&self, group: Snowflake, name: String) -> Result<DmChannel, ClientError> {
        let req = RenameGroupRequest { name };
        self.authed_json(Method::PATCH, &format!("users/@me/groups/{group}"), Some(&req)).await
    }

    pub async fn add_group_member(&self, group: Snowflake, user: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::PUT, &format!("users/@me/groups/{group}/members/{user}"), NO_BODY).await
    }

    pub async fn remove_group_member(&self, group: Snowflake, user: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("users/@me/groups/{group}/members/{user}"), NO_BODY).await
    }

    pub async fn open_dm(&self, recipient_id: Snowflake) -> Result<DmChannel, ClientError> {
        self.authed_json(
            Method::POST,
            "users/@me/channels",
            Some(&OpenDmRequest { recipient_id }),
        )
        .await
    }

    pub async fn notification_settings(&self) -> Result<NotificationSettings, ClientError> {
        self.authed_json(Method::GET, "users/@me/notifications", NO_BODY).await
    }

    pub async fn update_notification_settings(
        &self,
        req: &UpdateNotificationSettings,
    ) -> Result<NotificationSettings, ClientError> {
        self.authed_json(Method::PATCH, "users/@me/notifications", Some(req)).await
    }

    pub async fn set_notification_override(
        &self,
        scope: NotificationScope,
        id: Snowflake,
        req: &SetOverrideRequest,
    ) -> Result<NotificationSettings, ClientError> {
        self.authed_json(Method::PUT, &format!("users/@me/notifications/{}/{id}", scope_path(scope)), Some(req))
            .await
    }

    pub async fn clear_notification_override(
        &self,
        scope: NotificationScope,
        id: Snowflake,
    ) -> Result<(), ClientError> {
        self.authed_empty::<()>(Method::DELETE, &format!("users/@me/notifications/{}/{id}", scope_path(scope)), None)
            .await
    }

    pub async fn voice_states(&self) -> Result<Vec<VoiceState>, ClientError> {
        self.authed_json(Method::GET, "users/@me/voice-states", NO_BODY).await
    }

    pub async fn voice_join(&self, channel: Snowflake, req: &JoinVoiceRequest) -> Result<JoinedVoice, ClientError> {
        self.authed_json(Method::PUT, &format!("channels/{channel}/voice"), Some(req)).await
    }

    pub async fn voice_update(&self, req: &UpdateVoiceRequest) -> Result<VoiceState, ClientError> {
        self.authed_json(Method::PATCH, "users/@me/voice", Some(req)).await
    }

    /// Show what you're doing to the people who see your status.
    pub async fn set_activity(&self, activity: &echo_shared::api::Activity) -> Result<(), ClientError> {
        self.authed_empty(Method::PUT, "users/@me/activity", Some(activity)).await
    }

    pub async fn clear_activity(&self) -> Result<(), ClientError> {
        self.authed_empty::<()>(Method::DELETE, "users/@me/activity", None).await
    }

    pub async fn voice_leave(&self) -> Result<(), ClientError> {
        self.authed_empty::<()>(Method::DELETE, "users/@me/voice", None).await
    }

    pub async fn voice_signal(&self, channel: Snowflake, req: &VoiceSignalRequest) -> Result<(), ClientError> {
        self.authed_empty(Method::POST, &format!("channels/{channel}/voice/signal"), Some(req)).await
    }

    pub async fn voice_moderate(
        &self,
        guild: Snowflake,
        user: Snowflake,
        req: &ModerateVoiceRequest,
    ) -> Result<(), ClientError> {
        self.authed_empty(Method::PATCH, &format!("guilds/{guild}/members/{user}/voice"), Some(req)).await
    }

    /// Search messages the signed-in user can read, newest first.
    pub async fn search(&self, q: &SearchQuery) -> Result<SearchResponse, ClientError> {
        let mut params = vec![format!("q={}", echo_shared::pct::encode(&q.q))];
        if let Some(g) = q.guild_id {
            params.push(format!("guild_id={g}"));
        }
        if let Some(c) = q.channel_id {
            params.push(format!("channel_id={c}"));
        }
        if let Some(a) = q.author_id {
            params.push(format!("author_id={a}"));
        }
        if let Some(b) = q.before {
            params.push(format!("before={b}"));
        }
        if let Some(l) = q.limit {
            params.push(format!("limit={l}"));
        }
        self.authed_json(Method::GET, &format!("search?{}", params.join("&")), NO_BODY)
            .await
    }

    /// A page of messages, oldest first.
    pub async fn messages(
        &self,
        channel: Snowflake,
        q: &MessageQuery,
    ) -> Result<Vec<Message>, ClientError> {
        let mut params = Vec::new();
        if let Some(c) = q.around {
            params.push(format!("around={c}"));
        }
        if let Some(b) = q.before {
            params.push(format!("before={b}"));
        }
        if let Some(a) = q.after {
            params.push(format!("after={a}"));
        }
        if let Some(l) = q.limit {
            params.push(format!("limit={l}"));
        }
        let query = if params.is_empty() {
            String::new()
        } else {
            format!("?{}", params.join("&"))
        };
        self.authed_json(
            Method::GET,
            &format!("channels/{channel}/messages{query}"),
            NO_BODY,
        )
        .await
    }

    pub async fn send_message(
        &self,
        channel: Snowflake,
        content: &str,
        nonce: Option<String>,
        reply_to: Option<Snowflake>,
        attachments: Vec<Snowflake>,
        sticker_id: Option<Snowflake>,
    ) -> Result<Message, ClientError> {
        self.send_tagged(channel, content, nonce, reply_to, attachments, sticker_id, Vec::new()).await
    }

    /// `send_message` with forum tags, for new posts.
    #[allow(clippy::too_many_arguments)]
    pub async fn send_tagged(
        &self,
        channel: Snowflake,
        content: &str,
        nonce: Option<String>,
        reply_to: Option<Snowflake>,
        attachments: Vec<Snowflake>,
        sticker_id: Option<Snowflake>,
        tags: Vec<u32>,
    ) -> Result<Message, ClientError> {
        let req = SendMessageRequest {
            tags,
            content: content.into(),
            reply_to,
            nonce,
            attachments,
            sticker_id,
        };
        self.authed_json(
            Method::POST,
            &format!("channels/{channel}/messages"),
            Some(&req),
        )
        .await
    }

    pub async fn edit_message(
        &self,
        channel: Snowflake,
        id: Snowflake,
        content: &str,
    ) -> Result<Message, ClientError> {
        let req = EditMessageRequest {
            content: content.into(),
        };
        self.authed_json(
            Method::PATCH,
            &format!("channels/{channel}/messages/{id}"),
            Some(&req),
        )
        .await
    }

    pub async fn delete_message(
        &self,
        channel: Snowflake,
        id: Snowflake,
    ) -> Result<(), ClientError> {
        self.authed_empty(
            Method::DELETE,
            &format!("channels/{channel}/messages/{id}"),
            NO_BODY,
        )
        .await
    }

    /// React to a message with an emoji (a no-op if you already did).
    pub async fn react(&self, channel: Snowflake, message: Snowflake, emoji: &str) -> Result<(), ClientError> {
        self.authed_empty(Method::PUT, &reaction_path(channel, message, emoji), NO_BODY).await
    }

    /// Take your reaction back.
    pub async fn unreact(&self, channel: Snowflake, message: Snowflake, emoji: &str) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &reaction_path(channel, message, emoji), NO_BODY).await
    }

    pub async fn typing(&self, channel: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::POST, &format!("channels/{channel}/typing"), NO_BODY)
            .await
    }

    pub async fn unread(&self, channel: Snowflake, message_id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(
            Method::POST,
            &format!("channels/{channel}/unread"),
            Some(&AckRequest { message_id }),
        )
        .await
    }

    pub async fn report_message(
        &self,
        channel: Snowflake,
        message: Snowflake,
        reason: String,
    ) -> Result<(), ClientError> {
        self.authed_empty(
            Method::POST,
            &format!("channels/{channel}/messages/{message}/report"),
            Some(&ReportRequest { reason }),
        )
        .await
    }

    pub async fn reports(&self, guild: Snowflake) -> Result<Vec<MessageReport>, ClientError> {
        self.authed_json(Method::GET, &format!("guilds/{guild}/reports"), NO_BODY)
            .await
    }

    pub async fn dismiss_report(&self, guild: Snowflake, message: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("guilds/{guild}/reports/{message}"), NO_BODY)
            .await
    }

    pub async fn update_post(
        &self,
        channel: Snowflake,
        message: Snowflake,
        req: &UpdatePostRequest,
    ) -> Result<(), ClientError> {
        self.authed_empty(Method::PATCH, &format!("channels/{channel}/posts/{message}"), Some(req))
            .await
    }

    pub async fn bots(&self) -> Result<Vec<Bot>, ClientError> {
        self.authed_json(Method::GET, "users/@me/bots", None::<&()>).await
    }

    pub async fn create_bot(&self, username: String) -> Result<BotWithToken, ClientError> {
        self.authed_json(Method::POST, "users/@me/bots", Some(&CreateBotRequest { username })).await
    }

    pub async fn reset_bot_token(&self, bot: Snowflake) -> Result<BotWithToken, ClientError> {
        self.authed_json(Method::POST, &format!("users/@me/bots/{bot}/token"), None::<&()>).await
    }

    pub async fn delete_bot(&self, bot: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("users/@me/bots/{bot}"), None::<&()>).await
    }

    pub async fn add_bot(&self, guild: Snowflake, bot_id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::POST, &format!("guilds/{guild}/bots"), Some(&AddBotRequest { bot_id })).await
    }

    pub async fn follow_post(
        &self,
        channel: Snowflake,
        message: Snowflake,
        follow: bool,
    ) -> Result<(), ClientError> {
        let method = if follow { Method::PUT } else { Method::DELETE };
        self.authed_empty(method, &format!("channels/{channel}/posts/{message}/follow"), None::<&()>)
            .await
    }

    pub async fn ack(&self, channel: Snowflake, message_id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(
            Method::POST,
            &format!("channels/{channel}/ack"),
            Some(&AckRequest { message_id }),
        )
        .await
    }
}

/// Every byte of the emoji is percent-encoded, so it travels in the path unchanged.
fn reaction_path(channel: Snowflake, message: Snowflake, emoji: &str) -> String {
    let enc: String = emoji.bytes().map(|b| format!("%{b:02X}")).collect();
    format!("channels/{channel}/messages/{message}/reactions/{enc}/@me")
}

fn scope_path(s: NotificationScope) -> &'static str {
    match s {
        NotificationScope::Guild => "guild",
        NotificationScope::Channel => "channel",
    }
}

#[cfg(test)]
mod reaction_tests {
    use super::*;

    #[test]
    fn emoji_is_encoded_byte_for_byte() {
        assert_eq!(
            reaction_path(Snowflake(1), Snowflake(2), "👍"),
            "channels/1/messages/2/reactions/%F0%9F%91%8D/@me"
        );
    }
}
