# Right-click menus

Right-clicking a community, a channel (or category), or a conversation in the Home list opens a menu at the pointer. On a phone the same items open as a bottom sheet (long-press), where submenus unfold in place. The menu is `components/ui/ContextMenu.tsx`: separators, ticks, submenus that fly out to the side, and the keyboard (Up/Down, Right opens a submenu, Left or Escape steps back, Enter chooses). It stays on screen near the edges and closes when you click elsewhere.

Only things that really work are listed; nothing is a placeholder.

## Community (server rail)

Mark as read · Invite people (needs *Create invite*) · Mute server ▸ (15 minutes, 1 hour, 3 hours, 8 hours, 24 hours, until you turn it back on; shows *Unmute server* while muted) · Notification settings ▸ (all messages, only @mentions, nothing; the current one is shown underneath) · Hide muted channels (tick) · Server settings · Edit server profile (your nickname there) · Leave server (not for the owner; asks first) · Copy server info ▸ (server ID, server name).

*Hide muted channels* leaves out channels that have their own mute or "nothing" setting, except the one you have open. It is a choice for this device and is remembered in the app's local storage.

## Channel

Mark as read · Invite people · Mute channel ▸ and Notification settings ▸ (text channels; includes *Use server default*) · Edit channel and Delete channel (need *Manage channels*; delete asks first) · Copy channel ID.

Right-clicking a **category** header: Mark as read (its channels) · Collapse/Expand · Create channel, Edit category, Delete category (need *Manage channels*) · Copy category ID.

## Conversation (Home list)

Mark as read · Profile · Invite to server ▸ (your servers where you can create invites; creates a 7-day invite and sends the link in that conversation) · Remove friend (friends only; asks first) · Block or Unblock (block asks first) · Mute @name ▸ and Notification settings ▸ · Copy user ID · Copy channel ID.

## Not included (ECHO has no such feature yet)

Favourites and pinned channels, events, moving a server into a folder, reporting, per-server privacy settings, friend nicknames and notes, ignoring, apps, "listen along", starting a call from a conversation, and closing a conversation.
