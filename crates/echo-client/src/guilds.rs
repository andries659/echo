//! Communities: thin typed wrappers over the guild REST API. Results also
//! arrive as gateway events (`GuildUpsert` and friends), which callers
//! apply idempotently.

use crate::session::SessionManager;
use crate::ClientError;
use echo_shared::api::*;
use echo_shared::Snowflake;
use reqwest::Method;

const NO_BODY: Option<&()> = None;

impl SessionManager {
    pub async fn guilds(&self) -> Result<Vec<Guild>, ClientError> {
        self.authed_json(Method::GET, "users/@me/guilds", NO_BODY).await
    }

    pub async fn create_guild(&self, name: &str) -> Result<Guild, ClientError> {
        let req = CreateGuildRequest { name: name.into() };
        self.authed_json(Method::POST, "guilds", Some(&req)).await
    }

    /// `path` is one of the template endpoints.
    pub async fn template(&self, path: &str, code: &str, name: Option<&str>) -> Result<serde_json::Value, ClientError> {
        let req = serde_json::json!({ "code": code, "name": name });
        self.authed_json(Method::POST, path, Some(&req)).await
    }

    pub async fn update_guild(&self, id: Snowflake, req: &UpdateGuildRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{id}"), Some(req)).await
    }

    pub async fn server_card(&self, id: Snowflake) -> Result<ServerCard, ClientError> {
        self.authed_json(Method::GET, &format!("guilds/{id}/card"), NO_BODY).await
    }

    pub async fn join_from_tag(&self, id: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::POST, &format!("guilds/{id}/join"), NO_BODY).await
    }

    pub async fn delete_guild(&self, id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("guilds/{id}"), NO_BODY).await
    }

    pub async fn leave_guild(&self, id: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("users/@me/guilds/{id}"), NO_BODY).await
    }

    pub async fn upload_guild_icon(&self, id: Snowflake, bytes: Vec<u8>) -> Result<Guild, ClientError> {
        self.authed_upload(&format!("guilds/{id}/icon"), bytes).await
    }

    /// New emoji from picture bytes. `name` is 2 to 32 letters, digits or underscores.
    pub async fn add_emoji(&self, guild: Snowflake, name: &str, bytes: Vec<u8>) -> Result<Guild, ClientError> {
        let q = echo_shared::pct::encode(name);
        self.authed_upload_with(Method::POST, &format!("guilds/{guild}/emojis?name={q}"), bytes).await
    }

    pub async fn rename_emoji(&self, guild: Snowflake, emoji: Snowflake, name: &str) -> Result<Guild, ClientError> {
        let req = echo_shared::api::RenameEmojiRequest { name: name.into() };
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/emojis/{emoji}"), Some(&req)).await
    }

    pub async fn delete_emoji(&self, guild: Snowflake, emoji: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{guild}/emojis/{emoji}"), NO_BODY).await
    }

    pub async fn add_sticker(&self, guild: Snowflake, name: &str, description: &str, bytes: Vec<u8>) -> Result<Guild, ClientError> {
        let (n, d) = (echo_shared::pct::encode(name), echo_shared::pct::encode(description));
        self.authed_upload_with(Method::POST, &format!("guilds/{guild}/stickers?name={n}&description={d}"), bytes).await
    }

    pub async fn update_sticker(&self, guild: Snowflake, sticker: Snowflake, req: &echo_shared::api::UpdateStickerRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/stickers/{sticker}"), Some(req)).await
    }

    pub async fn delete_sticker(&self, guild: Snowflake, sticker: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{guild}/stickers/{sticker}"), NO_BODY).await
    }

    pub async fn clear_guild_icon(&self, id: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{id}/icon"), NO_BODY).await
    }

    pub async fn upload_guild_banner(&self, id: Snowflake, bytes: Vec<u8>) -> Result<Guild, ClientError> {
        self.authed_upload(&format!("guilds/{id}/banner"), bytes).await
    }

    pub async fn clear_guild_banner(&self, id: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{id}/banner"), NO_BODY).await
    }

    /// A gradient banner (0, 0 clears it).
    pub async fn set_guild_banner_colors(&self, id: Snowflake, color: u32, color2: u32) -> Result<Guild, ClientError> {
        let req = GuildBannerColorsRequest { color, color2 };
        self.authed_json(Method::PATCH, &format!("guilds/{id}/banner/colors"), Some(&req)).await
    }

    pub async fn create_guild_tag(
        &self,
        guild: Snowflake,
        name: &str,
        color: Option<u32>,
        badge: Option<&str>,
    ) -> Result<Guild, ClientError> {
        let req = CreateGuildTagRequest { name: name.into(), color, badge: badge.map(str::to_string) };
        self.authed_json(Method::POST, &format!("guilds/{guild}/tags"), Some(&req)).await
    }

    pub async fn update_guild_tag(&self, guild: Snowflake, tag: Snowflake, req: &UpdateGuildTagRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/tags/{tag}"), Some(req)).await
    }

    pub async fn delete_guild_tag(&self, guild: Snowflake, tag: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{guild}/tags/{tag}"), NO_BODY).await
    }

    /// Equip one tag beside your name (or none).
    pub async fn equip_guild_tag(&self, guild: Snowflake, tag: Option<Snowflake>) -> Result<GuildMember, ClientError> {
        let req = EquipTagRequest { tag_id: tag };
        self.authed_json(Method::PUT, &format!("guilds/{guild}/members/@me/tag"), Some(&req)).await
    }

    pub async fn create_channel(&self, guild: Snowflake, req: &CreateChannelRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::POST, &format!("guilds/{guild}/channels"), Some(req)).await
    }

    pub async fn update_channel(&self, channel: Snowflake, req: &UpdateChannelRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("channels/{channel}"), Some(req)).await
    }

    pub async fn delete_channel(&self, channel: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("channels/{channel}"), NO_BODY).await
    }

    pub async fn reorder_channels(&self, guild: Snowflake, list: &[ChannelPosition]) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/channels"), Some(list)).await
    }

    pub async fn put_overwrite(
        &self,
        channel: Snowflake,
        kind: OverwriteKind,
        target: Snowflake,
        req: &PutOverwriteRequest,
    ) -> Result<Guild, ClientError> {
        let k = overwrite_path(kind);
        self.authed_json(Method::PUT, &format!("channels/{channel}/permissions/{k}/{target}"), Some(req))
            .await
    }

    pub async fn delete_overwrite(&self, channel: Snowflake, kind: OverwriteKind, target: Snowflake) -> Result<Guild, ClientError> {
        let k = overwrite_path(kind);
        self.authed_json(Method::DELETE, &format!("channels/{channel}/permissions/{k}/{target}"), NO_BODY)
            .await
    }

    pub async fn create_role(&self, guild: Snowflake, req: &CreateRoleRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::POST, &format!("guilds/{guild}/roles"), Some(req)).await
    }

    pub async fn update_role(&self, guild: Snowflake, role: Snowflake, req: &UpdateRoleRequest) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/roles/{role}"), Some(req)).await
    }

    /// Use a picture as the role's icon (this removes an emoji icon).
    pub async fn set_role_icon(&self, guild: Snowflake, role: Snowflake, bytes: Vec<u8>) -> Result<Guild, ClientError> {
        self.authed_upload_with(Method::PUT, &format!("guilds/{guild}/roles/{role}/icon"), bytes).await
    }

    /// Remove the role's icon, picture or emoji.
    pub async fn clear_role_icon(&self, guild: Snowflake, role: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{guild}/roles/{role}/icon"), NO_BODY).await
    }

    pub async fn delete_role(&self, guild: Snowflake, role: Snowflake) -> Result<Guild, ClientError> {
        self.authed_json(Method::DELETE, &format!("guilds/{guild}/roles/{role}"), NO_BODY).await
    }

    pub async fn reorder_roles(&self, guild: Snowflake, list: &[RolePosition]) -> Result<Guild, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/roles"), Some(list)).await
    }

    /// Every member, fetched a page at a time.
    pub async fn members(&self, guild: Snowflake) -> Result<Vec<GuildMember>, ClientError> {
        let mut all: Vec<GuildMember> = Vec::new();
        loop {
            let after = all.last().map(|m| format!("&after={}", m.user.id)).unwrap_or_default();
            let page: Vec<GuildMember> = self
                .authed_json(
                    Method::GET,
                    &format!("guilds/{guild}/members?limit={MEMBERS_PAGE_MAX}{after}"),
                    NO_BODY,
                )
                .await?;
            let done = page.len() < MEMBERS_PAGE_MAX as usize;
            all.extend(page);
            if done {
                return Ok(all);
            }
        }
    }

    pub async fn update_member(&self, guild: Snowflake, user: Snowflake, req: &UpdateMemberRequest) -> Result<GuildMember, ClientError> {
        self.authed_json(Method::PATCH, &format!("guilds/{guild}/members/{user}"), Some(req)).await
    }

    pub async fn kick(&self, guild: Snowflake, user: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("guilds/{guild}/members/{user}"), NO_BODY).await
    }

    pub async fn bans(&self, guild: Snowflake) -> Result<Vec<GuildBan>, ClientError> {
        self.authed_json(Method::GET, &format!("guilds/{guild}/bans"), NO_BODY).await
    }

    pub async fn ban(&self, guild: Snowflake, user: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::PUT, &format!("guilds/{guild}/bans/{user}"), NO_BODY).await
    }

    pub async fn unban(&self, guild: Snowflake, user: Snowflake) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("guilds/{guild}/bans/{user}"), NO_BODY).await
    }

    pub async fn invites(&self, guild: Snowflake) -> Result<Vec<Invite>, ClientError> {
        self.authed_json(Method::GET, &format!("guilds/{guild}/invites"), NO_BODY).await
    }

    pub async fn create_invite(&self, guild: Snowflake, req: &CreateInviteRequest) -> Result<Invite, ClientError> {
        self.authed_json(Method::POST, &format!("guilds/{guild}/invites"), Some(req)).await
    }

    pub async fn revoke_invite(&self, code: &str) -> Result<(), ClientError> {
        self.authed_empty(Method::DELETE, &format!("invites/{code}"), NO_BODY).await
    }

    pub async fn preview_invite(&self, code: &str) -> Result<InvitePreview, ClientError> {
        self.authed_json(Method::GET, &format!("invites/{code}"), NO_BODY).await
    }

    pub async fn join_invite(&self, code: &str) -> Result<Guild, ClientError> {
        self.authed_json(Method::POST, &format!("invites/{code}"), NO_BODY).await
    }
}

fn overwrite_path(kind: OverwriteKind) -> &'static str {
    match kind {
        OverwriteKind::Role => "role",
        OverwriteKind::Member => "member",
    }
}

/// Pull the invite code out of what someone pasted: the bare code, or a
/// link ending in `/invite/<code>`. Returns `None` if it isn't one.
pub fn invite_code(input: &str) -> Option<String> {
    let t = input.trim();
    let t = t.split(['?', '#']).next().unwrap_or(t).trim_end_matches('/');
    let code = t.rsplit('/').next().unwrap_or(t);
    let ok = code.len() == 10 && code.bytes().all(|b| b.is_ascii_alphanumeric());
    ok.then(|| code.to_string())
}

#[cfg(test)]
mod tests {
    use super::invite_code;

    #[test]
    fn invite_codes_are_found_in_links() {
        assert_eq!(invite_code(" AbCdEfGh23 ").as_deref(), Some("AbCdEfGh23"));
        assert_eq!(invite_code("http://192.168.1.20:8787/invite/AbCdEfGh23").as_deref(), Some("AbCdEfGh23"));
        assert_eq!(invite_code("https://echo.example/invite/AbCdEfGh23/?x=1").as_deref(), Some("AbCdEfGh23"));
        assert_eq!(invite_code("https://echo.example/invite/AbCdEfGh23?x=1").as_deref(), Some("AbCdEfGh23"));
        assert_eq!(invite_code("not a code"), None);
        assert_eq!(invite_code("../../x"), None);
    }
}
