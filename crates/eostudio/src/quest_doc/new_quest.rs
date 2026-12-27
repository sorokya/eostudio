//! Starting-point templates for New Quest…. Each template produces a quest that validates
//! cleanly in the project's dialect and uses the catalogue's real action/rule calls.

use eostudio_core::keys::Key;
use eostudio_quest::Dialect;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QuestStartingPoint {
    Blank,
    Talk,
    Kill,
    Fetch,
    Deliver,
}

impl QuestStartingPoint {
    pub const ALL: [QuestStartingPoint; 5] = [
        QuestStartingPoint::Blank,
        QuestStartingPoint::Talk,
        QuestStartingPoint::Kill,
        QuestStartingPoint::Fetch,
        QuestStartingPoint::Deliver,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Blank => "Blank",
            Self::Talk => "Talk to Someone",
            Self::Kill => "Kill Monsters",
            Self::Fetch => "Fetch an Item",
            Self::Deliver => "Deliver an Item",
        }
    }

    pub fn index(self) -> usize {
        Self::ALL
            .iter()
            .position(|point| *point == self)
            .unwrap_or(0)
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Self::Blank)
    }

    pub fn needs_npc(self) -> bool {
        !matches!(self, Self::Blank | Self::Fetch)
    }

    pub fn npc_behavior(self) -> bool {
        matches!(self, Self::Talk | Self::Deliver)
    }

    pub fn needs_item(self) -> bool {
        matches!(self, Self::Fetch | Self::Deliver)
    }

    pub fn needs_amount(self) -> bool {
        matches!(self, Self::Kill | Self::Fetch | Self::Deliver)
    }
}

/// Inputs for a starting-point template.
#[derive(Debug, Clone)]
pub struct TemplateInput {
    pub title: String,
    pub npc: Option<Key>,
    pub npc_label: String,
    pub item: Option<Key>,
    pub item_label: String,
    pub amount: i64,
}

fn escape_string(text: &str) -> String {
    text.replace(['\r', '\n'], " ")
        .replace('"', "'")
        .trim()
        .to_owned()
}

fn main_block(dialect: Dialect, title: &str) -> String {
    let title = escape_string(title);
    match dialect {
        Dialect::Original => format!("Main\n{{\n\tquestname \"{title}\"\n\tversion 2\n}}\n\n"),
        Dialect::EoPlus => format!("main\n{{\n\tquestname \"{title}\"\n\tversion 2\n}}\n\n"),
    }
}

fn state_name(dialect: Dialect, name: &str) -> String {
    match dialect {
        Dialect::Original => name.to_owned(),
        Dialect::EoPlus => name.to_ascii_lowercase(),
    }
}

/// Builds the quest source for `point` in `dialect`.
///
/// The flows follow how the servers execute quests:
/// - Talking to a quest NPC shows the current state's `AddNpcText`/`AddNpcInput`
///   pages (`eo-verity/server/src/game/Packets.cpp:5486-5526`;
///   `etheos/src/handlers/Quest.cpp:41-48,62-75`; `etheos/src/quest.cpp:416-434`).
/// - A dialog OK triggers `TalkedToNpc` and a link triggers `InputNpc`
///   (`eo-verity/client/game-0.3.29k/Packetoperations.cpp:646-667`,
///   `eo-verity/server/src/game/Packets.cpp:5383-5393`;
///   `etheos/src/handlers/Quest.cpp:157-181`, `etheos/src/quest.cpp:1049-1063`).
/// - Entering a state runs its actions (`ShowHint`, `RemoveItem`, `GiveItem`, `End`, ...)
///   immediately (`eo-verity/server/src/game/Packets.cpp:6951-7041,7060-7085`;
///   `etheos/src/eoplus/context.cpp:40-128`, `etheos/src/quest.cpp:439-550`).
/// - `GotItems` and `KilledNpcs` are checked on inventory changes and kills
///   (`eo-verity/server/src/game/Packets.cpp:6849-6908`;
///   `etheos/src/quest.cpp:1095-1107`, `etheos/src/character.cpp:880-930`).
///
/// So text is only seen when the player talks to the NPC in that state, and a state whose
/// action is `End()` closes the quest before any text in it can be read. The Deliver
/// template therefore talks to one NPC to accept, waits for the items, talks to the same
/// NPC again to hear thanks, and only then removes the items and ends.
pub fn template(dialect: Dialect, point: QuestStartingPoint, input: &TemplateInput) -> String {
    let title = if input.title.trim().is_empty() {
        "New Quest"
    } else {
        input.title.trim()
    };
    let mut out = main_block(dialect, title);
    let npc_key = input
        .npc
        .as_ref()
        .map(|key| key.as_str().to_owned())
        .unwrap_or_default();
    let npc_label = if input.npc_label.trim().is_empty() {
        "the NPC".to_owned()
    } else {
        escape_string(&input.npc_label)
    };
    let item_key = input
        .item
        .as_ref()
        .map(|key| key.as_str().to_owned())
        .unwrap_or_default();
    let item_label = if input.item_label.trim().is_empty() {
        "the item".to_owned()
    } else {
        escape_string(&input.item_label)
    };
    let amount = input.amount.max(1);
    let begin = state_name(dialect, "Begin");
    let collect = state_name(dialect, "Collect");
    let deliver = state_name(dialect, "Deliver");
    let done = state_name(dialect, "Done");

    match point {
        QuestStartingPoint::Blank => {
            out.push_str(&format!(
                "state {begin}\n{{\n\tdesc \"New quest\"\n\taction End()\n}}\n"
            ));
        }
        QuestStartingPoint::Talk => {
            out.push_str(&format!(
                "state {begin}\n{{\n\tdesc \"Talk to {npc_label}\"\n\taction AddNpcText(@npc:{npc_key}, \"Hello. I have a task for you.\")\n\taction AddNpcInput(@npc:{npc_key}, 1, \"I can help.\")\n\trule TalkedToNpc(@npc:{npc_key}) goto {done}\n\trule InputNpc(1) goto {done}\n}}\n\nstate {done}\n{{\n\tdesc \"All done\"\n\taction End()\n}}\n"
            ));
        }
        QuestStartingPoint::Kill => {
            out.push_str(&format!(
                "state {begin}\n{{\n\tdesc \"Kill {amount} \u{00d7} {npc_label}\"\n\trule KilledNpcs(@npc:{npc_key}, {amount}) goto {done}\n}}\n\nstate {done}\n{{\n\tdesc \"Monsters defeated\"\n\taction ShowHint(\"Well done.\")\n\taction End()\n}}\n"
            ));
        }
        QuestStartingPoint::Fetch => {
            out.push_str(&format!(
                "state {begin}\n{{\n\tdesc \"Fetch {amount} \u{00d7} {item_label}\"\n\trule GotItems(@item:{item_key}, {amount}) goto {done}\n}}\n\nstate {done}\n{{\n\tdesc \"Item collected\"\n\taction RemoveItem(@item:{item_key}, {amount})\n\taction End()\n}}\n"
            ));
        }
        QuestStartingPoint::Deliver => {
            out.push_str(&format!(
                "state {begin}\n{{\n\tdesc \"Talk to {npc_label}\"\n\taction AddNpcText(@npc:{npc_key}, \"Please bring me {amount} \u{00d7} {item_label}.\")\n\taction AddNpcInput(@npc:{npc_key}, 1, \"I will bring them.\")\n\trule TalkedToNpc(@npc:{npc_key}) goto {collect}\n\trule InputNpc(1) goto {collect}\n}}\n\n\
state {collect}\n{{\n\tdesc \"Collect {amount} \u{00d7} {item_label}\"\n\taction ShowHint(\"Bring {amount} \u{00d7} {item_label} to {npc_label}.\")\n\trule GotItems(@item:{item_key}, {amount}) goto {deliver}\n}}\n\n\
state {deliver}\n{{\n\tdesc \"Return to {npc_label}\"\n\taction AddNpcText(@npc:{npc_key}, \"Thank you for bringing me {amount} \u{00d7} {item_label}!\")\n\trule TalkedToNpc(@npc:{npc_key}) goto {done}\n}}\n\n\
state {done}\n{{\n\tdesc \"Delivery complete\"\n\taction RemoveItem(@item:{item_key}, {amount})\n\taction End()\n}}\n"
            ));
        }
    }
    out
}
