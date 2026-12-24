//! Guild permission bitfield.
//!
//! Stored as `BIGINT` on roles and channel overwrites. The server is the only
//! component that *enforces* these. Clients get their own computed
//! permissions in every guild and channel (see `api::Guild`) and use them
//! only to decide what to show.
//!
//! Resolution, in order ([`base`] then [`in_channel`]):
//! 1. The owner has everything.
//! 2. Otherwise `@everyone` plus every role the member has, OR-ed together.
//!    `ADMINISTRATOR` in that set means everything.
//! 3. In a channel: the `@everyone` overwrite (deny, then allow), then all of
//!    the member's role overwrites together (deny, then allow), then the
//!    member's own overwrite (deny, then allow). Administrators skip this.
//! 4. Without `VIEW_CHANNEL` in a channel, nothing else applies there.

use serde::{Deserialize, Serialize};
use std::ops::{BitAnd, BitOr, BitOrAssign, Not};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Permissions(pub i64);

macro_rules! perms {
    ($($name:ident = $bit:expr;)*) => {
        impl Permissions {
            $(pub const $name: Permissions = Permissions(1 << $bit);)*
            /// Every defined permission.
            pub const ALL: Permissions = Permissions(0 $(| (1 << $bit))*);
        }
    };
}

perms! {
    VIEW_CHANNEL = 0;
    SEND_MESSAGES = 1;
    READ_HISTORY = 2;
    ATTACH_FILES = 3;
    ADD_REACTIONS = 4;
    MENTION_EVERYONE = 5;
    MANAGE_MESSAGES = 6;
    MANAGE_CHANNELS = 7;
    MANAGE_ROLES = 8;
    MANAGE_GUILD = 9;
    KICK_MEMBERS = 10;
    BAN_MEMBERS = 11;
    CREATE_INVITE = 12;
    CHANGE_NICKNAME = 13;
    MANAGE_NICKNAMES = 14;
    CONNECT = 15;
    SPEAK = 16;
    MUTE_MEMBERS = 17;
    DEAFEN_MEMBERS = 18;
    MOVE_MEMBERS = 19;
    USE_VOICE_ACTIVITY = 20;
    MANAGE_EXPRESSIONS = 21;
    ADMINISTRATOR = 40;
}

impl Permissions {
    pub const NONE: Permissions = Permissions(0);

    /// Permissions granted to `@everyone` in a newly created guild.
    pub const DEFAULT_EVERYONE: Permissions = Permissions(
        Self::VIEW_CHANNEL.0
            | Self::SEND_MESSAGES.0
            | Self::READ_HISTORY.0
            | Self::ATTACH_FILES.0
            | Self::ADD_REACTIONS.0
            | Self::CREATE_INVITE.0
            | Self::CHANGE_NICKNAME.0
            | Self::CONNECT.0
            | Self::SPEAK.0
            | Self::USE_VOICE_ACTIVITY.0,
    );

    /// Permissions that mean something on a channel overwrite. Guild-wide
    /// ones (managing roles, kicking, …) can't be granted per channel.
    pub const CHANNEL_SCOPED: Permissions = Permissions(
        Self::VIEW_CHANNEL.0
            | Self::SEND_MESSAGES.0
            | Self::READ_HISTORY.0
            | Self::ATTACH_FILES.0
            | Self::ADD_REACTIONS.0
            | Self::MENTION_EVERYONE.0
            | Self::MANAGE_MESSAGES.0
            | Self::MANAGE_CHANNELS.0
            | Self::CREATE_INVITE.0
            | Self::CONNECT.0
            | Self::SPEAK.0
            | Self::MUTE_MEMBERS.0
            | Self::DEAFEN_MEMBERS.0
            | Self::MOVE_MEMBERS.0
            | Self::USE_VOICE_ACTIVITY.0,
    );

    /// True if every bit in `other` is set, or if `ADMINISTRATOR` is set.
    pub fn has(self, other: Permissions) -> bool {
        (self.0 & Self::ADMINISTRATOR.0) != 0 || (self.0 & other.0) == other.0
    }

    /// Drop bits that are not defined (protects against clients sending junk).
    pub fn sanitized(self) -> Permissions {
        Permissions(self.0 & Self::ALL.0)
    }

    /// Exact bit test, ignoring `ADMINISTRATOR`.
    pub fn contains(self, other: Permissions) -> bool {
        (self.0 & other.0) == other.0
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    pub fn is_admin(self) -> bool {
        self.contains(Self::ADMINISTRATOR)
    }

    /// Bits in `self` that `holder` doesn't have. Used to stop people
    /// handing out permissions they don't hold themselves.
    pub fn beyond(self, holder: Permissions) -> Permissions {
        if holder.is_admin() {
            Self::NONE
        } else {
            Permissions(self.0 & !holder.0)
        }
    }
}

/// A member's guild-wide permissions.
pub fn base(
    is_owner: bool,
    everyone: Permissions,
    roles: impl IntoIterator<Item = Permissions>,
) -> Permissions {
    if is_owner {
        return Permissions::ALL;
    }
    let mut p = everyone;
    for r in roles {
        p |= r;
    }
    if p.is_admin() {
        Permissions::ALL
    } else {
        p.sanitized()
    }
}

/// Who an overwrite applies to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    /// A role id. The `@everyone` role's id is the guild id.
    Role(i64),
    Member(i64),
}

/// One channel overwrite, as stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChannelOverwrite {
    pub target: Target,
    pub allow: Permissions,
    pub deny: Permissions,
}

/// A member's permissions in one channel, given their guild-wide
/// permissions from [`base`].
pub fn in_channel(
    base: Permissions,
    guild_id: i64,
    member_id: i64,
    member_roles: &[i64],
    overwrites: &[ChannelOverwrite],
) -> Permissions {
    if base.is_admin() {
        return Permissions::ALL;
    }
    let apply = |p: Permissions, allow: Permissions, deny: Permissions| (p & !deny) | allow;
    let mut p = base;
    if let Some(o) = overwrites.iter().find(|o| o.target == Target::Role(guild_id)) {
        p = apply(p, o.allow, o.deny);
    }
    let (mut allow, mut deny) = (Permissions::NONE, Permissions::NONE);
    for o in overwrites {
        if let Target::Role(r) = o.target {
            if r != guild_id && member_roles.contains(&r) {
                allow |= o.allow;
                deny |= o.deny;
            }
        }
    }
    p = apply(p, allow, deny);
    if let Some(o) = overwrites.iter().find(|o| o.target == Target::Member(member_id)) {
        p = apply(p, o.allow, o.deny);
    }
    if !p.contains(Permissions::VIEW_CHANNEL) {
        return Permissions::NONE;
    }
    p.sanitized()
}

/// Do the overwrites that apply to this member switch `bit` on? Starts from "off" and follows the
/// same order as [`in_channel`] (@everyone, then roles, then the member), so a role or person can
/// be given back something that a channel takes away by default.
pub fn overwrites_grant(
    bit: Permissions,
    guild_id: i64,
    member_id: i64,
    member_roles: &[i64],
    overwrites: &[ChannelOverwrite],
) -> bool {
    let mut on = false;
    let mut step = |allow: Permissions, deny: Permissions| {
        on = (on && !deny.contains(bit)) || allow.contains(bit);
    };
    if let Some(o) = overwrites.iter().find(|o| o.target == Target::Role(guild_id)) {
        step(o.allow, o.deny);
    }
    let (mut allow, mut deny) = (Permissions::NONE, Permissions::NONE);
    for o in overwrites {
        if let Target::Role(r) = o.target {
            if r != guild_id && member_roles.contains(&r) {
                allow |= o.allow;
                deny |= o.deny;
            }
        }
    }
    step(allow, deny);
    if let Some(o) = overwrites.iter().find(|o| o.target == Target::Member(member_id)) {
        step(o.allow, o.deny);
    }
    on
}

impl BitOr for Permissions {
    type Output = Self;
    fn bitor(self, rhs: Self) -> Self {
        Permissions(self.0 | rhs.0)
    }
}
impl BitOrAssign for Permissions {
    fn bitor_assign(&mut self, rhs: Self) {
        self.0 |= rhs.0;
    }
}
impl BitAnd for Permissions {
    type Output = Self;
    fn bitand(self, rhs: Self) -> Self {
        Permissions(self.0 & rhs.0)
    }
}
impl Not for Permissions {
    type Output = Self;
    fn not(self) -> Self {
        Permissions(!self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn administrator_implies_everything() {
        assert!(
            Permissions::ADMINISTRATOR.has(Permissions::BAN_MEMBERS | Permissions::MANAGE_GUILD)
        );
    }

    #[test]
    fn has_requires_all_bits() {
        let p = Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES;
        assert!(p.has(Permissions::VIEW_CHANNEL));
        assert!(!p.has(Permissions::VIEW_CHANNEL | Permissions::MANAGE_MESSAGES));
    }

    #[test]
    fn sanitize_strips_undefined_bits() {
        let junk = Permissions((1 << 62) | Permissions::SPEAK.0);
        assert_eq!(junk.sanitized(), Permissions::SPEAK);
    }

    const G: i64 = 100;
    const ME: i64 = 7;
    const MOD: i64 = 200;
    const MUTED: i64 = 201;

    fn ow(target: Target, allow: Permissions, deny: Permissions) -> ChannelOverwrite {
        ChannelOverwrite { target, allow, deny }
    }

    #[test]
    fn owner_and_administrators_get_everything() {
        assert_eq!(base(true, Permissions::NONE, []), Permissions::ALL);
        let admin = base(false, Permissions::NONE, [Permissions::ADMINISTRATOR]);
        assert_eq!(admin, Permissions::ALL);
        // Overwrites can't lock an administrator out.
        let deny_all = [ow(Target::Member(ME), Permissions::NONE, Permissions::ALL)];
        assert_eq!(in_channel(admin, G, ME, &[], &deny_all), Permissions::ALL);
    }

    #[test]
    fn roles_add_up() {
        let p = base(false, Permissions::VIEW_CHANNEL, [Permissions::KICK_MEMBERS, Permissions::BAN_MEMBERS]);
        assert!(p.contains(Permissions::VIEW_CHANNEL | Permissions::KICK_MEMBERS | Permissions::BAN_MEMBERS));
        assert!(!p.contains(Permissions::MANAGE_GUILD));
    }

    #[test]
    fn overwrites_apply_everyone_then_roles_then_member() {
        let b = Permissions::DEFAULT_EVERYONE;
        // A private channel: @everyone can't see it, the mod role can.
        let private = [
            ow(Target::Role(G), Permissions::NONE, Permissions::VIEW_CHANNEL),
            ow(Target::Role(MOD), Permissions::VIEW_CHANNEL, Permissions::NONE),
        ];
        assert_eq!(in_channel(b, G, ME, &[], &private), Permissions::NONE);
        assert!(in_channel(b, G, ME, &[MOD], &private).contains(Permissions::VIEW_CHANNEL | Permissions::SEND_MESSAGES));

        // A role allow beats another role's deny (allows are applied after denies).
        let mixed = [
            ow(Target::Role(MUTED), Permissions::NONE, Permissions::SEND_MESSAGES),
            ow(Target::Role(MOD), Permissions::SEND_MESSAGES, Permissions::NONE),
        ];
        assert!(!in_channel(b, G, ME, &[MUTED], &mixed).contains(Permissions::SEND_MESSAGES));
        assert!(in_channel(b, G, ME, &[MUTED, MOD], &mixed).contains(Permissions::SEND_MESSAGES));

        // The member's own overwrite has the last word.
        let personal = [
            ow(Target::Role(MOD), Permissions::SEND_MESSAGES, Permissions::NONE),
            ow(Target::Member(ME), Permissions::NONE, Permissions::SEND_MESSAGES),
        ];
        assert!(!in_channel(b, G, ME, &[MOD], &personal).contains(Permissions::SEND_MESSAGES));
        // Someone else's member overwrite doesn't touch me.
        let other = [ow(Target::Member(8), Permissions::NONE, Permissions::ALL)];
        assert_eq!(in_channel(b, G, ME, &[], &other), b);
    }

    #[test]
    fn overwrites_grant_follows_the_same_order() {
        let (g, me, r1, r2) = (1, 9, 20, 21);
        let ow = |t, a, d| ChannelOverwrite { target: t, allow: a, deny: d };
        let s = Permissions::SEND_MESSAGES;
        let n = Permissions::NONE;
        assert!(!overwrites_grant(s, g, me, &[r1], &[]));
        assert!(overwrites_grant(s, g, me, &[r1], &[ow(Target::Role(r1), s, n)]));
        assert!(!overwrites_grant(s, g, me, &[r2], &[ow(Target::Role(r1), s, n)]));
        assert!(overwrites_grant(s, g, me, &[], &[ow(Target::Role(g), s, n)]));
        // A role allows, the person is denied.
        assert!(!overwrites_grant(s, g, me, &[r1], &[ow(Target::Role(r1), s, n), ow(Target::Member(me), n, s)]));
        // Denied by a role, given back to the person.
        assert!(overwrites_grant(s, g, me, &[r1], &[ow(Target::Role(r1), n, s), ow(Target::Member(me), s, n)]));
        // One role allows and another denies: the allow wins, as in `in_channel`.
        assert!(overwrites_grant(s, g, me, &[r1, r2], &[ow(Target::Role(r1), s, n), ow(Target::Role(r2), n, s)]));
    }

    #[test]
    fn losing_view_channel_removes_everything_there() {
        let p = in_channel(
            Permissions::ALL & !Permissions::ADMINISTRATOR,
            G,
            ME,
            &[],
            &[ow(Target::Role(G), Permissions::NONE, Permissions::VIEW_CHANNEL)],
        );
        assert_eq!(p, Permissions::NONE);
    }

    #[test]
    fn beyond_lists_what_the_holder_lacks() {
        let mine = Permissions::MANAGE_ROLES | Permissions::KICK_MEMBERS;
        assert_eq!((Permissions::KICK_MEMBERS | Permissions::BAN_MEMBERS).beyond(mine), Permissions::BAN_MEMBERS);
        assert_eq!(Permissions::ALL.beyond(Permissions::ALL), Permissions::NONE);
    }

    #[test]
    fn default_everyone_cannot_moderate() {
        let p = Permissions::DEFAULT_EVERYONE;
        assert!(p.has(Permissions::SEND_MESSAGES));
        assert!(!p.has(Permissions::KICK_MEMBERS));
        assert!(!p.has(Permissions::MANAGE_CHANNELS));
    }
}
