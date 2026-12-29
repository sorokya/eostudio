# Status bar messages and client texts (0.3.29K)

Survey of the client status line, its `ShowStatusMessage` calls, the game strings they use and the
sounds. Source is the read-only 0.3.29K client at `../eo-verity/client/game-0.3.29k/`; data files were
written in `crates/eostudio-core/presets/gui/` as `messages.toml`, `texts.toml`, `values.messages.toml`
and `sounds.toml`. No game words are copied into the repository: the data carries only table and line
numbers and code literals.

## 1. What was written and the exact counts

- `messages.toml`: **155** message entries and 10 category labels, covering **207** `ShowStatusMessage` call sites.
- `values.messages.toml`: **28** values naming the pieces the client concatenates before the call.
- `texts.toml`: **667** text entries (387 `game.*`, 260 `dialog.*`, 20 `song.*`).
- `sounds.toml`: **71** `SfxSound_*` constants plus **2** alias keys (`dialog-click`, `arrow`) used by
  existing screen data; keys, plain names and sound file numbers.

Grep command and result:

```sh
grep -rn "ShowStatusMessage" client/game-0.3.29k/ | wc -l      # 209 lines
```

209 matching lines are **207 calls in 21 `.cpp` files**, plus the declaration
(`Ctrl_interface.h:104`) and the definition (`Ctrl_interface.cpp:591`). The 207 calls resolve to 225
key references because three call sites pick one of two Spell/Skill categories at run time
(`Ctrl_skills.cpp:150`, `Ctrl_spells.cpp:208,871`), four `UseItem` calls pick Action/Hotkey
(`Ctrl_inventory.cpp:232,278,304,311`), and the paperdoll hover call serves 12 slot keys
(207 + 3 + 4 + 11 = 225); all 155 keys are referenced by at least one call.

Calls per file:

| File | Calls |
|---|---:|
| `Animationprotector.cpp` | 2 |
| `Ctrl_bank.cpp` | 2 |
| `Ctrl_captcha.cpp` | 2 |
| `Ctrl_chest.cpp` | 2 |
| `Ctrl_crafter.cpp` | 1 |
| `Ctrl_game.cpp` | 11 |
| `Ctrl_hotkeys.cpp` | 4 |
| `Ctrl_interface.cpp` | 14 |
| `Ctrl_inventory.cpp` | 29 |
| `Ctrl_learn.cpp` | 1 |
| `Ctrl_locker.cpp` | 3 |
| `Ctrl_paperdoll.cpp` | 19 |
| `Ctrl_settings.cpp` | 1 |
| `Ctrl_shop.cpp` | 3 |
| `Ctrl_skills.cpp` | 1 |
| `Ctrl_spells.cpp` | 6 |
| `Gfx_interface.cpp` | 1 |
| `Packetproces.cpp` | 44 |
| `Pathfinder.cpp` | 4 |
| `Sys_keyboard.cpp` | 12 |
| `Sys_mouse.cpp` | 45 |
| **Total** | **207** |

## 2. How the status line works

- `InterfaceController::ShowStatusMessage(int category, String text)` is `Ctrl_interface.cpp:591-622`.
  The categories are `StatusCategory_Button=1`, `Action=2`, `Warning=3`, `Information=4`, `Item=5`,
  `Npc=6`, `Spell=7`, `Skill=8`, `Hotkey=9`, `Locker=10` (`Ctrl_interface.h:22-34`).
  Categories 1-9 put `"[ " + label + " ] "` before the text; Npc puts `"[ Npc ] "` before it. Button, Action,
  Warning, Information, Item, Spell and Skill take their labels from `GameText_*` 38-41, 55, 298 and 299;
  Hotkey, Locker and Npc are code literals (`Ctrl_interface.cpp:599-619`). `messages.toml` stores the
  text without the prefix and lists the category labels separately.
- A message is ignored completely while `status_message_hold > 0` (`Ctrl_interface.cpp:593-594`);
  `HoldStatusMessages()` sets `status_message_hold = 2` (`Ctrl_interface.cpp:584-586`), and the timer
  decrements it in `OnTimer()` (`Ctrl_interface.cpp:678-679`). Only four `HoldStatusMessages()` calls
  exist: `Ctrl_inventory.cpp:333,389,416` (after the message, so those messages show and later ones are
  blocked for two ticks) and `Ctrl_paperdoll.cpp:240` (before the call at 242, which therefore never shows).
  Three messages in `messages.toml` carry `hold = true`; the suppressed paperdoll call has its own key and
  is documented below.
- Every accepted call sets `status_message_state = 1` and `status_message_timer = 10`
  (`Ctrl_interface.cpp:620-621`). `OnTimer` decrements the timer; at zero it sets the expired state
  (`Ctrl_interface.cpp:672-677`). `TakeStatusChange()` reports 1 on a new text and 2 when it expires
  (`Ctrl_interface.cpp:624-634`). `RenderMainLoop` draws the 443x18 background at (99,452) and the text at
  (99,455) in Arial 7, theme `color_bottom_bar`, then erases it on expiry (`TMainForm.cpp:3305-3340`;
  the visual panel is already described by `screens/bottom-hud.toml`).
- Regex/trigger notes: hovering region checks are in `Ctrl_interface.cpp:281-517`, `Ctrl_inventory.cpp:1485-1534`,
  `Ctrl_paperdoll.cpp:768-907`, `Ctrl_shop.cpp:448-529`, `Ctrl_learn.cpp:395-482`, `Ctrl_locker.cpp:340-380`,
  `Ctrl_settings.cpp:219-259`, `Ctrl_skills.cpp:113-200`, `Ctrl_spells.cpp:164-218`.
- `UseItem(int item_id, int category)` (`Ctrl_inventory.cpp:174`) receives category 2 (Action) from
  inventory grid clicks (`Ctrl_inventory.cpp:1060,1303`) and category 9 (Hotkey) from `Ctrl_hotkeys.cpp:323`.
  The four calls that pass the variable `category` therefore have an Action/click variant and a
  Hotkey/key variant. All other messages inside `UseItem` use a fixed category but are reachable from both
  paths (inventory click and hotkey F-key); their `trigger` in `messages.toml` is `"click"` (the primary
  inventory path) and the hotkey path is recorded here.

## 3. Message catalogue (155 keys)

`Trigger / on` is from `messages.toml`; `Text` is the exact template stored there (fixed pieces plus
`{text:...}` string tokens and `{message.*}` values). Conditions, sounds and anything shown together
with the status text are from the code cited in the Coverage table and in the note column.

| Key | Trigger / on | Category | Text template | Flags | Condition, sound and companions |
|---|---|---|---|---|---|
| `hud.exit-hover` | hover | button | `{text:game.ExitGameAndGo}` |  | Mouse enters x 594..623, y 333..349 (inclusive y >332 && <350) while corner_button_hover is false. No sound, box, chat or balloon. |
| `hud.minimap-hover` | hover | button | `{text:game.LookAtMap}` |  | Mouse enters x 62..98, y 330..348 while the corresponding hover flag is false; flag names in Ctrl_interface are shifted (see Differences). No sound, box, chat or balloon. |
| `hud.inventory-hover` | hover | button | `{text:game.SeeInventory}` |  | Mouse enters x 62..98, y 350..368 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| `hud.spells-hover` | hover | button | `{text:game.ActiveSkills}` |  | Mouse enters x 62..98, y 370..388 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| `hud.skills-hover` | hover | button | `{text:game.PassiveSkills}` |  | Mouse enters x 62..98, y 390..408 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| `hud.chat-hover` | hover | button | `{text:game.TalkWithOtherPeople}` |  | Mouse enters x 62..98, y 410..428 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| `hud.status-hover` | hover | button | `{text:game.CharacterStatus}` |  | Mouse enters x 62..98, y 430..448 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| `hud.paperdoll-hover` | hover | button | `{text:game.ClickHereToShow}` |  | Mouse enters x 590..633, y 350..368 while players_button_hover is false. No sound, box, chat or balloon. |
| `hud.hotkeys-hover` | hover | button | `{text:game.KeyboardMacroAndHotkeys}` |  | Mouse enters x 590..633, y 370..388 while group_button_hover is false. No sound, box, chat or balloon. |
| `hud.playerlist-hover` | hover | button | `{text:game.WhoIsOnline}` |  | Mouse enters x 590..633, y 390..408 while third_right_button_hover is false. No sound, box, chat or balloon. |
| `hud.group-hover` | hover | button | `{text:game.GroupWithOtherPeople}` |  | Mouse enters x 590..633, y 410..428 while settings_button_hover is false. No sound, box, chat or balloon. |
| `hud.settings-hover` | hover | button | `{text:game.GameSettingsAndOptions}` |  | Mouse enters x 590..633, y 430..448 while help_button_hover is false. No sound, box, chat or balloon. |
| `hud.friends-hover` | hover | button | `{text:game.FriendList}` |  | Mouse enters x 598..615, y 310..330 while friends_button_hover is false. No sound, box, chat or balloon. |
| `hud.ignore-hover` | hover | button | `{text:game.IgnoreList}` |  | Mouse enters x 616..633, y 310..330 while ignore_button_hover is false. No sound, box, chat or balloon. |
| `settings.help-hover` | hover | button | `{text:game.GameHelp}` |  | Mouse anywhere in x 558..588, y 331..348 (checked every move, no change guard; timer restarts while still). No sound; sets hovered_option GameHelp. |
| `minimap.no-map` | click | warning | `{text:game.ThereIsNoMap}` |  | ToggleMinimap called with play_sound: on map IsMinimapDisabled() true. Click plays ButtonClick (2); keyboard Tab calls it with play_sound true too (Sys_keyboard.cpp:944). No box, chat or balloon. |
| `panel.chat-opened` | click | action | `{text:game.ChatPanelIsNow}` |  | OpenChatPanel called and substate changes to GamePanel_Chat. Click path plays ButtonClick (2) before; keyboard path calls with play_sound false. No box, chat or balloon. |
| `panel.status-opened` | click | action | `{text:game.StatusPanelIsNow}` |  | OpenStatusPanel called and substate changes to GamePanel_Status. Click path plays ButtonClick (2); keyboard path silent. No box, chat or balloon. |
| `panel.help-opened` | click | action | `{text:game.GameHelp}` |  | OpenHelpPanel called and substate changes to GamePanel_Help (if already Help it reloads index without a message). Click path plays ButtonClick (2); no box, chat or balloon. |
| `panel.playerlist-opened` | server | action | `{text:game.OnlinePlayerlistPanelIs}` |  | Server sends the online player list (OP_PLAYERS result), ParseOnlinePlayers opens the panel in steerable state. No sound; no box/chat/balloon. |
| `chat.rate-limit` | key | warning | `{text:game.WaitMinuteBeforeTalking}` |  | Enter/chat send (including Ctrl+V paste) while chat_message_count has reached MAX_RECENT_CHAT_MESSAGES; IsChatAllowed refuses. No sound, box, chat or balloon. |
| `chat.global-rate-limit` | key | warning | `{text:game.WaitMinuteBeforeUsing}` |  | Sending global chat while global_message_count reached MAX_RECENT_GLOBAL_MESSAGES. No sound; no chat line added. |
| `chat.restricted-global` | key | warning | `{text:game.YouCannotUseGlobal}` |  | DrawChatModeIcon runs on chat text update and finds leading ~ on restricted_map_id; clears the chat edit and mode stays 0. No sound, box or chat; no balloon. |
| `chat.empty-message` | key | warning | `{text:game.YourMindPreventsYou}` |  | Enter in chat when the message after optional drunk transform and censor is empty; used by every command prefix branch that finds Length() < 1. No sound, no chat line/balloon/box. |
| `chat.bad-private` | key | warning | `{text:game.InvalidInputTryUse}` |  | Enter in private message outside private tabs: text starts ! but there is no space after at least 3-char prefix (Pos(" ")<3 or no space). No sound, no chat line/balloon/box. |
| `server.action-rate-limit` | server | warning | `{text:game.WaitMinuteBeforeTalking}` |  | Server OP_ATTACK AC_ERROR or OP_MAGIC AC_ERROR. No sound, box, chat or balloon. |
| `chat.muted` | server | action | `5 {text:game.MinutesMuted}` | fixed | Server OP_CHAT AC_HIT while chat not locked; adds local system chat line [Server] + muted + capitalized packet, sets status action, locks chat input (LockChatInput). No sound; chat line yes; no box/balloon. |
| `time.idle-warning` | time | button | `{text:game.YouHaveBeenIdle}` |  | Game tick while ScreenMode_Game, idle_ticks >= 15000, idle disconnect enabled and idle_ticks % 500 == 0. No sound at this call (logout later plays DialogButtonClick at 17500). |
| `time.idle-move` | time | button | `{text:game.StartMovingYourCharacter}` |  | Same idle condition at idle_ticks % 500 == 30. No sound; no box/chat/balloon. |
| `attack.no-arrows` | map | warning | `{text:game.YouHaveNoArrows}` |  | Attack attempt while not action-blocked/walking/casting/attacking/sitting: equipped_weapon subtype 1 and equipped_shield subtype != 2. Plays SfxSound_NoArrows (37). No box/chat/balloon. |
| `warp.level-too-low` | map | warning | `{text:game.YouAreNotReady} - LVL {message.warp_level}` |  | Moving onto warp tile (level requirement > player level): Walk tries four directions, PathFinder follows path; blocks actions briefly. No sound; no box/chat/balloon. |
| `chest.locked` | map | warning | `{text:game.ChestIsLocked2} - {message.key_name}` |  | Chest tile opened from Walk (TryOpenChest): chest key > 0 and inventory !HasKey(key). Shows DialogText_ChestLocked small box; plays SfxSound_Locked (25). No chat/balloon. |
| `door.locked` | map | warning | `{text:game.DoorIsLocked2} - {message.key_name}` |  | Door tile opened from Walk (TryOpenDoor): door key > 0 and inventory !HasKey(key). Shows DialogText_DoorLocked small box; plays SfxSound_Locked (25). No chat/balloon. |
| `door.locked-server` | server | warning | `{text:game.DoorIsLocked2} - {message.key_name}` |  | Server OP_DOOR AC_CLOSE: shows DialogText_DoorLocked small box; plays SfxSound_Locked (25). No chat/balloon. |
| `chest.locked-server` | server | warning | `{text:game.ChestIsLocked2} - {message.key_name}` |  | Server OP_CHEST AC_CLOSE with key id field: shows DialogText_ChestLocked small box. Plays SfxSound_Select (4) at 4207 before branch, not Locked. No chat/balloon. |
| `chest.broken` | server | warning | `{text:game.ChestSeemsBroken}` |  | Server OP_CHEST AC_CLOSE with packet shorter than 2: shows DialogText_ChestBroken small box; SfxSound_Select (4) played at 4207. No chat/balloon. |
| `chest.full` | server | warning | `{text:game.ChestIsFullItem}` |  | Server OP_CHEST AC_HIT (chest placement refused). No sound, box, chat or balloon. |
| `chest.opened` | server | action | `{text:game.YouOpenedChest2} {text:game.DragAndDropItems}` |  | Server OP_CHEST AC_OPEN: opens chest window; plays SfxSound_Select (4). No box/chat/balloon. |
| `arena.spot-warning` | map | warning | `{text:game.DoNotBlockArena}` |  | Game Tick with spot_countdown decremented to 80, 70, 60, 50 or 40 while player still at spot x,y (started by arena launch notice on/near TileSpec_CountdownSpot). Plays SfxSound_Countdown (34) at each; at count 70 also speech balloon MoveAwayFromPlace to self; no chat/box. |
| `walk.blocked-player` | map | action | `{text:game.KeepMovingIntoPlayer}` |  | Walking into same blocking player for blocked_ticks == 4. No sound at 4; at >42 ghost-walk plays SfxSound_GhostWalk (30). No box/chat/balloon. |
| `item.pickup-protected-by` | map | information | `{text:game.ThisItemIsProtectedBy} {message.player_name}` |  | Left click ground item within reach, inventory has room and weight fits, owner_id > PlayerId_Unset and not own player, owner name non-empty. No sound at click message (success sends pickup). No box/chat/balloon. |
| `item.pickup-protected` | map | information | `{text:game.ThisItemIsProtected}` |  | Same as above but owner name empty. No sound, box, chat or balloon. |
| `item.protected-server` | server | information | `{text:game.ThisItemIsProtected}` |  | Server OP_ITEM AC_HIT. No sound, box, chat or balloon. |
| `item.pickup-too-heavy` | map | warning | `{text:game.ItsTooHeavyYou}` |  | Left click ground item within reach, inventory has room, but weight + item weight > max_weight. No sound, box, chat or balloon. |
| `item.pickup-no-room` | map | information | `{text:game.YouCouldNotPick}` |  | Left click ground item within reach but inventory HasRoomForItem false. No sound, box, chat or balloon. |
| `npc.name-click` | map | npc | `{message.npc_name}` |  | Left click passive/aggressive/monster NPC while not adjacent (no attack direction); category is Npc. No sound, box, chat or balloon. |
| `spell.cannot-target-npc` | map | warning | `{text:game.YouCannotAttackThis}` |  | Spell awaiting target, click hits an NPC whose npc_type is not Passive or Aggressive while targeting; also clears spell selection after the loops. No sound, box, chat or balloon. |
| `combat.unable-to-attack` | server | warning | `{text:game.UnableToAttackThis}` |  | Server OP_M_NPC / OP_NPC result field == 2 on player attack/spell. No sound, box, chat or balloon. |
| `map.drop-out-of-range` | map | warning | `{text:game.OutOfDropRange}` |  | Dropped inventory item released/clicked on map outside IsWithinReach; also adds system chat line ChatIcon_OutOfRange with same text. No sound, box or balloon. |
| `player.menu-opened` | click | action | `{text:game.MenuBelongsToPlayer} {message.player_name}` |  | Right click another player figure with hover_label_shown; opens player menu; SfxSound_DialogButtonClick (3). No box/chat/balloon. |
| `player.paperdoll-opened` | click | action | `{message.player_name} {text:game.PaperdollIsNowViewed}` |  | Player menu option 0 chosen: requests paperdoll, closes menu; SfxSound_DialogButtonClick (3) before option handling. No box/chat/balloon. |
| `player.book-opened` | click | action | `{message.player_name} {text:game.BookIsNowViewed}` |  | Player menu option 1 chosen: requests book, closes menu; SfxSound_DialogButtonClick (3). No box/chat/balloon. |
| `item.picked-up` | server | information | `{text:game.YouPickedUp} {message.item_amount} {message.item_name}` |  | Server OP_ITEM AC_PICKUP: status + system chat line same text; no sound at packet in code; no box/balloon. |
| `item.dropped` | server | information | `{text:game.YouDropped} {message.item_amount} {message.item_name}` |  | Server OP_ITEM AC_DROP when amount before drop > remaining: status + system chat same text; no sound/box/balloon. |
| `item.junked` | server | information | `{text:game.YouJunked} {message.item_amount} {message.item_name}` |  | Server OP_ITEM AC_JUNK when amount before junk > remaining: status + system chat same text; no sound/box/balloon. |
| `item.drunk` | server | warning | `{text:game.YouFeelDrunk}` |  | Server OP_ITEM AC_USE with use_effect Alcohol: sets drunk time; suppresses inventory hover 2 ticks; no sound/box/chat/balloon. |
| `item.title-obtained` | server | information | `You obtained a new title!` | fixed | Server OP_ITEM AC_USE with use_effect TitleCertificate; plays SfxSound_TitleGranted (66). No box/chat/balloon. |
| `experience.gained` | server | information | `{text:game.YouGained} {message.experience_gained} EXP` |  | Server item ExpReward/OP_M_NPC kill/OP_NPC kill/OP_GROUP shared experience adds EXP: status + system chat same text; no sound/box/balloon. For item reward SuppressHoverMessage delays inventory hover. |
| `captcha.reward` | server | warning | `You earned {message.captcha_reward} exp for solving the captcha challenge.` | fixed | Server OP_CAPTCHA AC_CLOSE: plays SfxSound_Accept (17), closes captcha window, status; no box/chat/balloon. |
| `captcha.empty` | click | warning | `Please enter the 5 characters of the captcha.` | fixed | Captcha Submit (click OK or Enter) with fewer than 5 characters; plays SfxSound_Blocked (51); no box/chat/balloon. |
| `captcha.wrong` | click | warning | `Wrong captcha answer, please try again.` | fixed | Captcha Submit with wrong shifted answer: clears answer edit; sound Blocked (51) when misses <4, Failed (53) on fifth miss; local answer regenerates/requests new captcha; no box/chat/balloon. |
| `hotkeys.drop-invalid` | click | warning | `The dragged item does not have a valid hotkey usage` | fixed | Item dropped on hotkey bar whose type is not a hotkey type (Heal..ExpReward, Weapon..Shield, EffectPotion..Buff or VisualDocument); no slot stored. No sound/box/chat/balloon. |
| `hotkeys.drag-hint` | click | button | `Right click on a hotkey to delete it.` | fixed | Left click filled hotkey slot (slot id>0): plays ItemPickup (20) and returns without starting window drag. No box/chat/balloon. |
| `hotkeys.item-missing` | key | hotkey | `You do not have {message.item_name}` | fixed | F-key/Shift/Alt hotkey slot kind 1 whose item is not in inventory; no sound/box/chat/balloon. |
| `hotkeys.spell-missing` | key | hotkey | `You did not learned {message.spell_name}` | fixed | F-key/Shift/Alt hotkey slot kind 2 whose spell is not known; no sound/box/chat/balloon. |
| `inventory.no-need-action` | click | action | `There was no need to use {message.item_name}` | fixed | UseItem(category=2) from inventory click/double click: HairTool already current style (notifications NoEffect) or Heal when health/mana full (notifications NoEffect). SuppressHoverMessage 2 ticks; FinishUse negative no sound; no box/chat/balloon. |
| `inventory.no-need-hotkey` | key | hotkey | `There was no need to use {message.item_name}` | fixed | Same UseItem(category=9) called by hotkey F-key; category label Hotkey. No sound; SuppressHoverMessage; no box/chat/balloon. |
| `inventory.transformation-aborted` | click | information | `The transformation aborted.` | fixed | UseItem type Transformation while current skin equals item spec_value; RefuseUse(-10,55) plays sound 55 (SfxSound_MagicShield); SuppressHoverMessage; no box/chat/balloon. |
| `inventory.already-learned` | click | information | `You already learned this skill.` | fixed | UseItem type SkillBook and spells HasSpell(spec_value); RefuseUse(-10,55) plays sound 55; SuppressHoverMessage; no box/chat/balloon. |
| `inventory.teleport-refused-action` | click | action | `{text:game.NothingHappened}` |  | UseItem(category=2) type Teleport on restricted map (item_use_restricted) or IsActionBlocked; FinishUse(-20) silent; SuppressHoverMessage. No box/chat/balloon. |
| `inventory.teleport-refused-hotkey` | key | hotkey | `{text:game.NothingHappened}` |  | Same via UseItem(category=9) hotkey; category Hotkey; no sound; SuppressHoverMessage; no box/chat/balloon. |
| `inventory.class-required` | click | information | `{text:game.ThisItemCanOnly}{message.class_name}` | hold | UseItem wearable with required_class not descendant of player class; plays sound 54 (SfxSound_CommandError) after message; HoldStatusMessages after call (hold); SuppressHoverMessage; no box/chat/balloon. |
| `paperdoll.drop-class-required` | click | information | `{text:game.ThisItemCanOnly}{message.class_name}` |  | Dropping inventory item onto own paperdoll: item required_class not descendant of player class; plays SfxSound_Denied (51); returns before slot/equipment logic; no hold; no box/chat/balloon. |
| `inventory.level-required` | click | information | `{text:game.ThisItemRequires}LVL {message.item_level}` |  | UseItem wearable when required_level > player level; sound 55 (SfxSound_MagicShield); SuppressHoverMessage; no box/chat/balloon. |
| `inventory.stats-required` | click | information | `{text:game.ThisItemRequires}{message.required_stats}` |  | UseItem wearable when any required stat > player stat; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| `inventory.cannot-remove` | click | warning | `{text:game.CouldNotRemoveItem}` |  | UseItem weapon/shield occupied slot and inventory !HasRoomForItem(equipped) -> plays Blocked (52) and falls through (Ctrl_inventory 380/407); paperdoll left click no room -> Blocked (52) (641); paperdoll right click no room -> Blocked (52) (760). No box/chat/balloon. |
| `inventory.hotswap-unsupported-weapon` | click | warning | `This server not (yet) support item-hotswap, please unequip the equiped weapon first.` | fixed, hold | UseItem Weapon while slot occupied, inventory has room, !hotswap_supported && equip_pending; HoldStatusMessages after call; RefuseUse(-10,55) sound 55; returns. No box/chat/balloon. |
| `inventory.hotswap-unsupported-shield` | click | warning | `This server not (yet) support item-hotswap, please unequip the equiped shield first.` | fixed, hold | UseItem Shield same condition with shield slot; HoldStatusMessages after; RefuseUse(-10,55) sound 55; no box/chat/balloon. |
| `equipment.armor-wrong-gender` | click | information | `{text:game.ThisArmorDoesNot}` |  | UseItem Armor slot empty with gender mismatch (Ctrl_inventory 436: RefuseUse(-11,54) sound 54, SuppressHoverMessage) or drop on paperdoll armor slot empty wrong gender (Ctrl_paperdoll 140: later CommandError 53 and HoldStatusMessages). No box/chat/balloon. |
| `equipment.slot-occupied` | click | information | `{text:game.YouAlreadyHaveItem}` |  | UseItem (columns 444..592) or paperdoll drop (121..230) finds that equipment slot(s) already occupied (for ring/armlet/bracer both sides occupied on paperdoll; inventory uses first empty slot). UseItem plays sound 55 and SuppressHoverMessage; paperdoll drop later plays CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| `paperdoll.cannot-equip` | click | information | `{text:game.YouCannotEquipThis}` |  | Reached in paperdoll drop else-branch only after HoldStatusMessages() on line 240, so ShowStatusMessage returns at once while status_message_hold>0: message is never displayed. Preceded by SfxSound_CommandError (53); item type outside Weapon..Bracer. No box/chat/balloon. |
| `paperdoll.open-inventory-first` | click | warning | `{text:game.OpenYourInventoryFirst}` |  | Left button on own paperdoll while substate != GamePanel_Inventory; no sound, box, chat or balloon. |
| `inventory.item-hover` | hover | item | `{message.item_name}, {message.item_weight} weight, {message.item_total}{message.carried_weight}` |  | New item cell under mouse in inventory grid (hover_col/hover_row changes and hover_message_delay<1): shows item count tooltip; status category Item. No sound; no box/chat/balloon. |
| `locker.item-hover` | hover | locker | `{message.item_name}, {message.item_weight} weight, {message.item_total}{message.carried_weight}` |  | New valid slot under mouse in locker grid (x window+15..250, y+43..243, not dragging, not thumb): shows item count tooltip; category Locker. No sound/box/chat/balloon. |
| `inventory.no-gold` | click | information | `{text:game.YouHaveNoMore} {message.gold_name}` |  | Dragging gold (item id 1) with drop/junk amount <2 and GetItemAmount(1)==0: clicking drop/junk button or releasing on map. No sound, box, chat or balloon. |
| `inventory.drop-button-hover` | hover | button | `{text:game.DragItemToThis}` |  | Mouse enters x 561..584, y 395..418 and not dragging_from_paperdoll; flag guard. No sound/box/chat/balloon. |
| `inventory.junk-button-hover` | hover | button | `{text:game.DragItemToThisButton}` |  | Mouse enters x 561..584, y 423..446 and not dragging_from_paperdoll; flag guard. No sound/box/chat/balloon. |
| `container.too-heavy` | click | warning | `{text:game.ItsTooHeavyYou}` |  | Right click item in chest/locker at row whose weight plus carried > max_weight; also shows small Warning box with same text. No sound, chat or balloon. |
| `container.cannot-pick` | click | information | `{text:game.YouCouldNotPick}` |  | Right click item in chest/locker row when inventory HasRoomForItem false; shows small Warning box with same text. No sound, chat or balloon. |
| `inventory.no-space` | click | warning | `{text:game.YouHaveNotEnough}` |  | Transaction/buy/craft cannot fit inventory: shop Buy row TestAddItem false, crafter ConfirmCraft TestAddItem false, trade Agree CanFitTradeItems false, message-box TradeAgree/BuyItem confirm TestAddItem false. All also show small Warning box with same text, set edits caret false (except crafter sets caret false); no sound/chat/balloon. |
| `trade.too-heavy` | click | warning | `{text:game.YouCannotCarryEnough}` |  | Weight check fails: accept trade when weight >= max (Sys_mouse 899), TradeAgree precheck? no 899 accept; BuyItem confirm weight >= max (979), player-menu trade request weight >= max (2870), shop Buy row weight >= max (Ctrl_shop 333). Shows small Warning box same text and caret false; no sound/chat/balloon. |
| `shop.row-hover` | hover | information | `{message.item_title}{message.shop_price_part}{message.shop_class_part}{message.shop_weight_part}{message.shop_carried_part}` |  | Mouse moves to a different valid row in shop list (x window+17..252,y+43..243); only Buy/Sell/Craft pages. Shows item tooltip only when x<window+76 on Buy/Craft. No sound/box/chat/balloon. |
| `learn.row-hover` | hover | information | `{message.skill_name\|capitalize} {message.skill_level} LVL, {message.learn_requirements}{message.price} {message.gold_name}, {message.class_name}` |  | Mouse moves to a different valid offered row on SkillList page; shows skill tooltip when x<window+76. No sound/box/chat/balloon. |
| `skills.row-hover-spell` | hover | spell | `{message.skill_name}` |  | New skill-grid slot under mouse with hover_message_delay<1; skill category 0 maps to StatusCategory_Spell. No sound/box/chat/balloon. |
| `skills.row-hover-skill` | hover | skill | `{message.skill_name}` |  | Same with skill category 1 maps to StatusCategory_Skill. No sound/box/chat/balloon. |
| `spells.row-hover-spell` | hover | spell | `{message.spell_name}` |  | New spell-grid slot under mouse with hover_message_delay<1; spell category 0 maps to StatusCategory_Spell; shows spell tooltip. No sound/box/chat/balloon. |
| `spells.row-hover-skill` | hover | skill | `{message.spell_name}` |  | Same with category 1 maps to StatusCategory_Skill; shows spell tooltip. No sound/box/chat/balloon. |
| `spells.hotkey-empty` | key | warning | `{text:game.NothingWasSelectedNo}` |  | F1..F8 (with hotkey slot empty under Verity fix FkeySpellFallback) calls UseSlot; no spell at that grid col/row; clears selection. Trigger is key. No sound/box/chat/balloon. |
| `spells.not-held` | click | warning | `{text:game.NothingWasSelectedNo}` |  | UseSpell for spell not present in spells grid (clicked_col <0): shows notification NotHeld; plays SfxSound_Denied (51). Trigger click (or key via hotkey F-key). No box/chat/balloon. |
| `spells.no-mana` | click | warning | `{text:game.YouAreExhaustedNo}` |  | UseSpell when spell tp_cost > status.mana: notification NoMana; plays SfxSound_Exhausted (65). Trigger click or key via hotkey. No box/chat/balloon. |
| `spells.selected-spell` | click | spell | `{message.spell_name} {text:game.WasSelected}` |  | UseSpell with target_type 0 or 2 (self/any) and spell category 0: sets awaiting target, plays SfxSound_Select (4). Trigger click or key via hotkey. No box/chat/balloon. |
| `spells.selected-skill` | click | skill | `{message.spell_name} {text:game.WasSelected}` |  | Same with spell category 1 -> StatusCategory_Skill. No box/chat/balloon. |
| `spells.group-required` | click | information | `{text:game.SelectedItemOnlyWorks}` |  | UseSpell target_type == 3 (group) and group.members.size() <= 1. No sound; no box/chat/balloon. |
| `bank.cannot-deposit` | click | warning | `{text:dialog.CouldNotDeposit.body}` |  | Bank deposit row click or drop gold on bank area when carried gold (amount id 1) == 0; also shows DialogText_CouldNotDeposit small box. No sound/chat/balloon. |
| `bank.cannot-withdraw` | click | warning | `{text:dialog.CouldNotWithdraw.body}` |  | Bank withdraw row click when bank_gold == 0; also shows DialogText_CouldNotWithdraw small box. No sound/chat/balloon. |
| `locker.full` | server | warning | `{message.locker_full_text}` |  | Server OP_LOCKER AC_HIT, capacity 5*field+25 substituted in DialogText_LockerFullHold body; also shows small box with title + substituted body. No sound/chat/balloon. |
| `locker.capacity-upgraded` | server | information | `{text:game.YourLockerCapacityIs}` |  | Server OP_LOCKER AC_BUY; adds system chat line same text; plays SfxSound_BuySell (26); no box/balloon. |
| `locker.opened` | server | action | `{text:game.YouOpenedYourLocker} {text:game.DragAndDropItems}` |  | Server OP_LOCKER AC_OPEN (packet length >1); opens locker; plays SfxSound_Select (4); no box/chat/balloon. |
| `social.friend-added` | click | action | `{message.player_name} {text:game.WillBeYourFriend}` |  | Input box AddFriend confirmed with name length >=4: AddFriend called, closes input (except message box if shorter); no sound at status. No box/chat/balloon. |
| `social.ignore-added` | click | action | `{message.player_name} {text:game.WillBeIgnordedRemove}` |  | Input box AddIgnore confirmed length >=4; no sound; no box/chat/balloon. |
| `social.friend-toggle` | click | action | `{message.player_name} {text:game.WillBeYourFriend}` |  | Player menu option 6 ToggleFriend; always shows same "will be your friend" text even if it removed an existing friend (bug). SfxSound_DialogButtonClick (3) before option handling; no box/chat/balloon. |
| `social.ignore-toggle` | click | action | `{message.player_name} {text:game.WillBeIgnordedRemove}` |  | Player menu option 7 ToggleIgnore; always shows same ignore text even if removed; SfxSound_DialogButtonClick (3); no box/chat/balloon. |
| `social.friend-list-opened` | click | action | `{text:game.FriendList} {text:game.UseRightMouseClick}` |  | Friends button click at x598..615,y310..330 while social closed: plays ButtonClick (2), opens social window on friends page, requests online names. No box/chat/balloon. |
| `social.ignore-list-opened` | click | action | `{text:game.IgnoreList} {text:game.UseRightMouseClick}` |  | Ignore button click x616..633,y310..330 while social closed: plays ButtonClick (2), opens social on ignore page. No box/chat/balloon. |
| `trade.requested` | click | action | `{text:game.RequestedToTrade}` |  | Player menu option 4 trade request when map not restricted and weight < max and invite cooldown not cooling; sets cooldown 300, requests trade. SfxSound_DialogButtonClick (3) at menu start; no box/chat/balloon. |
| `trade.request-cooldown` | click | action | `{text:game.YouRecentlyRequestedAnotherTrade}` |  | Player menu option 4 trade request during invite cooldown: closes menu, shows small box title DialogText_TradeWarning body text, adds system chat error same text, status Action; SfxSound_DialogButtonClick (3). No balloon. |
| `trade.both-need-items` | click | warning | `{text:game.BothPlayersNeedTo}` |  | Trade Agree button clicked while either partner_items or own_items is empty: shows small Warning box same text; no sound/chat/balloon. |
| `trade.offer-changed` | server | warning | `{text:game.OtherPlayerChangedHis}` |  | Server OP_TRADE AC_RESULT or AC_CAST while trade_locked or AC_CAST: shows small box DialogText_TradeAborted; no sound/chat/balloon. |
| `trade.partner-accepted` | server | action | `{text:game.OtherPlayerAcceptDeal}` |  | Server OP_TRADE AC_UPDATE agrees == 1 while trade visible and id matches own/partner; sets partner status Agree; plays SfxSound_Accept (17). No box/chat/balloon. |
| `trade.partner-canceled` | server | action | `{text:game.OtherPlayerCanceledDeal}` |  | Server OP_TRADE AC_UPDATE agrees == 0; plays SfxSound_Leave (16). No box/chat/balloon. |
| `trade.aborted-click` | click | action | `{text:game.TradeHasBeenAborted}` |  | Trade Cancel button at x+450..538,y+253..280 when !own_agreed: closes trade, sends trade close, SfxSound_DialogButtonClick (3). No box/chat/balloon. |
| `trade.aborted-server` | server | action | `{text:game.TradeHasBeenAborted}` |  | Server OP_TRADE AC_CLOSE matching visible trade: closes trade, SfxSound_DialogButtonClick (3). No box/chat/balloon. |
| `trade.opened` | server | action | `{text:game.YouAreTradingWith} {message.player_name} {text:game.DragAndDropItems}` |  | Server OP_TRADE AC_OPEN: opens trade window; no sound in this packet branch. No box/chat/balloon. |
| `trade.accepted` | click | action | `{text:game.YouAcceptDeal}` |  | Message box ConfirmAction_TradeAgree OK path when own_items>0, !trade_locked and !IsAcceptDelayed and CanFitTradeItems true: sets own agreed, sends TradeAgree, SfxSound_Accept (17). No box/chat/balloon. |
| `trade.canceled` | click | action | `{text:game.YouCanceledDeal}` |  | Trade Cancel button when own_agreed true: clears agreement, sends disagree, SfxSound_Leave (16). No box/chat/balloon. |
| `party.join-requested` | click | action | `{text:game.RequestedToJoinParty}` |  | Player menu option 2 join party when not cooling down and target not already in group: sets cooldown 200, sends RequestPartyJoin. SfxSound_DialogButtonClick (3) at menu start; no box/chat/balloon. |
| `party.invited` | click | action | `{message.player_name} {text:game.IsInvitedToParty}` |  | Player menu option 3 invite when not cooling down and target not already in group: sets cooldown 300, sends RequestPartyInvite. SfxSound_DialogButtonClick (3); no box/chat/balloon. |
| `party.already-in-yours` | click | warning | `{message.player_name} {text:game.IsAlreadyInYour}` |  | Player menu option 2 or 3 when target is already in group: also adds system chat error line same text. SfxSound_DialogButtonClick (3); no box/balloon. |
| `party.join-cooldown` | click | warning | `{text:game.YouRecentlyRequestedAnother}` |  | Player menu option 2 join party during invite cooldown: closes menu, adds system chat error line same text, status Warning. SfxSound_DialogButtonClick (3); no box/balloon. |
| `party.invite-cooldown` | click | action | `{text:game.YouRecentlyRequestedAnother}` |  | Player menu option 3 invite during invite cooldown: closes menu, adds system chat error line same text, but status Action (not Warning). SfxSound_DialogButtonClick (3); no box/balloon. |
| `party.reply-already-in-another` | server | warning | `{message.player_name} {text:game.IsAlreadyInAnother}` |  | Server OP_GROUP AC_RESULT party_reply_kind == 0: adds system chat error line same text. No sound/box/balloon. |
| `party.reply-already-in-yours` | server | warning | `{message.player_name} {text:game.IsAlreadyInYour}` |  | Server OP_GROUP AC_RESULT party_reply_kind == 1: adds system chat error line same text. No sound/box/balloon. |
| `party.full` | server | warning | `{text:game.GroupIsFull}` |  | Server OP_GROUP AC_RESULT party_reply_kind == 2: adds system chat error line same text. No sound/box/balloon. |
| `party.member-left` | server | information | `{message.player_name} {text:game.LeftParty}` |  | Server OP_GROUP AC_DELETE with non-empty member name: adds system chat line same text, plays SfxSound_Leave (16). No box/balloon. |
| `party.member-joined` | server | information | `{message.player_name} {text:game.JoinedYourParty}` |  | Server OP_GROUP AC_ADD: adds system chat line same text. No sound/box/balloon. |
| `party.joined` | server | information | `{text:game.YouJoinedParty}` |  | Server OP_GROUP AC_NEW: adds system chat line same text, plays SfxSound_Accept (17). No box/balloon. |
| `jukebox.viewed` | server | information | `{text:game.JukeboxIsNowViewed}` |  | Server OP_MUSIC AC_OPEN: opens jukebox window; no sound in branch. No box/chat/balloon. |
| `message-board.opened` | server | action | `{text:game.TownBoardIsNow}` |  | Server OP_MSGBOARD AC_OPEN: opens message board window; no sound in branch. No box/chat/balloon. |
| `server.welcome-notice` | server | warning | `{text:dialog.WarningKeep.body}` |  | Server OP_PLAY welcome enter game: adds system chat map-entered/global server rules lines before; if welcome_notice_pending shows small box DialogText_SafetyCommentOnceAdmins; no sound/balloon. |
| `server.notice` | server | warning | `{message.notice_text}` |  | Server OP_SYSTEM AC_OPEN: adds system chat line same text with ChatIcon_SystemNotice. No sound/box/balloon. |
| `server.reboot` | server | warning | `{text:game.RebootSequenceStartedServer}` |  | Server OP_SYSTEM AC_CLOSE while ScreenMode_Game: adds local/global/system chat lines RebootSequenceStartedServer; shows small box title Server body ServerSystemIsRebooting; plays SfxSound_Disconnect (7). |
| `shop.sold` | server | information | `{text:game.YouSold} {message.item_amount} {message.item_name}` |  | Server OP_SHOP AC_SELL: adds system chat line same text, plays SfxSound_BuySell (26); no box/balloon. |
| `shop.bought` | server | information | `{text:game.YouBought} {message.item_amount} {message.item_name}` |  | Server OP_SHOP AC_BUY: adds system chat line same text, plays SfxSound_BuySell (26); no box/balloon. |
| `paperdoll.slot-hat` | hover | information | `{text:game.HatEquipment}{message.paperdoll_item_part}` |  | Mouse enters head slot x+86..141, y+19..72 (and !dragging_from_paperdoll) and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-necklace` | hover | information | `{text:game.NecklaceEquipment}{message.paperdoll_item_part}` |  | Mouse enters necklace slot x+151..206, y+50..72 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-weapon` | hover | information | `{text:game.WeaponEquipment}{message.paperdoll_item_part}` |  | Mouse enters weapon slot x+21..76, y+81..178 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-armor` | hover | information | `{text:game.ArmorEquipment}{message.paperdoll_item_part}` |  | Mouse enters armor slot x+86..141, y+81..178 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-shield` | hover | information | `{text:game.ShieldEquipment}{message.paperdoll_item_part}` |  | Mouse enters shield slot x+151..206, y+81..178 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-gloves` | hover | information | `{text:game.GlovesEquipment}{message.paperdoll_item_part}` |  | Mouse enters gloves slot x+21..76, y+187..240 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-belt` | hover | information | `{text:game.BeltEquipment}{message.paperdoll_item_part}` |  | Mouse enters belt slot x+86..141, y+187..209 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-ring` | hover | information | `{text:game.RingEquipment}{message.paperdoll_item_part}` |  | Mouse enters ring1 slot x+151..173 or ring2 slot x+184..206, y+187..209 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-boots` | hover | information | `{text:game.BootsEquipment}{message.paperdoll_item_part}` |  | Mouse enters boots slot x+86..141, y+218..271 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-armlet` | hover | information | `{text:game.ArmletEquipment}{message.paperdoll_item_part}` |  | Mouse enters armlet1 slot x+151..173 or armlet2 slot x+184..206, y+218..240 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-bracer` | hover | information | `{text:game.BracerEquipment}{message.paperdoll_item_part}` |  | Mouse enters bracer1 slot x+151..173 or bracer2 slot x+184..206, y+249..271 and hovered_slot changes; shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |
| `paperdoll.slot-miscellaneous` | hover | information | `{text:game.MiscellaneousEquipment}{message.paperdoll_item_part}` |  | Mouse enters accessory slot x+54..76, y+249..271 and hovered_slot changes; ShowSlotInfo is called with raw text id 76 (GameText_MiscellaneousEquipment); shows item tooltip when item_id>0 and appends paperdoll_item_part. No sound/box/chat/balloon. |

## 4. Coverage table: every `ShowStatusMessage` call

Line numbers are from the 0.3.29K source. `Key(s)` lists the message entries for the call; dynamic
category calls list both resolved category variants. The last column repeats or specialises the
condition, sound and accompanying chat line / box / balloon. A dash means the key note already
contains the whole condition and no site-specific variation exists.

| # | Call | Key(s) | Trigger / category | Condition, sound and companions |
|---:|---|---|---|---|
| 1 | `Animationprotector.cpp:397` | `chat.rate-limit` | key / warning | Enter/chat send (including Ctrl+V paste) while chat_message_count has reached MAX_RECENT_CHAT_MESSAGES; IsChatAllowed refuses. No sound, box, chat or balloon. |
| 2 | `Animationprotector.cpp:409` | `chat.global-rate-limit` | key / warning | Sending global chat while global_message_count reached MAX_RECENT_GLOBAL_MESSAGES. No sound; no chat line added. |
| 3 | `Ctrl_bank.cpp:78` | `bank.cannot-deposit` | click / warning | Bank deposit row click or drop gold on bank area when carried gold (amount id 1) == 0; also shows DialogText_CouldNotDeposit small box. No sound/chat/balloon. |
| 4 | `Ctrl_bank.cpp:100` | `bank.cannot-withdraw` | click / warning | Bank withdraw row click when bank_gold == 0; also shows DialogText_CouldNotWithdraw small box. No sound/chat/balloon. |
| 5 | `Ctrl_captcha.cpp:174` | `captcha.empty` | click / warning | Captcha Submit (click OK or Enter) with fewer than 5 characters; plays SfxSound_Blocked (51); no box/chat/balloon. |
| 6 | `Ctrl_captcha.cpp:214` | `captcha.wrong` | click / warning | Captcha Submit with wrong shifted answer: clears answer edit; sound Blocked (51) when misses <4, Failed (53) on fifth miss; local answer regenerates/requests new captcha; no box/chat/balloon. |
| 7 | `Ctrl_chest.cpp:94` | `container.too-heavy` | click / warning | Right click item in chest/locker at row whose weight plus carried > max_weight; also shows small Warning box with same text. No sound, chat or balloon. |
| 8 | `Ctrl_chest.cpp:103` | `container.cannot-pick` | click / information | Right click item in chest/locker row when inventory HasRoomForItem false; shows small Warning box with same text. No sound, chat or balloon. |
| 9 | `Ctrl_crafter.cpp:188` | `inventory.no-space` | click / warning | Transaction/buy/craft cannot fit inventory: shop Buy row TestAddItem false, crafter ConfirmCraft TestAddItem false, trade Agree CanFitTradeItems false, message-box TradeAgree/BuyItem confirm TestAddItem false. All also show small Warning box with same text, set edits caret false (except crafter sets caret false); no sound/chat/balloon. |
| 10 | `Ctrl_game.cpp:214` | `attack.no-arrows` | map / warning | Attack attempt while not action-blocked/walking/casting/attacking/sitting: equipped_weapon subtype 1 and equipped_shield subtype != 2. Plays SfxSound_NoArrows (37). No box/chat/balloon. |
| 11 | `Ctrl_game.cpp:383` | `warp.level-too-low` | map / warning | Walk left into warp tile with warp level > player level; BlockActionsBriefly; no sound/box/chat/balloon. |
| 12 | `Ctrl_game.cpp:482` | `warp.level-too-low` | map / warning | Walk up into warp tile with warp level > player level; BlockActionsBriefly; no sound/box/chat/balloon. |
| 13 | `Ctrl_game.cpp:581` | `warp.level-too-low` | map / warning | Walk right into warp tile with warp level > player level; BlockActionsBriefly; no sound/box/chat/balloon. |
| 14 | `Ctrl_game.cpp:681` | `warp.level-too-low` | map / warning | Walk down into warp tile with warp level > player level; BlockActionsBriefly; no sound/box/chat/balloon. |
| 15 | `Ctrl_game.cpp:1525` | `chest.locked` | map / warning | Walk into chest tile (TryOpenChest): key id > 0 and inventory lacks key; box DialogText_ChestLocked; plays Locked (25); no chat/balloon. |
| 16 | `Ctrl_game.cpp:1557` | `door.locked` | map / warning | Walk into door tile (TryOpenDoor): key id > 0 and inventory lacks key; box DialogText_DoorLocked; plays Locked (25); no chat/balloon. |
| 17 | `Ctrl_game.cpp:1593` | `time.idle-warning` | time / button | Game tick while ScreenMode_Game, idle_ticks >= 15000, idle disconnect enabled and idle_ticks % 500 == 0. No sound at this call (logout later plays DialogButtonClick at 17500). |
| 18 | `Ctrl_game.cpp:1596` | `time.idle-move` | time / button | Same idle condition at idle_ticks % 500 == 30. No sound; no box/chat/balloon. |
| 19 | `Ctrl_game.cpp:1620` | `arena.spot-warning` | map / warning | Game Tick with spot_countdown decremented to 80, 70, 60, 50 or 40 while player still at spot x,y (started by arena launch notice on/near TileSpec_CountdownSpot). Plays SfxSound_Countdown (34) at each; at count 70 also speech balloon MoveAwayFromPlace to self; no chat/box. |
| 20 | `Ctrl_game.cpp:1634` | `walk.blocked-player` | map / action | Walking into same blocking player for blocked_ticks == 4. No sound at 4; at >42 ghost-walk plays SfxSound_GhostWalk (30). No box/chat/balloon. |
| 21 | `Ctrl_hotkeys.cpp:45` | `hotkeys.drop-invalid` | click / warning | Item dropped on hotkey bar whose type is not a hotkey type (Heal..ExpReward, Weapon..Shield, EffectPotion..Buff or VisualDocument); no slot stored. No sound/box/chat/balloon. |
| 22 | `Ctrl_hotkeys.cpp:128` | `hotkeys.drag-hint` | click / button | Left click filled hotkey slot (slot id>0): plays ItemPickup (20) and returns without starting window drag. No box/chat/balloon. |
| 23 | `Ctrl_hotkeys.cpp:320` | `hotkeys.item-missing` | key / hotkey | F-key/Shift/Alt hotkey slot kind 1 whose item is not in inventory; no sound/box/chat/balloon. |
| 24 | `Ctrl_hotkeys.cpp:330` | `hotkeys.spell-missing` | key / hotkey | F-key/Shift/Alt hotkey slot kind 2 whose spell is not known; no sound/box/chat/balloon. |
| 25 | `Ctrl_interface.cpp:290` | `hud.exit-hover` | hover / button | Mouse enters x 594..623, y 333..349 (inclusive y >332 && <350) while corner_button_hover is false. No sound, box, chat or balloon. |
| 26 | `Ctrl_interface.cpp:321` | `hud.minimap-hover` | hover / button | Mouse enters x 62..98, y 330..348 while the corresponding hover flag is false; flag names in Ctrl_interface are shifted (see Differences). No sound, box, chat or balloon. |
| 27 | `Ctrl_interface.cpp:335` | `hud.inventory-hover` | hover / button | Mouse enters x 62..98, y 350..368 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| 28 | `Ctrl_interface.cpp:349` | `hud.spells-hover` | hover / button | Mouse enters x 62..98, y 370..388 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| 29 | `Ctrl_interface.cpp:363` | `hud.skills-hover` | hover / button | Mouse enters x 62..98, y 390..408 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| 30 | `Ctrl_interface.cpp:377` | `hud.chat-hover` | hover / button | Mouse enters x 62..98, y 410..428 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| 31 | `Ctrl_interface.cpp:391` | `hud.status-hover` | hover / button | Mouse enters x 62..98, y 430..448 while the corresponding hover flag is false. No sound, box, chat or balloon. |
| 32 | `Ctrl_interface.cpp:419` | `hud.paperdoll-hover` | hover / button | Mouse enters x 590..633, y 350..368 while players_button_hover is false. No sound, box, chat or balloon. |
| 33 | `Ctrl_interface.cpp:433` | `hud.hotkeys-hover` | hover / button | Mouse enters x 590..633, y 370..388 while group_button_hover is false. No sound, box, chat or balloon. |
| 34 | `Ctrl_interface.cpp:447` | `hud.playerlist-hover` | hover / button | Mouse enters x 590..633, y 390..408 while third_right_button_hover is false. No sound, box, chat or balloon. |
| 35 | `Ctrl_interface.cpp:461` | `hud.group-hover` | hover / button | Mouse enters x 590..633, y 410..428 while settings_button_hover is false. No sound, box, chat or balloon. |
| 36 | `Ctrl_interface.cpp:475` | `hud.settings-hover` | hover / button | Mouse enters x 590..633, y 430..448 while help_button_hover is false. No sound, box, chat or balloon. |
| 37 | `Ctrl_interface.cpp:489` | `hud.friends-hover` | hover / button | Mouse enters x 598..615, y 310..330 while friends_button_hover is false. No sound, box, chat or balloon. |
| 38 | `Ctrl_interface.cpp:503` | `hud.ignore-hover` | hover / button | Mouse enters x 616..633, y 310..330 while ignore_button_hover is false. No sound, box, chat or balloon. |
| 39 | `Ctrl_inventory.cpp:232` | `inventory.no-need-action`<br>`inventory.no-need-hotkey` | click / action; key / hotkey | UseItem from inventory click (category 2 = Action) or hotkey (category 9 = Hotkey): HairTool already current style; notification NoEffect; SuppressHoverMessage 2 ticks; FinishUse(-102) silent; no box/chat/balloon. |
| 40 | `Ctrl_inventory.cpp:278` | `inventory.no-need-action`<br>`inventory.no-need-hotkey` | click / action; key / hotkey | UseItem click (Action) or hotkey (Hotkey): Heal item when HP or TP it restores is already full; notification NoEffect; SuppressHoverMessage; FinishUse(-101) silent; no box/chat/balloon. |
| 41 | `Ctrl_inventory.cpp:288` | `inventory.transformation-aborted` | click / information | UseItem type Transformation while current skin equals item spec_value; RefuseUse(-10,55) plays sound 55 (SfxSound_MagicShield); SuppressHoverMessage; no box/chat/balloon. |
| 42 | `Ctrl_inventory.cpp:296` | `inventory.already-learned` | click / information | UseItem type SkillBook and spells HasSpell(spec_value); RefuseUse(-10,55) plays sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 43 | `Ctrl_inventory.cpp:304` | `inventory.teleport-refused-action`<br>`inventory.teleport-refused-hotkey` | click / action; key / hotkey | UseItem click or hotkey: Teleport item on map with item_use_restricted; SuppressHoverMessage; FinishUse(-20) silent; no box/chat/balloon. |
| 44 | `Ctrl_inventory.cpp:311` | `inventory.teleport-refused-action`<br>`inventory.teleport-refused-hotkey` | click / action; key / hotkey | UseItem click or hotkey: Teleport item while map actions are blocked; SuppressHoverMessage; FinishUse(-20) silent; no box/chat/balloon. |
| 45 | `Ctrl_inventory.cpp:331` | `inventory.class-required` | click / information | UseItem wearable with required_class not descendant of player class; plays sound 54 (SfxSound_CommandError) after message; HoldStatusMessages after call (hold); SuppressHoverMessage; no box/chat/balloon. |
| 46 | `Ctrl_inventory.cpp:339` | `inventory.level-required` | click / information | UseItem wearable when required_level > player level; sound 55 (SfxSound_MagicShield); SuppressHoverMessage; no box/chat/balloon. |
| 47 | `Ctrl_inventory.cpp:365` | `inventory.stats-required` | click / information | UseItem wearable when any required stat > player stat; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 48 | `Ctrl_inventory.cpp:380` | `inventory.cannot-remove` | click / warning | UseItem Weapon occupied with no inventory room for the old weapon; plays Blocked (52), then falls through to FinishUse(-1); no box/chat/balloon. |
| 49 | `Ctrl_inventory.cpp:387` | `inventory.hotswap-unsupported-weapon` | click / warning | UseItem Weapon while slot occupied, inventory has room, !hotswap_supported && equip_pending; HoldStatusMessages after call; RefuseUse(-10,55) sound 55; returns. No box/chat/balloon. |
| 50 | `Ctrl_inventory.cpp:407` | `inventory.cannot-remove` | click / warning | UseItem Shield occupied with no inventory room for the old shield; plays Blocked (52), then falls through to FinishUse(-1); no box/chat/balloon. |
| 51 | `Ctrl_inventory.cpp:414` | `inventory.hotswap-unsupported-shield` | click / warning | UseItem Shield same condition with shield slot; HoldStatusMessages after; RefuseUse(-10,55) sound 55; no box/chat/balloon. |
| 52 | `Ctrl_inventory.cpp:436` | `equipment.armor-wrong-gender` | click / information | UseItem Armor slot empty with gender mismatch (Ctrl_inventory 436: RefuseUse(-11,54) sound 54, SuppressHoverMessage) or drop on paperdoll armor slot empty wrong gender (Ctrl_paperdoll 140: later CommandError 53 and HoldStatusMessages). No box/chat/balloon. |
| 53 | `Ctrl_inventory.cpp:444` | `equipment.slot-occupied` | click / information | UseItem Armor slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 54 | `Ctrl_inventory.cpp:459` | `equipment.slot-occupied` | click / information | UseItem Hat slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 55 | `Ctrl_inventory.cpp:474` | `equipment.slot-occupied` | click / information | UseItem Boots slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 56 | `Ctrl_inventory.cpp:489` | `equipment.slot-occupied` | click / information | UseItem Gloves slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 57 | `Ctrl_inventory.cpp:504` | `equipment.slot-occupied` | click / information | UseItem Accessory slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 58 | `Ctrl_inventory.cpp:519` | `equipment.slot-occupied` | click / information | UseItem Belt slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 59 | `Ctrl_inventory.cpp:534` | `equipment.slot-occupied` | click / information | UseItem Necklace slot already occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 60 | `Ctrl_inventory.cpp:554` | `equipment.slot-occupied` | click / information | UseItem Ring when both ring slots are occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 61 | `Ctrl_inventory.cpp:574` | `equipment.slot-occupied` | click / information | UseItem Armlet when both armlet slots are occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 62 | `Ctrl_inventory.cpp:592` | `equipment.slot-occupied` | click / information | UseItem Bracer when both bracer slots are occupied; sound 55; SuppressHoverMessage; no box/chat/balloon. |
| 63 | `Ctrl_inventory.cpp:879` | `inventory.item-hover` | hover / item | New item cell under mouse in inventory grid (hover_col/hover_row changes and hover_message_delay<1): shows item count tooltip; status category Item. No sound; no box/chat/balloon. |
| 64 | `Ctrl_inventory.cpp:975` | `inventory.no-gold` | click / information | Drop button click while dragging gold and GetItemAmount(1)==0; no sound/box/chat/balloon. |
| 65 | `Ctrl_inventory.cpp:1010` | `inventory.no-gold` | click / information | Junk button click while dragging gold and GetItemAmount(1)==0; no sound/box/chat/balloon. |
| 66 | `Ctrl_inventory.cpp:1506` | `inventory.drop-button-hover` | hover / button | Mouse enters x 561..584, y 395..418 and not dragging_from_paperdoll; flag guard. No sound/box/chat/balloon. |
| 67 | `Ctrl_inventory.cpp:1521` | `inventory.junk-button-hover` | hover / button | Mouse enters x 561..584, y 423..446 and not dragging_from_paperdoll; flag guard. No sound/box/chat/balloon. |
| 68 | `Ctrl_learn.cpp:464` | `learn.row-hover` | hover / information | Mouse moves to a different valid offered row on SkillList page; shows skill tooltip when x<window+76. No sound/box/chat/balloon. |
| 69 | `Ctrl_locker.cpp:266` | `container.too-heavy` | click / warning | Right click item in chest/locker at row whose weight plus carried > max_weight; also shows small Warning box with same text. No sound, chat or balloon. |
| 70 | `Ctrl_locker.cpp:275` | `container.cannot-pick` | click / information | Right click item in chest/locker row when inventory HasRoomForItem false; shows small Warning box with same text. No sound, chat or balloon. |
| 71 | `Ctrl_locker.cpp:372` | `locker.item-hover` | hover / locker | New valid slot under mouse in locker grid (x window+15..250, y+43..243, not dragging, not thumb): shows item count tooltip; category Locker. No sound/box/chat/balloon. |
| 72 | `Ctrl_paperdoll.cpp:112` | `paperdoll.drop-class-required` | click / information | Dropping inventory item onto own paperdoll: item required_class not descendant of player class; plays SfxSound_Denied (51); returns before slot/equipment logic; no hold; no box/chat/balloon. |
| 73 | `Ctrl_paperdoll.cpp:121` | `equipment.slot-occupied` | click / information | Drop inventory Weapon on paperdoll; weapon slot occupied; later line239 plays CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 74 | `Ctrl_paperdoll.cpp:129` | `equipment.slot-occupied` | click / information | Drop inventory Shield on paperdoll; shield slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 75 | `Ctrl_paperdoll.cpp:140` | `equipment.armor-wrong-gender` | click / information | Drop Armor on paperdoll armor slot; empty slot but wrong gender; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 76 | `Ctrl_paperdoll.cpp:144` | `equipment.slot-occupied` | click / information | Drop Armor on paperdoll; armor slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 77 | `Ctrl_paperdoll.cpp:152` | `equipment.slot-occupied` | click / information | Drop Hat on paperdoll; hat slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 78 | `Ctrl_paperdoll.cpp:160` | `equipment.slot-occupied` | click / information | Drop Boots on paperdoll; boots slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 79 | `Ctrl_paperdoll.cpp:168` | `equipment.slot-occupied` | click / information | Drop Gloves on paperdoll; gloves slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 80 | `Ctrl_paperdoll.cpp:176` | `equipment.slot-occupied` | click / information | Drop Accessory on paperdoll; accessory slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 81 | `Ctrl_paperdoll.cpp:184` | `equipment.slot-occupied` | click / information | Drop Belt on paperdoll; belt slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 82 | `Ctrl_paperdoll.cpp:192` | `equipment.slot-occupied` | click / information | Drop Necklace on paperdoll; necklace slot occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 83 | `Ctrl_paperdoll.cpp:206` | `equipment.slot-occupied` | click / information | Drop Ring on paperdoll with both ring slots occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 84 | `Ctrl_paperdoll.cpp:218` | `equipment.slot-occupied` | click / information | Drop Armlet on paperdoll with both armlet slots occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 85 | `Ctrl_paperdoll.cpp:230` | `equipment.slot-occupied` | click / information | Drop Bracer on paperdoll with both bracer slots occupied; later CommandError (53) and HoldStatusMessages; no box/chat/balloon. |
| 86 | `Ctrl_paperdoll.cpp:242` | `paperdoll.cannot-equip` | click / information | Called after HoldStatusMessages() on line 240, so ShowStatusMessage returns immediately (hold > 0): the message is never shown. Preceded by CommandError (53). |
| 87 | `Ctrl_paperdoll.cpp:631` | `paperdoll.open-inventory-first` | click / warning | Left button on own paperdoll while substate != GamePanel_Inventory; no sound, box, chat or balloon. |
| 88 | `Ctrl_paperdoll.cpp:641` | `inventory.cannot-remove` | click / warning | UseItem weapon/shield occupied slot and inventory !HasRoomForItem(equipped) -> plays Blocked (52) and falls through (Ctrl_inventory 380/407); paperdoll left click no room -> Blocked (52) (641); paperdoll right click no room -> Blocked (52) (760). No box/chat/balloon. |
| 89 | `Ctrl_paperdoll.cpp:760` | `inventory.cannot-remove` | click / warning | UseItem weapon/shield occupied slot and inventory !HasRoomForItem(equipped) -> plays Blocked (52) and falls through (Ctrl_inventory 380/407); paperdoll left click no room -> Blocked (52) (641); paperdoll right click no room -> Blocked (52) (760). No box/chat/balloon. |
| 90 | `Ctrl_paperdoll.cpp:941` | `paperdoll.slot-hat`<br>`paperdoll.slot-necklace`<br>`paperdoll.slot-weapon`<br>`paperdoll.slot-armor`<br>`paperdoll.slot-shield`<br>`paperdoll.slot-gloves`<br>`paperdoll.slot-belt`<br>`paperdoll.slot-ring`<br>`paperdoll.slot-boots`<br>`paperdoll.slot-armlet`<br>`paperdoll.slot-bracer`<br>`paperdoll.slot-miscellaneous` | hover / information | Called from all 15 equipment slot rectangles; 12 slot message keys (ring/armlet/bracer share left/right). Each shows slot name and appends paperdoll_item_part when worn, shows item tooltip; no sound/box/chat/balloon. |
| 91 | `Ctrl_settings.cpp:253` | `settings.help-hover` | hover / button | Mouse anywhere in x 558..588, y 331..348 (checked every move, no change guard; timer restarts while still). No sound; sets hovered_option GameHelp. |
| 92 | `Ctrl_shop.cpp:323` | `inventory.no-space` | click / warning | Buy page, valid row, weight < max, TestAddItem(buy_item_id) false; box Warning + same text; edits caret off; no sound/chat/balloon. |
| 93 | `Ctrl_shop.cpp:333` | `trade.too-heavy` | click / warning | Buy page, valid row, weight >= max_weight; box Warning + same text; edits caret off; no sound/chat/balloon. |
| 94 | `Ctrl_shop.cpp:511` | `shop.row-hover` | hover / information | Mouse moves onto a different valid row on Buy/Sell/Craft pages; no sound/box/chat/balloon. |
| 95 | `Ctrl_skills.cpp:150` | `skills.row-hover-spell`<br>`skills.row-hover-skill` | hover / spell; hover / skill | New skill-grid slot under mouse in skill panel and hover_message_delay<1; category is skill->category + 7: category 0 gives StatusCategory_Spell and category 1 gives StatusCategory_Skill; text is SkillValue::name; no sound/box/chat/balloon. |
| 96 | `Ctrl_spells.cpp:208` | `spells.row-hover-spell`<br>`spells.row-hover-skill` | hover / spell; hover / skill | New spell-grid slot under mouse and hover_message_delay<1; category is skill->category + 7: category 0 gives Spell, category 1 gives Skill; text is SkillValue::name; shows spell tooltip; no sound/box/chat/balloon. |
| 97 | `Ctrl_spells.cpp:771` | `spells.hotkey-empty` | key / warning | F1..F8 (with hotkey slot empty under Verity fix FkeySpellFallback) calls UseSlot; no spell at that grid col/row; clears selection. Trigger is key. No sound/box/chat/balloon. |
| 98 | `Ctrl_spells.cpp:801` | `spells.not-held` | click / warning | UseSpell for spell not present in spells grid (clicked_col <0): shows notification NotHeld; plays SfxSound_Denied (51). Trigger click (or key via hotkey F-key). No box/chat/balloon. |
| 99 | `Ctrl_spells.cpp:813` | `spells.no-mana` | click / warning | UseSpell when spell tp_cost > status.mana: notification NoMana; plays SfxSound_Exhausted (65). Trigger click or key via hotkey. No box/chat/balloon. |
| 100 | `Ctrl_spells.cpp:871` | `spells.selected-spell`<br>`spells.selected-skill` | click / spell; click / skill | UseSpell with target_type 0 or 2 sets awaiting target; category is selected_spell_category + 7: category 0 gives Spell, category 1 gives Skill; text spell name + space + WasSelected; plays Select (4); trigger click (right click/quick double click) or key via hotkey F-key; no box/chat/balloon. |
| 101 | `Ctrl_spells.cpp:899` | `spells.group-required` | click / information | UseSpell target_type == 3 (group) and group.members.size() <= 1. No sound; no box/chat/balloon. |
| 102 | `Gfx_interface.cpp:1113` | `chat.restricted-global` | key / warning | DrawChatModeIcon runs on chat text update and finds leading ~ on restricted_map_id; clears the chat edit and mode stays 0. No sound, box or chat; no balloon. |
| 103 | `Packetproces.cpp:322` | `server.welcome-notice` | server / warning | Server OP_PLAY welcome enter game: adds system chat map-entered/global server rules lines before; if welcome_notice_pending shows small box DialogText_SafetyCommentOnceAdmins; no sound/balloon. |
| 104 | `Packetproces.cpp:685` | `captcha.reward` | server / warning | Server OP_CAPTCHA AC_CLOSE: plays SfxSound_Accept (17), closes captcha window, status; no box/chat/balloon. |
| 105 | `Packetproces.cpp:1048` | `item.picked-up` | server / information | Server OP_ITEM AC_PICKUP: status + system chat line same text; no sound at packet in code; no box/balloon. |
| 106 | `Packetproces.cpp:1078` | `item.dropped` | server / information | Server OP_ITEM AC_DROP when amount before drop > remaining: status + system chat same text; no sound/box/balloon. |
| 107 | `Packetproces.cpp:1108` | `item.junked` | server / information | Server OP_ITEM AC_JUNK when amount before junk > remaining: status + system chat same text; no sound/box/balloon. |
| 108 | `Packetproces.cpp:1142` | `item.title-obtained` | server / information | Server OP_ITEM AC_USE with use_effect TitleCertificate; plays SfxSound_TitleGranted (66). No box/chat/balloon. |
| 109 | `Packetproces.cpp:1234` | `item.drunk` | server / warning | Server OP_ITEM AC_USE with use_effect Alcohol: sets drunk time; suppresses inventory hover 2 ticks; no sound/box/chat/balloon. |
| 110 | `Packetproces.cpp:1256` | `experience.gained` | server / information | Server OP_ITEM AC_USE ExpReward with new_experience > old: status + system chat same text; SuppressHoverMessage; no sound/box/balloon. |
| 111 | `Packetproces.cpp:1282` | `item.protected-server` | server / information | Server OP_ITEM AC_HIT. No sound, box, chat or balloon. |
| 112 | `Packetproces.cpp:1389` | `server.action-rate-limit` | server / warning | Server OP_ATTACK AC_ERROR; no sound/box/chat/balloon. |
| 113 | `Packetproces.cpp:1667` | `jukebox.viewed` | server / information | Server OP_MUSIC AC_OPEN: opens jukebox window; no sound in branch. No box/chat/balloon. |
| 114 | `Packetproces.cpp:1685` | `server.action-rate-limit` | server / warning | Server OP_MAGIC AC_ERROR; no sound/box/chat/balloon. |
| 115 | `Packetproces.cpp:2072` | `combat.unable-to-attack` | server / warning | Server OP_M_NPC packet length 15 result field == 2; no sound/box/chat/balloon. |
| 116 | `Packetproces.cpp:2106` | `experience.gained` | server / information | Server OP_M_NPC AC_HIT/AC_CONFIRM spell kill yields experience > old: status + system chat same text; no sound/box/balloon. |
| 117 | `Packetproces.cpp:2211` | `combat.unable-to-attack` | server / warning | Server OP_NPC packet length 11 result field == 2; no sound/box/chat/balloon. |
| 118 | `Packetproces.cpp:2235` | `experience.gained` | server / information | Server OP_NPC AC_HIT/AC_CONFIRM NPC kill yields experience > old: status + system chat same text; no sound/box/balloon. |
| 119 | `Packetproces.cpp:2595` | `chat.muted` | server / action | Server OP_CHAT AC_HIT while chat not locked; adds local system chat line [Server] + muted + capitalized packet, sets status action, locks chat input (LockChatInput). No sound; chat line yes; no box/balloon. |
| 120 | `Packetproces.cpp:3416` | `message-board.opened` | server / action | Server OP_MSGBOARD AC_OPEN: opens message board window; no sound in branch. No box/chat/balloon. |
| 121 | `Packetproces.cpp:3497` | `shop.sold` | server / information | Server OP_SHOP AC_SELL: adds system chat line same text, plays SfxSound_BuySell (26); no box/balloon. |
| 122 | `Packetproces.cpp:3520` | `shop.bought` | server / information | Server OP_SHOP AC_BUY: adds system chat line same text, plays SfxSound_BuySell (26); no box/balloon. |
| 123 | `Packetproces.cpp:3651` | `trade.offer-changed` | server / warning | Server OP_TRADE AC_RESULT or AC_CAST while trade_locked or AC_CAST: shows small box DialogText_TradeAborted; no sound/chat/balloon. |
| 124 | `Packetproces.cpp:3724` | `trade.partner-accepted` | server / action | Server OP_TRADE AC_UPDATE agrees == 1 while trade visible and id matches own/partner; sets partner status Agree; plays SfxSound_Accept (17). No box/chat/balloon. |
| 125 | `Packetproces.cpp:3731` | `trade.partner-canceled` | server / action | Server OP_TRADE AC_UPDATE agrees == 0; plays SfxSound_Leave (16). No box/chat/balloon. |
| 126 | `Packetproces.cpp:3756` | `trade.aborted-server` | server / action | Server OP_TRADE AC_CLOSE matching visible trade: closes trade, SfxSound_DialogButtonClick (3). No box/chat/balloon. |
| 127 | `Packetproces.cpp:3776` | `trade.opened` | server / action | Server OP_TRADE AC_OPEN when own player id is first trader: opens trade with partner name second; no sound/box/chat/balloon. |
| 128 | `Packetproces.cpp:3784` | `trade.opened` | server / action | Server OP_TRADE AC_OPEN when own player id is second trader: opens trade with partner name first; no sound/box/chat/balloon. |
| 129 | `Packetproces.cpp:3827` | `experience.gained` | server / information | Server OP_GROUP AC_GROUP shared experience > 0 for own player: status + system chat same text; no sound/box/balloon. |
| 130 | `Packetproces.cpp:3855` | `party.member-left` | server / information | Server OP_GROUP AC_DELETE with non-empty member name: adds system chat line same text, plays SfxSound_Leave (16). No box/balloon. |
| 131 | `Packetproces.cpp:3879` | `party.member-joined` | server / information | Server OP_GROUP AC_ADD: adds system chat line same text. No sound/box/balloon. |
| 132 | `Packetproces.cpp:3903` | `party.joined` | server / information | Server OP_GROUP AC_NEW: adds system chat line same text, plays SfxSound_Accept (17). No box/balloon. |
| 133 | `Packetproces.cpp:3940` | `party.reply-already-in-another` | server / warning | Server OP_GROUP AC_RESULT party_reply_kind == 0: adds system chat error line same text. No sound/box/balloon. |
| 134 | `Packetproces.cpp:3950` | `party.reply-already-in-yours` | server / warning | Server OP_GROUP AC_RESULT party_reply_kind == 1: adds system chat error line same text. No sound/box/balloon. |
| 135 | `Packetproces.cpp:3959` | `party.full` | server / warning | Server OP_GROUP AC_RESULT party_reply_kind == 2: adds system chat error line same text. No sound/box/balloon. |
| 136 | `Packetproces.cpp:3986` | `door.locked-server` | server / warning | Server OP_DOOR AC_CLOSE: box DialogText_DoorLocked; plays Locked (25); no chat/balloon. |
| 137 | `Packetproces.cpp:4007` | `locker.full` | server / warning | Server OP_LOCKER AC_HIT: capacity field replaced with 5*value+25 in DialogText_LockerFullHold body; box title + body; no sound/chat/balloon. |
| 138 | `Packetproces.cpp:4021` | `locker.capacity-upgraded` | server / information | Server OP_LOCKER AC_BUY; adds system chat line same text; plays SfxSound_BuySell (26); no box/balloon. |
| 139 | `Packetproces.cpp:4034` | `locker.opened` | server / action | Server OP_LOCKER AC_OPEN (packet length >1); opens locker; plays SfxSound_Select (4); no box/chat/balloon. |
| 140 | `Packetproces.cpp:4110` | `chest.full` | server / warning | Server OP_CHEST AC_HIT; no sound/box/chat/balloon. |
| 141 | `Packetproces.cpp:4118` | `chest.opened` | server / action | Server OP_CHEST AC_OPEN: opens chest window; plays SfxSound_Select (4). No box/chat/balloon. |
| 142 | `Packetproces.cpp:4210` | `chest.broken` | server / warning | Server OP_CHEST AC_CLOSE with packet length <2: box DialogText_ChestBroken; Select (4) already played at line 4207; no chat/balloon. |
| 143 | `Packetproces.cpp:4220` | `chest.locked-server` | server / warning | Server OP_CHEST AC_CLOSE with key id: box DialogText_ChestLocked; Select (4) already played at line 4207; no chat/balloon. |
| 144 | `Packetproces.cpp:4644` | `server.notice` | server / warning | Server OP_SYSTEM AC_OPEN: adds system chat line same text with ChatIcon_SystemNotice. No sound/box/balloon. |
| 145 | `Packetproces.cpp:4664` | `server.reboot` | server / warning | Server OP_SYSTEM AC_CLOSE while ScreenMode_Game: adds local/global/system chat lines RebootSequenceStartedServer; shows small box title Server body ServerSystemIsRebooting; plays SfxSound_Disconnect (7). |
| 146 | `Packetproces.cpp:5255` | `panel.playerlist-opened` | server / action | Server sends the online player list (OP_PLAYERS result), ParseOnlinePlayers opens the panel in steerable state. No sound; no box/chat/balloon. |
| 147 | `Pathfinder.cpp:265` | `warp.level-too-low` | map / warning | Path step right onto warp tile with warp level > player level; BlockActionsBriefly; path cancels; no sound/box/chat/balloon. |
| 148 | `Pathfinder.cpp:299` | `warp.level-too-low` | map / warning | Path step left onto warp tile with warp level > player level; BlockActionsBriefly; path cancels; no sound/box/chat/balloon. |
| 149 | `Pathfinder.cpp:333` | `warp.level-too-low` | map / warning | Path step down onto warp tile with warp level > player level; BlockActionsBriefly; path cancels; no sound/box/chat/balloon. |
| 150 | `Pathfinder.cpp:367` | `warp.level-too-low` | map / warning | Path step up onto warp tile with warp level > player level; BlockActionsBriefly; path cancels; no sound/box/chat/balloon. |
| 151 | `Sys_keyboard.cpp:1115` | `chat.empty-message` | key / warning | Enter in chat: normal line/other unknown first char; censored text empty (or text length 0); warning; no chat line/balloon/sound/box. |
| 152 | `Sys_keyboard.cpp:1140` | `chat.empty-message` | key / warning | Enter char text beginning + as admin (admin level >0) but censored admin body empty; no chat line/balloon/sound/box. |
| 153 | `Sys_keyboard.cpp:1160` | `chat.empty-message` | key / warning | Enter char text beginning + as non-admin; censored public text empty; no chat line/balloon/sound/box. |
| 154 | `Sys_keyboard.cpp:1186` | `chat.empty-message` | key / warning | Enter global (starts ~) allowed by flood check but censored body empty; no chat line/balloon/sound/box. |
| 155 | `Sys_keyboard.cpp:1221` | `chat.empty-message` | key / warning | Enter @ as admin level >1 announcement but censored body empty; no chat line/balloon/sound/box. |
| 156 | `Sys_keyboard.cpp:1241` | `chat.empty-message` | key / warning | Enter @ as non-admin public chat but censored text empty; no chat line/balloon/sound/box. |
| 157 | `Sys_keyboard.cpp:1266` | `chat.empty-message` | key / warning | Enter & as guild member but censored guild body empty; no chat line/balloon/sound/box. |
| 158 | `Sys_keyboard.cpp:1286` | `chat.empty-message` | key / warning | Enter & as non-guild public chat but censored text empty; no chat line/balloon/sound/box. |
| 159 | `Sys_keyboard.cpp:1316` | `chat.empty-message` | key / warning | Enter ' party chat with members but censored body empty; no chat line/balloon/sound/box. |
| 160 | `Sys_keyboard.cpp:1359` | `chat.empty-message` | key / warning | Enter ! in private tab 1 or 2 with no active partner? reply_shown empty (body after ! censored empty); no chat line/balloon/sound/box. |
| 161 | `Sys_keyboard.cpp:1397` | `chat.empty-message` | key / warning | Enter ! private message outside private tabs with valid name but censored body empty; no chat line/balloon/sound/box. |
| 162 | `Sys_keyboard.cpp:1401` | `chat.bad-private` | key / warning | Enter ! outside private tabs with no space / name part shorter than 2 chars (Pos(" ")<3); no chat line/balloon/sound/box. |
| 163 | `Sys_mouse.cpp:899` | `trade.too-heavy` | click / warning | Small message box OK on ConfirmAction_AcceptTrade: weight >= max; box Warning + same text; caret off; no sound/chat/balloon. |
| 164 | `Sys_mouse.cpp:919` | `trade.accepted` | click / action | Small message box left OK on ConfirmAction_TradeAgree: own_items non-empty, trade unlocked, accept delay elapsed, CanFitTradeItems true; plays Accept (17); no box/chat/balloon. |
| 165 | `Sys_mouse.cpp:925` | `inventory.no-space` | click / warning | Same ConfirmAction_TradeAgree OK path when CanFitTradeItems false; box Warning + same text; caret off; no sound/chat/balloon. |
| 166 | `Sys_mouse.cpp:969` | `inventory.no-space` | click / warning | Small message box OK on ConfirmAction_BuyItem: weight okay, gold enough, TestAddItem false; box Warning + same text; caret off; no sound/chat/balloon. |
| 167 | `Sys_mouse.cpp:979` | `trade.too-heavy` | click / warning | Same ConfirmAction_BuyItem OK path when weight >= max; box Warning + same text; caret off; no sound/chat/balloon. |
| 168 | `Sys_mouse.cpp:1241` | `social.friend-added` | click / action | Input box AddFriend confirmed with name length >=4: AddFriend called, closes input (except message box if shorter); no sound at status. No box/chat/balloon. |
| 169 | `Sys_mouse.cpp:1259` | `social.ignore-added` | click / action | Input box AddIgnore confirmed length >=4; no sound; no box/chat/balloon. |
| 170 | `Sys_mouse.cpp:1884` | `inventory.no-space` | click / warning | Trade window Agree button click with both sides having items, unlocked, delay elapsed, but CanFitTradeItems false; box Warning + same text; caret off; no sound/chat/balloon. |
| 171 | `Sys_mouse.cpp:1895` | `trade.both-need-items` | click / warning | Trade window Agree button click when either own_items or partner_items is empty; box Warning + same text; caret off; no sound/chat/balloon. |
| 172 | `Sys_mouse.cpp:1913` | `trade.aborted-click` | click / action | Trade window Cancel button when !own_agreed: closes trade, sends TradeClose, plays DialogButtonClick (3); no box/chat/balloon. |
| 173 | `Sys_mouse.cpp:1924` | `trade.canceled` | click / action | Trade window Cancel button when own_agreed: clears agreement, sends TradeDisagree, plays Leave (16); no box/chat/balloon. |
| 174 | `Sys_mouse.cpp:2535` | `bank.cannot-deposit` | click / warning | HandleMouseDown: dragging gold and releasing/clicking on bank area with GetItemAmount(1)==0; box DialogText_CouldNotDeposit; no sound/chat/balloon. |
| 175 | `Sys_mouse.cpp:2686` | `inventory.no-gold` | click / information | HandleMouseDown: dragging gold to map tile when GetItemAmount(1)==0; no sound/box/chat/balloon. |
| 176 | `Sys_mouse.cpp:2724` | `map.drop-out-of-range` | map / warning | HandleMouseDown: dragged item released/clicked on map outside reach; adds system chat line OutOfDropRange; no sound/box/balloon. |
| 177 | `Sys_mouse.cpp:2755` | `player.paperdoll-opened` | click / action | Player menu option 0 (paperdoll): requests target paperdoll, closes menu; plays DialogButtonClick (3) at menu click entry; no box/chat/balloon. |
| 178 | `Sys_mouse.cpp:2764` | `player.book-opened` | click / action | Player menu option 1 (book): requests character book, closes menu; plays DialogButtonClick (3); no box/chat/balloon. |
| 179 | `Sys_mouse.cpp:2777` | `party.join-requested` | click / action | Player menu option 2 (join party) when not cooling down and target not in group: sets cooldown 200, sends RequestPartyJoin; plays DialogButtonClick (3); no box/chat/balloon. |
| 180 | `Sys_mouse.cpp:2785` | `party.already-in-yours` | click / warning | Player menu option 2 when target already in group: adds system chat error same text, closes menu; plays DialogButtonClick (3); no box/balloon. |
| 181 | `Sys_mouse.cpp:2799` | `party.join-cooldown` | click / warning | Player menu option 2 when invite cooldown active/not expired: closes menu, adds system chat error same text, Warning; plays DialogButtonClick (3); no box/balloon. |
| 182 | `Sys_mouse.cpp:2810` | `party.invited` | click / action | Player menu option 3 (invite party) when not cooling down and target not in group: sets cooldown 300, sends RequestPartyInvite; plays DialogButtonClick (3); no box/chat/balloon. |
| 183 | `Sys_mouse.cpp:2820` | `party.already-in-yours` | click / warning | Player menu option 3 when target already in group: adds system chat error same text; plays DialogButtonClick (3); no box/balloon. |
| 184 | `Sys_mouse.cpp:2834` | `party.invite-cooldown` | click / action | Player menu option 3 when cooldown active: closes menu, adds system chat error same text, Action; plays DialogButtonClick (3); no box/balloon. |
| 185 | `Sys_mouse.cpp:2848` | `trade.requested` | click / action | Player menu option 4 (trade) when not restricted, weight < max, cooldown ready: sets cooldown 300, RequestTrade; plays DialogButtonClick (3); no box/chat/balloon. |
| 186 | `Sys_mouse.cpp:2864` | `trade.request-cooldown` | click / action | Player menu option 4 during cooldown: closes menu, shows box title DialogText_TradeWarning body same text, adds system chat error same text; plays DialogButtonClick (3); no balloon. |
| 187 | `Sys_mouse.cpp:2870` | `trade.too-heavy` | click / warning | Player menu option 4 when weight >= max_weight; box Warning + same text; caret off; plays DialogButtonClick (3); no chat/balloon. |
| 188 | `Sys_mouse.cpp:2895` | `social.friend-toggle` | click / action | Player menu option 6 ToggleFriend: plays DialogButtonClick (3), toggles friend list and status says will be your friend even when removing; no box/chat/balloon. |
| 189 | `Sys_mouse.cpp:2904` | `social.ignore-toggle` | click / action | Player menu option 7 ToggleIgnore: plays DialogButtonClick (3), toggles ignore list and status says will be ignored even when removing; no box/chat/balloon. |
| 190 | `Sys_mouse.cpp:3001` | `spell.cannot-target-npc` | map / warning | Spell awaiting target, left click hits NPC with npc_type neither Passive nor Aggressive; clears selection after loops; no sound/box/chat/balloon. |
| 191 | `Sys_mouse.cpp:3100` | `item.pickup-protected-by` | map / information | Left click ground item in reach, room and weight okay, protection owner is another player with name; no sound/box/chat/balloon. |
| 192 | `Sys_mouse.cpp:3104` | `item.pickup-protected` | map / information | Same but owner player name empty; no sound/box/chat/balloon. |
| 193 | `Sys_mouse.cpp:3109` | `item.pickup-too-heavy` | map / warning | Left click ground item in reach with room but weight + item > max; no sound/box/chat/balloon. |
| 194 | `Sys_mouse.cpp:3114` | `item.pickup-no-room` | map / information | Left click ground item in reach but inventory HasRoomForItem false; no sound/box/chat/balloon. |
| 195 | `Sys_mouse.cpp:3202` | `npc.name-click` | map / npc | Left click passive/aggressive/monster NPC while not adjacent (no attack direction); category is Npc. No sound, box, chat or balloon. |
| 196 | `Sys_mouse.cpp:3239` | `chest.locked` | map / warning | Left click chest tile within adjacent range: key > 0 and inventory lacks key; box DialogText_ChestLocked; plays Locked (25); no chat/balloon. |
| 197 | `Sys_mouse.cpp:3311` | `door.locked` | map / warning | Left click door tile within adjacent range: key > 0 and inventory lacks key; box DialogText_DoorLocked; plays Locked (25); no chat/balloon. |
| 198 | `Sys_mouse.cpp:3364` | `player.menu-opened` | click / action | Right click another player figure with hover_label_shown: opens player menu; no sound at this call; no box/chat/balloon. |
| 199 | `Sys_mouse.cpp:3492` | `social.friend-list-opened` | click / action | Friends button left click x598..615,y310..330 while social closed; plays ButtonClick (2); opens social friends page; no box/chat/balloon. |
| 200 | `Sys_mouse.cpp:3508` | `social.ignore-list-opened` | click / action | Ignore button left click x616..633,y310..330 while social closed; plays ButtonClick (2); opens social ignore page; no box/chat/balloon. |
| 201 | `Sys_mouse.cpp:4899` | `bank.cannot-deposit` | click / warning | HandleMouseUp: dragging gold over bank area with GetItemAmount(1)==0; box DialogText_CouldNotDeposit; no sound/chat/balloon. |
| 202 | `Sys_mouse.cpp:5039` | `inventory.no-gold` | click / information | HandleMouseUp: dragging gold to map tile with GetItemAmount(1)==0; no sound/box/chat/balloon. |
| 203 | `Sys_mouse.cpp:5070` | `map.drop-out-of-range` | map / warning | HandleMouseUp: dragged item released on map outside reach; adds system chat line OutOfDropRange; no sound/box/balloon. |
| 204 | `Sys_mouse.cpp:5126` | `panel.chat-opened` | click / action | OpenChatPanel called and substate changes to GamePanel_Chat. Click path plays ButtonClick (2) before; keyboard path calls with play_sound false. No box, chat or balloon. |
| 205 | `Sys_mouse.cpp:5161` | `panel.status-opened` | click / action | OpenStatusPanel called and substate changes to GamePanel_Status. Click path plays ButtonClick (2); keyboard path silent. No box, chat or balloon. |
| 206 | `Sys_mouse.cpp:5206` | `minimap.no-map` | click / warning | ToggleMinimap called with play_sound: on map IsMinimapDisabled() true. Click plays ButtonClick (2); keyboard Tab calls it with play_sound true too (Sys_keyboard.cpp:944). No box, chat or balloon. |
| 207 | `Sys_mouse.cpp:5298` | `panel.help-opened` | click / action | OpenHelpPanel called and substate changes to GamePanel_Help (if already Help it reloads index without a message). Click path plays ButtonClick (2); no box, chat or balloon. |

Total: **207** call sites in 21 files; all are mapped above. Identical calls share a key.

## 5. Map objects: hover, click and walking into them

The original client has **no status bar message on map-object hover**. Map hover only draws the floating
name label (`ShowNameLabel` / `Gfx_global_sprites.cpp:1365-1425`):

| Map object | Hover | Click (left / right) | Walking into / stepping | Status messages involved |
|---|---|---|---|---|
| Player figure | Name label with optional guild tag; ignored/friend label style (`Sys_players.cpp:350-413`). No status line message. | Left click: no object action, path-finder walks toward the tile (other player blocks). Right click another player: opens player menu and shows `player.menu-opened` (`Sys_mouse.cpp:3350-3372`). Right click own figure: requests own paperdoll, no status message. | Walking into the same blocking player: `walk.blocked-player` at blocked_ticks 4; ghost-walk after 42 (`Ctrl_game.cpp:1627-1647`). | `player.menu-opened`, `walk.blocked-player` |
| NPC | Name label (white, element colour) when no player label wins (`Sys_npcs.cpp:493-554`). No status line message. | Left click by `npc_type`: Shop/Inn/Bank/Barber/Guild/Priest/Law/Trainer/Quest request their window (no direct status message); Passive/Aggressive/Monster4/5 attacks when adjacent, otherwise shows `npc.name-click` (`Sys_mouse.cpp:3135-3205`); right click has no NPC action. | Blocked tile; no NPC walk-into action. | `npc.name-click`, plus attack messages (`attack.no-arrows`, `combat.unable-to-attack`, `spell.cannot-target-npc`, server combat notices) |
| Ground item | Name label: `name`, `name xN`, `N name` for gold, or `1 name` (`Sys_items.cpp:19-93`). No status line message. | Left click within reach tries pickup: `item.pickup-protected-by`, `item.pickup-protected`, `item.pickup-too-heavy`, `item.pickup-no-room` (`Sys_mouse.cpp:3080-3116`); success shows server `item.picked-up` and a system chat line (`Packetproces.cpp:1048-1054`). Right click has no map-item action. | No walk-into action; out-of-reach click path-finds. | pickup messages, `item.picked-up`, `item.dropped`, `item.junked`, `map.drop-out-of-range`, `inventory.no-gold` |
| Door | Nothing. | Left click adjacent or blocked walk-into tries open: locked `door.locked` with box and sound; server `door.locked-server` with box; otherwise sends OpenDoor (`Sys_mouse.cpp:3299-3322`; `Ctrl_game.cpp:1540-1568`). | Same as blocked tile walk-into (`Ctrl_game.cpp:395,493,593,693`). | `door.locked`, `door.locked-server` |
| Chest | Nothing. | Left click adjacent or blocked walk-into asks open: locked `chest.locked`; server `chest.locked-server`, `chest.broken`, `chest.full`, `chest.opened` (`Sys_mouse.cpp:3225-3251`; `Ctrl_game.cpp:1506-1538`; `Packetproces.cpp:4107-4225`). | Same as blocked tile (`Ctrl_game.cpp:398,496,596,696`). | `chest.locked`, `chest.locked-server`, `chest.broken`, `chest.full`, `chest.opened` |
| Locker | Nothing. | Left click adjacent or blocked walk-into requests locker; server `locker.opened`, `locker.full`, `locker.capacity-upgraded`; window right-click take gives `container.too-heavy`, `container.cannot-pick` (`Sys_mouse.cpp:3217-3224`; `Ctrl_game.cpp:1463-1477`; `Packetproces.cpp:3994-4105`; `Ctrl_locker.cpp:244-279`). | Same as blocked tile (`Ctrl_game.cpp:403,501,601,701`). | `locker.opened`, `locker.full`, `locker.capacity-upgraded`, `container.too-heavy`, `container.cannot-pick` |
| Board (town board) | Nothing. | Left click or blocked walk-into requests board; server `message-board.opened` (`Sys_mouse.cpp:3278-3289`; `Ctrl_game.cpp:1479-1489`; `Packetproces.cpp:3408-3418`). | Same as blocked tile (`Ctrl_game.cpp:408,506,606,706`). | `message-board.opened` |
| Jukebox | Nothing. | Left click or blocked walk-into requests jukebox; server `jukebox.viewed` (`Sys_mouse.cpp:3290-3298`; `Ctrl_game.cpp:1491-1504`; `Packetproces.cpp:1660-1669`). | Same as blocked tile (`Ctrl_game.cpp:413,511,611,711`). | `jukebox.viewed` |
| Sign | Nothing. | Left click finds sign text and opens the small message box with its title/body; plays Select (4); no status message (`Sys_mouse.cpp:3255-3277`). | No walk-into action. | none (message box only) |
| Chair | Nothing. | Left click finds a path beside the chair and sends SitOnChair; no status message (`Sys_mouse.cpp:2931-2957`; `Ctrl_game.cpp:143-182`). | Blocked walk-into tile calls TrySitOnChair (`Ctrl_game.cpp:418,516,616,716`). | none |
| Warp / map edge | Nothing. | Not clickable as object; moving into a warp with level requirement > player level gives `warp.level-too-low` from direct walk or path-finder (`Ctrl_game.cpp:383,482,581,681`; `Pathfinder.cpp:265,299,333,367`). | Same. | `warp.level-too-low` |
| Arena countdown spot (`TileSpec_CountdownSpot`) | Nothing. | No click action. | Arena notice starts `spot_countdown` at 130 when self is on or next to the spot (`Packetproces.cpp:2560`; `Ctrl_game.cpp:1701-1710`). At 80/70/60/50/40 on the same tile: `arena.spot-warning`; Countdown sound; at 70 speech balloon `MoveAwayFromPlace`; at 30 connection closes (`Ctrl_game.cpp:1612-1625`). | `arena.spot-warning` + balloon |
| Plain map tile | Nothing. | Left click path-finds; dropping a dragged item gives `map.drop-out-of-range` / `inventory.no-gold` (`Sys_mouse.cpp:2680-2728,5030-5074`). | No object action; tile specs use the blocked-tile handlers above. | drop messages |

Map hover labels take priority in this order: player, NPC, ground item; only one label is shown
(`Sys_players.cpp:350-413`, `Sys_npcs.cpp:493-554`, `Sys_items.cpp:19-93`). `player_menu_visible` and
the player menu string `MenuBelongsToPlayer` are status messages, not hover labels.

## 6. Texts put together in code before the call

`values.messages.toml` holds the 28 pieces; the table gives each rule. String-table pieces are
referenced in `messages.toml` as `{text:...}` and resolved in `texts.toml`; no game wording is stored here.

| Value | Type | Rule |
|---|---|---|
| `message.carried_weight` | text | StatusController::GetWeightText: current weight + ' / ' + max weight + ' carried.' (Ctrl_status.cpp:313-320). |
| `message.item_name` | text | ItemValue::name of the item in the message. |
| `message.item_title` | text | Item name capitalized by NetClient::Capitalize, as the shop row hover does (Ctrl_shop.cpp:476). |
| `message.item_amount` | number | The number of items picked up, dropped, junked, bought or sold. |
| `message.item_weight` | number | ItemValue::weight of one item. |
| `message.item_total` | text | 'amount * item weight' + ' total, ' when item weight > 0 and amount > 1, otherwise empty (Ctrl_inventory.cpp:875-877, Ctrl_locker.cpp:369-370). |
| `message.key_name` | text | ItemValues::GetKeyName of the key needed by a locked door or chest. |
| `message.player_name` | text | Capitalized player name shown with social, party, trade and player-menu messages. |
| `message.class_name` | text | ClassValue::name of the class a skill or item requires. |
| `message.item_level` | number | ItemValue::required_level of the item being used. |
| `message.skill_name` | text | SkillValue::name of a skill in the skill master list or the skill panel. |
| `message.skill_level` | number | required_level of the offered skill in the skill master list. |
| `message.spell_name` | text | SkillValue::name of the hovered, used or selected spell or skill. |
| `message.npc_name` | text | NpcValue::name of the clicked NPC. |
| `message.warp_level` | number | MapController::GetWarpLevel of the warp tile being entered. |
| `message.gold_name` | text | ItemValues::GetName(ItemId_Gold), uncapitalized. |
| `message.price` | number | Price of the hovered shop row or offered skill. |
| `message.required_stats` | text | For each required stat above zero in STR, INT, WIS, AGI, CON, CHA order: 'value' + ' ' + stat name + ' ' (trailing space), as built in Ctrl_inventory.cpp:345-357; empty when all are zero. |
| `message.learn_requirements` | text | For each required stat above zero in STR, INT, WIS, AGI, CON, CHA order: 'value' + ' ' + stat name + ', ' (trailing comma and space), as built in Ctrl_learn.cpp:447-459; empty when all are zero. |
| `message.experience_gained` | number | Experience difference added by an item, spell kill, NPC kill or shared party experience. |
| `message.captcha_reward` | number | CaptchaController::reward sent with the captcha answer. |
| `message.notice_text` | text | The text field of the server OP_SYSTEM AC_OPEN packet. |
| `message.shop_price_part` | text | On the buy page: ', ' + price + ' ' + gold item name; empty on the sell and craft pages (Ctrl_shop.cpp:482-489). |
| `message.shop_class_part` | text | ', ' + required class name when the item's class requirement is above zero, otherwise empty (Ctrl_shop.cpp:491-495). |
| `message.shop_weight_part` | text | ', ' + item weight + ' weight' when the item weight is above zero, otherwise empty (Ctrl_shop.cpp:496-501). |
| `message.shop_carried_part` | text | On the buy page with item weight above zero: ', ' + carried weight text; otherwise empty (Ctrl_shop.cpp:503-505). |
| `message.paperdoll_item_part` | text | When the hovered equipment slot holds an item: ', ' + item name + ', ' + item weight + ' weight, ' + carried weight text; empty for an empty slot (Ctrl_paperdoll.cpp:930-940). |
| `message.locker_full_text` | text | DialogText_LockerFullHold body with the literal '25' replaced by 5 * the packet capacity field + 25 (Packetproces.cpp:3998-4004). |

Derived texts in code not covered by a single value are split as follows:

- Inventory/locker item hover: `{message.item_name}, {message.item_weight} weight, {message.item_total}{message.carried_weight}`
  (`Ctrl_inventory.cpp:871-879`, `Ctrl_locker.cpp:365-372`). `item_total` is empty unless item weight > 0 and amount > 1.
- Paperdoll slot hover: slot string plus `{message.paperdoll_item_part}` (`Ctrl_paperdoll.cpp:928-941`);
  accessory passes raw text id 76, which is `GameText_MiscellaneousEquipment`.
- Shop row hover: `{message.item_title}{message.shop_price_part}{message.shop_class_part}{message.shop_weight_part}{message.shop_carried_part}`
  (`Ctrl_shop.cpp:474-511`); every part includes its own leading comma except the item title.
- Skill-master row hover: `{message.skill_name|capitalize} {message.skill_level} LVL, {message.learn_requirements}{message.price} {message.gold_name}, {message.class_name}`
  (`Ctrl_learn.cpp:444-464`).
- Inventory class/level/stats refusal: `{text:game.ThisItemCanOnly}{message.class_name}` and
  `{text:game.ThisItemRequires}LVL {message.item_level}` / `{text:game.ThisItemRequires}{message.required_stats}`
  (`Ctrl_inventory.cpp:329-366`). The string-table entries end in the trailing space seen in the code; the template keeps the code concatenation.
- Shop results: `{text:game.YouSold} {message.item_amount} {message.item_name}` and the matching buy text
  (`Packetproces.cpp:3492-3497,3515-3520`).
- Trade/locker/chest opened: the two string-table pieces joined by one space (`Packetproces.cpp:3776-3788,4034-4036,4118-4120`).
- Locker full: `DialogText_LockerFullHold` body with its literal `25` replaced by `5 * packet field + 25`; see
  format gap below (`Packetproces.cpp:3998-4007`).

## 7. `texts.toml` and the string-table rules

`texts.toml` has **667** entries:

| Group | Entries | Table / lines | Rule |
|---|---:|---|---|
| `game.*` from `GameText_*` | 359 | table 6 (`dat006`), line = id | `GetText(text_id)` returns `ui_texts->Strings[text_id - 1]` (`Stringunit.cpp:87-104`); 1-based line is id. |
| numeric UI texts reached raw | 28 | table 6, line = id | amount prompts 57,58,59,107,131,132,133,134,177 (`Gfx_game.cpp:766-791`, keys `game.57` etc. because existing screens use them); stat rows 288-295 (`Gfx_game.cpp:3254`); keyboard layouts 254-257 (`Gfx_interface.cpp:2037`); loading tips 369-375 (`Packetproces.cpp:239-246`). |
| `dialog.*` | 260 | table 5 (`dat005`), title line 1-based `2*id-1`, body `2*id` | `GetDialogText(id,false)` uses 0-based `2*id-2`, body adds 1 (`Stringunit.cpp:65-85`). |
| `song.*` | 20 | table 4 (`dat004`), line = song id | `GetSongName(song_id)` uses `song_names->Strings[song_id - 1]` (`Stringunit.cpp:105-123`). |

Verification against `crates/eostudio-core/presets/0.3.x/strings.toml`:

- `Fileprotection.h:7-19` numbers the data files: `DataFile_SongNames=4`, `DataFile_EnglishDialogTexts=5`,
  `DataFile_EnglishUiTexts=6`; `strings.toml` declares `dat004` (lines, `indexed = true`), and the groups
  `dialog` (columns English `dat005`, layout `pairs`, `indexed = true`) and `ui` (columns English `dat006`,
  layout lines, `indexed = true`). The 0-based indices in `Stringunit.cpp` agree exactly with those
  schema declarations. `texts.toml` uses table numbers 4, 5 and 6 and the schema row/lines above.
- All 359 `GameText_*` constants defined in `Stringunit.h` are listed, including 5 never read by name or
  raw id (`ChangeColor`, `ChangeModal`, `ClickOnThisButton`, `YouAreExhaustedNoMore`,
  `YouCannotAttackBecause`); `MiscellaneousEquipment` is read by raw id 76. All 130 `DialogText_*`
  constants are listed, including unused `WrongPasswordSafety`. 113 distinct text tokens are used by
  `messages.toml`; all exist. Every `{text:...}` used by existing screen/action/value files also exists
  (checked programmatically, zero missing).
- `table = 1` in the example of `docs/gui/format.md` does not match the client: `game.SeeInventory` is
  id 4 in `dat006`, not `dat001`; the data here uses the dat file number (6/5/4). This is recorded under
  Format gaps.

## 8. Sounds

`sounds.toml` lists all 71 `SfxSound_*` constants (`Stringunit.h:507-585`) as `[[sound]]` with `key`,
`name` and the sound file `number` passed to `SfxController::PlaySfx` (`Sfxprotection.cpp:51-55`):
1 intro, 2 `click` (ButtonClick), 3 `dialog-button-click`, 4 select, 5 notice, 6 delete, 7 disconnect,
... 67 `arrow-button`, 68 admin-interact-reply, 76-80 dark-hand/tentacles/magic-whirl/power-wind/fire-blast.
Two aliases match names already used by existing screen files: `dialog-click` -> 3 and `arrow` -> 67.
Sound use at each status message is in the message catalogue and coverage table; the unusual raw
numbers passed by `InventoryController::RefuseUse` are 54 (CommandError) and 55 (MagicShield).

## 9. Joins to screens and actions

Per the task notes, no file under `screens/` or `actions.*.toml` was edited. The lead can apply these
joins later. Existing hint values below are replaced by the message key; `screen.element` means the
`screens/<screen>.toml` element id.

### 9.1 Screen element hints

| Screen element | Message key | Note |
|---|---|---|
| `account-name-grid.recover` | — | No `ShowStatusMessage` call exists on the menu screens; the existing free-text hint is not a status message (remove or keep as editor note). |
| `bottom-hud.tab-minimap` | hud.minimap-hover |  |
| `bottom-hud.tab-inventory` | hud.inventory-hover |  |
| `bottom-hud.tab-spells` | hud.spells-hover |  |
| `bottom-hud.tab-skills` | hud.skills-hover |  |
| `bottom-hud.tab-chat` | hud.chat-hover |  |
| `bottom-hud.tab-status` | hud.status-hover |  |
| `bottom-hud.tab-paperdoll` | hud.paperdoll-hover |  |
| `bottom-hud.tab-hotkeys` | hud.hotkeys-hover |  |
| `bottom-hud.tab-playerlist` | hud.playerlist-hover |  |
| `bottom-hud.tab-group` | hud.group-hover |  |
| `bottom-hud.tab-settings` | hud.settings-hover |  |
| `bottom-hud.friends-button` | hud.friends-hover |  |
| `bottom-hud.ignore-button` | hud.ignore-hover |  |
| `hud.corner-button` | hud.exit-hover |  |
| `panel-settings.help-button` | settings.help-hover |  |
| `panel-inventory.grid` | inventory.item-hover | replaces `{inventory.hover-status}` |
| `panel-inventory.drop-button` | inventory.drop-button-hover |  |
| `panel-inventory.junk-button` | inventory.junk-button-hover |  |
| `panel-skills.grid` | skills.row-hover-spell / skills.row-hover-skill | category 0 -> spell key, category 1 -> skill key; a single static hint cannot vary without format support |
| `panel-spells.grid` | spells.row-hover-spell / spells.row-hover-skill | category 0 -> spell key, category 1 -> skill key; replaces `{spells.hover-status}` |
| `learn.skills` | learn.row-hover |  |
| `locker.items` | locker.item-hover |  |
| `shop.items` | shop.row-hover |  |
| `paperdoll.head-slot` | paperdoll.slot-hat |  |
| `paperdoll.necklace-slot` | paperdoll.slot-necklace |  |
| `paperdoll.weapon-slot` | paperdoll.slot-weapon |  |
| `paperdoll.armor-slot` | paperdoll.slot-armor |  |
| `paperdoll.shield-slot` | paperdoll.slot-shield |  |
| `paperdoll.gloves-slot` | paperdoll.slot-gloves |  |
| `paperdoll.belt-slot` | paperdoll.slot-belt |  |
| `paperdoll.ring1-slot` | paperdoll.slot-ring |  |
| `paperdoll.ring2-slot` | paperdoll.slot-ring |  |
| `paperdoll.boots-slot` | paperdoll.slot-boots |  |
| `paperdoll.armlet1-slot` | paperdoll.slot-armlet |  |
| `paperdoll.armlet2-slot` | paperdoll.slot-armlet |  |
| `paperdoll.bracer1-slot` | paperdoll.slot-bracer |  |
| `paperdoll.bracer2-slot` | paperdoll.slot-bracer |  |
| `paperdoll.accessory-slot` | paperdoll.slot-miscellaneous |  |
| `password-grid.keypad-info` | — | No `ShowStatusMessage` call exists on menu screens; not a status message. |
| `password-grid.recover` | — | No `ShowStatusMessage` call exists on menu screens; not a status message. |

All 38 message-bearing hint fields in the existing screens are covered; the 3 remaining hint fields
(`account-name-grid.recover`, `password-grid.keypad-info`, `password-grid.recover`) are menu hints with
no status bar message in the original. `panel-news.toml` line 79 has a `hint` entry inside the special
`[element.settings]` table (not an element hint field); it is an editor note for scroll hint animation,
not a status bar message. No screen element needs a new hint for the original hover messages.

### 9.2 Action `messages`

Actions whose click/drop can show a status message, with the message keys to put in `messages = [..]`:

| Action | Message keys |
|---|---|
| `ui.toggle-minimap` | `minimap.no-map` |
| `ui.open-chat` | `panel.chat-opened` |
| `ui.open-status` | `panel.status-opened` |
| `ui.open-friends` | `social.friend-list-opened` |
| `ui.open-ignore` | `social.ignore-list-opened` |
| `settings.open-help` | `panel.help-opened` |
| `inventory.grid-click` | `inventory.no-need-action`, `inventory.transformation-aborted`, `inventory.already-learned`, `inventory.teleport-refused-action`, `inventory.class-required`, `inventory.level-required`, `inventory.stats-required`, `inventory.cannot-remove`, `inventory.hotswap-unsupported-weapon`, `inventory.hotswap-unsupported-shield`, `equipment.armor-wrong-gender`, `equipment.slot-occupied` |
| `inventory.use-item` | `inventory.no-need-action`, `inventory.transformation-aborted`, `inventory.already-learned`, `inventory.teleport-refused-action`, `inventory.class-required`, `inventory.level-required`, `inventory.stats-required`, `inventory.cannot-remove`, `inventory.hotswap-unsupported-weapon`, `inventory.hotswap-unsupported-shield`, `equipment.armor-wrong-gender`, `equipment.slot-occupied` |
| `inventory.right-click-grid` | `inventory.no-need-action`, `inventory.transformation-aborted`, `inventory.already-learned`, `inventory.teleport-refused-action`, `inventory.class-required`, `inventory.level-required`, `inventory.stats-required`, `inventory.cannot-remove`, `inventory.hotswap-unsupported-weapon`, `inventory.hotswap-unsupported-shield`, `equipment.armor-wrong-gender`, `equipment.slot-occupied` |
| `inventory.drop-button` | `inventory.no-gold` |
| `inventory.junk-button` | `inventory.no-gold` |
| `hotkeys.slot-click` | `hotkeys.drag-hint` |
| `hotkeys.use-item` | `hotkeys.item-missing`, `spells.hotkey-empty`, `inventory.no-need-hotkey`, `inventory.transformation-aborted`, `inventory.already-learned`, `inventory.teleport-refused-hotkey`, `inventory.class-required`, `inventory.level-required`, `inventory.stats-required`, `inventory.cannot-remove`, `inventory.hotswap-unsupported-weapon`, `inventory.hotswap-unsupported-shield`, `equipment.armor-wrong-gender`, `equipment.slot-occupied`, `spells.not-held`, `spells.no-mana`, `spells.selected-spell`, `spells.selected-skill`, `spells.group-required` |
| `hotkeys.use-spell` | `hotkeys.spell-missing`, `spells.not-held`, `spells.no-mana`, `spells.selected-spell`, `spells.selected-skill`, `spells.group-required` |
| `spells.use-spell` | `spells.not-held`, `spells.no-mana`, `spells.selected-spell`, `spells.selected-skill`, `spells.group-required` |
| `shop.pick` | `inventory.no-space`, `trade.too-heavy` |
| `crafter.craft` | `inventory.no-space` |
| `crafter.pick-result` | `inventory.no-space` |
| `bank.deposit` | `bank.cannot-deposit` |
| `bank.withdraw` | `bank.cannot-withdraw` |
| `chest.take-item` | `container.too-heavy`, `container.cannot-pick` |
| `locker.take-item` | `container.too-heavy`, `container.cannot-pick` |
| `trade.agree` | `trade.both-need-items`, `inventory.no-space` |
| `trade.cancel` | `trade.aborted-click`, `trade.canceled` |
| `message.accept-trade` | `trade.too-heavy` |
| `message.trade-agree` | `trade.accepted`, `inventory.no-space` |
| `message.buy-item` | `inventory.no-space`, `trade.too-heavy` |
| `paperdoll.take-item` | `paperdoll.open-inventory-first`, `inventory.cannot-remove` |
| `paperdoll.unequip-item` | `inventory.cannot-remove` |
| `player-menu.paperdoll` | `player.paperdoll-opened` |
| `player-menu.book` | `player.book-opened` |
| `player-menu.party-join` | `party.join-requested`, `party.already-in-yours`, `party.join-cooldown` |
| `player-menu.party-invite` | `party.invited`, `party.already-in-yours`, `party.invite-cooldown` |
| `player-menu.trade` | `trade.requested`, `trade.request-cooldown`, `trade.too-heavy` |
| `player-menu.friend` | `social.friend-toggle` |
| `player-menu.ignore` | `social.ignore-toggle` |
| `captcha.submit` | `captcha.empty`, `captcha.wrong` |
| `input-box.confirm-add-friend` | `social.friend-added` |
| `input-box.confirm-add-ignore` | `social.ignore-added` |

Drop targets on screen elements keep their existing drop fields; the messages reached by dropping are:
on paperdoll slots `paperdoll.drop-class-required`, `equipment.armor-wrong-gender`,
`equipment.slot-occupied` (and the suppressed `paperdoll.cannot-equip`); on hotkey slots
`hotkeys.drop-invalid`; on the map `map.drop-out-of-range` and `inventory.no-gold`; on the bank
`bank.cannot-deposit`. Server replies after a request are not tied to an action key here (they are
`trigger = "server"` messages).

## 10. Differences, dead code and bugs in the original

1. **Suppressed message**: `Ctrl_paperdoll.cpp:240-243` calls `HoldStatusMessages()` before
   `ShowStatusMessage(StatusCategory_Information, GameText_YouCannotEquipThis)`. The hold is 2, so
   `ShowStatusMessage` returns at line 593 and `paperdoll.cannot-equip` is never displayed.
2. **Hold semantics**: `HoldStatusMessages()` is called *after* the three inventory messages at
   `Ctrl_inventory.cpp:333,389,416`, so those three show and then block later messages for two timer
   ticks; the paperdoll call above sets the hold before the message. The format example suggests `hold`
   belongs to the message that is held; see Format gaps.
3. **Flag names in `InterfaceController` are shifted**: `inventory_button_hover` is set for y 330..348
   (the minimap button, `LookAtMap`), `minimap_button_hover` for y350..368 (`SeeInventory`), and so on;
   `players_button_hover` is used for the paperdoll row, `group_button_hover` for hotkeys,
   `third_right_button_hover` for player list, `settings_button_hover` for group, `help_button_hover`
   for settings (`Ctrl_interface.cpp:315-512`). The messages follow the buttons correctly; the member
   names are misleading.
4. **No guard on settings help hover**: `Ctrl_settings.cpp:251-256` calls `ShowStatusMessage` on every
   mouse move inside x558..588 y331..348, resetting the 10-tick timer continuously, unlike every other
   hover (which has a `*_hover` guard).
5. **Raw refusal sound numbers**: `Ctrl_inventory.cpp` `RefuseUse(...,54)` / `RefuseUse(...,55)` passes
   54 and 55 to `PlaySfx` (by enum `SfxSound_CommandError` and `SfxSound_MagicShield`), while the
   named `SfxSound_Denied`/`Blocked`/`Failed`/`CommandError` values are used elsewhere. Preserved as
   original numbers in the notes.
6. **Literal misspellings**: client code literals include `"You do not have "`, `"You did not learned "`,
   `"This server not (yet) support item-hotswap, please unequip the equiped weapon first."` (weapon and
   shield variants). They are stored with `fixed = true`, misspellings kept.
7. **Hard-coded muted duration**: `Packetproces.cpp:2595` shows `"5 " + GetText(GameText_MinutesMuted)`
   without reading a duration from the packet; `chat.muted` stores literal `5 ` plus the string.
8. **Arena spot duplicate check**: `GameController::StartSpotCountdown` (`Ctrl_game.cpp:1703-1707`)
   tests `(x, y + 1)` twice instead of checking `(x, y - 1)`; a countdown spot only below the player may
   be missed.
9. **Duplicate drop handling**: `Sys_mouse.cpp` has matching bank/map drop code in `HandleMouseDown`
   (around 2535, 2686, 2724) and `HandleMouseUp` (around 4899, 5039, 5070), producing the same status
   messages twice depending on mouse path. `Mouser::OpenChatPanel/Status/Help` play the click sound
   before checking whether the panel actually changes, so clicking an already open tab plays a sound
   but shows no status message (`Sys_mouse.cpp:5117-5130,5152-5165,5283-5303`).
10. **Player menu friend/ignore text always says add**: `Sys_mouse.cpp:2895-2907` toggles the friend or
    ignore list but always shows `WillBeYourFriend` / `WillBeIgnordedRemove`, even when the target was
    removed from the list.
11. **Chest locked server sound differs**: map click/walk locked chest uses `SfxSound_Locked` (25),
    but `Packetproces.cpp:4207` plays `SfxSound_Select` (4) before the `OP_CHEST AC_CLOSE` branch; the
    server locked-chest message therefore plays Select, not Locked. Server door-locked uses Locked.
12. **Map hover has no status line**: the original only draws floating name labels for player/NPC/item
    (`Sys_items.cpp`, `Sys_npcs.cpp`, `Sys_players.cpp`); all other map objects have no hover text. The
    owner wish "hovering objects shows a message in the status bar" is therefore an addition, not a
    faithful copy of 0.3.29K. `messages.toml` can carry new `trigger = "hover"` + `on = ...` entries, but
    none were invented here.
13. **Accessory slot string**: paperdoll hover passes raw id 76 (`GameText_MiscellaneousEquipment`)
    instead of naming the enum (`Ctrl_paperdoll.cpp:900`); the text key is `game.MiscellaneousEquipment`.

## 11. Format gaps and proposals

1. **`texts.toml` table number ambiguity**: `format.md` shows `table = 1` for `game.SeeInventory`, but
   the client reads UI text id 4 from `dat006` (`DataFile_EnglishUiTexts = 6`); `dat001` is credits. The
   data here uses the dat file number 6 for the `ui` group, 5 for `dialog`, 4 for songs. Proposal: state
   in `format.md` that `table` is the `datNNN` file number (or the string-group id/column), and fix the
   example.
2. **Dynamic category**: `Ctrl_skills.cpp:148`, `Ctrl_spells.cpp:207,852,871` compute category as
   `category + 7` (Spell/Skill) at run time. `category` cannot hold a value/condition. I split into
   pairs (`...-spell` / `...-skill`) and mapped the call to both keys. Proposal: allow `category = { value
   = "..." }` or `when` on category.
3. **Optional text fragments**: inventory/locker total, shop price/class/weight/carried parts and paperdoll
   worn part are built conditionally with empty pieces. Templates have no conditional segment; I used
   values whose description gives the rule and which can be empty. Proposal: optional template segments
   or variant messages with `when`.
4. **String replacement**: `DialogText_LockerFullHold` body has `25` replaced by `5*field+25` in
   `Packetproces.cpp:4001-4004`. Templates cannot express replacement; `locker.full` uses the computed
   value `message.locker_full_text`. Proposal: a replacement value or `text = { text = "...", replace = ... }`.
5. **Sound and companions are not message fields**: the format defines `hold` only; there is no field for
   the sound played with a message or accompanying chat line, box, balloon, notification or tooltip. I
   documented them in this file. Proposal: optional `sound`, `chat`, `box`, `balloon`, `notification`
   fields or action outcomes.
6. **One trigger per message**: e.g. `trade.aborted` happens from a click and from a server packet;
   `door.locked`/`chest.locked` happen from map click/walk and server replies; `UseItem` messages happen
   from click and hotkey key. I split click/server into separate keys where the trigger differed
   (`trade.aborted-click`/`-server`, `door.locked`/`-server`, `chest.locked`/`-server`); for UseItem
   hotkey sharing the fixed-category messages I kept `click` and noted the key path. Proposal: allow a
   `trigger` list or multiple entries.
7. **Dynamic `hint` key**: panel-skills/panel-spells list rows change category per row; `hint` is one key.
   The join table gives both keys. Proposal: `hint` may be a list/conditional or a value chooses a key.
8. **Map hover absent in original**: no data field says "the original shows nothing on hover"; the only way
   to state it is this document. `on`/`trigger = "hover"` exists for additions. Proposal: document the
   built-in map objects in a value or allow a `none` hover field.
9. **`hold` direction**: clarify whether `hold = true` means the message is currently held (suppressed)
   or that it triggers `HoldStatusMessages` for later messages. I treated it as the latter on the three
   calls where `HoldStatusMessages()` follows the call, and documented the suppressed paperdoll call.
10. **Drop results have no trigger value**: `trigger` has `click`/`key`/`map`/`hover`/`server`/`time`;
    item-drop outcomes (paperdoll, hotkey, bank, map) have no drop trigger. I used `click` or `map` with
    a note. Proposal: add `drop` or a trigger list.
11. **Multilingual tables**: `texts.toml` names English tables 6/5/4, while `strings.toml` groups
    dat005/007/009/011 and dat006/008/010/012 as language columns. The format does not say how a text
    entry relates to the other language columns. Proposal: name the group/row instead of (or with) the
    English file number.

## 12. Second pass

I rechecked every one of the 207 call sites against the source with a script that compares the
`GameText_*`/`DialogText_*` tokens and category expressions in each call with the keys in `messages.toml`,
and manually re-read all numbers. The second pass passed after **7 corrections**:

- Added the missing `door.locked-server` key for `Packetproces.cpp:3986` (the first catalogue pass had
  only the map `door.locked` key while the site list referenced the server key). (1)
- Corrected the `message.locker_full_text` value description from "locker upgrade level" to the packet
  capacity field used by `Packetproces.cpp:3998-4004`. (2)
- Corrected the `sounds.toml` header path spelling (`game-0.3.29k`). (3)
- Corrected the count sentence: 3 dynamic Spell/Skill call sites + 4 Action/Hotkey sites + 12-key
  paperdoll hover = 225 key references (was wrongly called five hover sites). (4)
- Corrected `paperdoll.cannot-equip`: it is reached by dropping a non-wearable item, not "not currently
  reachable"; the message itself is suppressed. (5)
- Corrected the site note for `Sys_mouse.cpp:2785`: it does close the player menu (removed "keeps?
  closes"). (6)
- Corrected the second-pass call-site count from six to seven (`Ctrl_inventory.cpp:232,278,304,311`,
  `Ctrl_skills.cpp:150`, `Ctrl_spells.cpp:208,871`). (7)

All 7 dynamic-category call sites resolve to the expected Action/Hotkey and Spell/Skill variants; all
155 keys are used and all 207 calls are mapped; no unresolved `{text:...}` or `{message.*}` token. I
also re-read the sound numbers and fixed text checks: `Ctrl_settings` help hover has no guard;
`Packetproces` chest locked plays Select rather than Locked. No other number changed.

### Coverage summary

- `ShowStatusMessage`: grep found 209 lines; 2 are declaration/definition, **207 are calls** in 21 `.cpp`
  files, all **207** accounted for in section 4 and 155 `messages.toml` entries.
- `texts.toml`: 667 entries (all 359 `GameText` constants, 28 numeric UI ids, 130 `DialogText` constants x
  title/body, 20 songs); all 113 text tokens used by messages resolve; all 38 status-message hints in
  existing screens mapped; 3 non-status menu hints listed; 5 unused `GameText` and 1 unused `DialogText`
  constants included and named.
- Map objects: table in section 5; hover status messages in original = 0; only floating name labels for
  player, NPC and ground item.

