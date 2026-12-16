# Combat and character formulas

Specification of the combat, character-stat, progression, element, spell, and experience
formulas of the original Endless Online server as rebuilt in eo-verity, together with how
EOSERV's `formulas.ini` expresses the same calculations.

Sources and citation keys:

- `V/` = `../eo-verity/server/src/game/` (the eo-verity server; read-only for this task)
- `VC/` = `../eo-verity/compat/core/src/` and `VCI/` = `../eo-verity/compat/core/include/compat/` (eo-verity's Borland C++Builder 5 compatibility layer)
- `VS/` = `../eo-verity/server/sql/` (eo-verity's original schema)
- `T/` = `../etheos/src/` (EOSERV/etheos source)
- `TD/` = `../etheos/data/` (etheos defaults, including `formulas.ini`)
- `P/` = `crates/eostudio-core/presets/0.3.x/` (the EO Studio 0.3.x preset field definitions)

**Verified** means the rule is read directly from the cited code. **Inferred** marks a
consequence of C++/ABI/protocol behaviour or a naming/design interpretation that is not
stated explicitly in the cited code.

Numeric conventions used throughout this document:

- C++ integer division on non-negative values truncates toward zero (the same as floor);
  all divisions in these formulas are integer divisions unless a floating literal or cast is
  shown.
- Assigning a floating-point expression to an `int`/`short` truncates toward zero
  (`static_cast<int>`/implicit conversion).
- `random(n)` is the Borland C++Builder 5 RTL helper used by the original server, not a
  uniform `std::uniform_int_distribution`. It is described exactly in §0.1.
- "Clamp" means the explicit `if` bounds in the cited code, not a hypothetical generic
  clamp.

## 0. Shared helpers, types and random numbers

### 0.1 The original server's random number generator

The server calls the global `random(n)` from the C++Builder 5 RTL. eo-verity reproduces it
in `VCI/BorlandRandom.h:1-11` and `VC/BorlandRandom.cpp:25-71`:

```cpp
// VC/BorlandRandom.cpp:25-71
int RandomState::Rand()
{
    lo_ = kRandMultiplier * lo_ + kIncrement;
    return static_cast<int>((lo_ >> kRandShift) & kRandMask);
}

long RandomState::Lrand()
{
    std::uint64_t s = (std::uint64_t{hi_} << 32U) | lo_;
    s = s * kLrandMultiplier + 1U;
    lo_ = static_cast<std::uint32_t>(s);
    hi_ = static_cast<std::uint32_t>(s >> 32U);
    return static_cast<long>(hi_ & 0x7FFFFFFFU);
}

int RandomState::Random(int num)
{
    if (num == 0)
        return 0;
    const auto r = static_cast<std::int32_t>(Lrand());
    return static_cast<int>(r % static_cast<std::int32_t>(num));
}
```

Exact constants and state (`VC/BorlandRandom.cpp:9-18`): multiplier of `Rand` is
`0x015A4E35`, mask `0x7FFF`, shift `16`; `Lrand` multiplier is
`(uint64_t{0x015A} << 32) | 0x4E35` = `0x0000015A00004E35`, increment `1`, mask
`0x7FFFFFFF`. State is two `uint32_t` halves `lo` and `hi`; a fresh thread starts with
`lo=1, hi=0` (`VCI/BorlandRandom.h:32-38`). `srand(seed)` sets `lo=seed, hi=0` and then draws
one `Rand()`; `randomize()` calls `srand((unsigned)time(nullptr))` (`VC/BorlandRandom.cpp:43-61`).

Consequences that matter for a bit-for-bit simulator:

- `random(n)` is **0-based, exclusive upper bound**: values `0 .. n-1`, because it is
  `Lrand() % n`. It is not exactly uniform (modulo bias of a 31-bit value modulo `n`).
- For `n == 0`, `random(0)` returns `0` without advancing the state
  (`VC/BorlandRandom.cpp:65-69`).
- Each `random(n)` consumes the same one `Lrand()` step regardless of `n`
  (`VC/BorlandRandom.cpp:31-40`); `n == 0` consumes **no** `Lrand()` step
  (`VC/BorlandRandom.cpp:65-69`).
- RNG state is per-thread (`thread_local` default and optional override,
  `VC/BorlandRandom.cpp:19-20, 73-78`); in the server the game/NPC timers use the thread on
  which the VCL timer runs.
- All draws in a single formula are sequential and observable in the order given in this
  document; a miss still consumes the hit roll but not the damage roll where the damage
  roll is inside the hit branch (for example `V/Packets.cpp:9302-9314`).

### 0.2 Shared integer types and encodings

- Player combat stats are signed 16-bit `short` (`V/Player.h:149-159`); NPC runtime stats
  are `int` (`V/Npc.h:29-39`), loaded from 16-bit ENF fields (`V/Npcvalues.cpp:289-314`).
  Player `adj_*`, `equip_*_bonus`, `max_hp`, `max_tp`, `max_sp`, `weight_current`,
  `weight_max`, `stat_points`, `skill_points` are `int` (`V/Player.h:131-179`).
- Elements are numbered 0..6: `None=0, Light=1, Dark=2, Earth=3, Wind=4, Water=5, Fire=6`
  (`V/Itemvalues.h:16-25`; same enum in `V/Constants.h:4` as `ELEMENT_COUNT 7`; preset
  enum `P/items.toml:9-16`, `P/npcs.toml:9-16`, `P/spells.toml:9-16`).
- EO number encoding uses base 253 (`EO_NUMBER_BASE`, `V/Constants.h:6`); the stats
  displayed in packets are two-byte encoded values, so 64000 fits below 253² = 64009
  (`V/Constants.h:7,9`). This is the reason for the 64000 caps in `V/Player.cpp:192-197`
  (cap itself verified; rationale inferred).

## 1. Character stats and progression

### 1.1 Stored base values and a newly created character

Characters persist base values in the database and are loaded on login:

- `base_hp` ← `hp_max`, `base_tp` ← `mp_max`, `base_sp` ← `sp_max`
  (`V/Packets.cpp:7177-7181`); `level`, `experience`, `stat_points`, `skill_points`,
  six `base_*` stats, and all 15 equipment slot ids are read from the character row
  (`V/Packets.cpp:7166-7208`).
- Character creation hard-codes class `1`, `hp_max=10, hp_now=10, mp_max=10, mp_now=10,
  sp_max=20` (`V/Packets.cpp:6322-6338`). The insert omits `level`, `experience`, stats and
  points, whose DB defaults are `level=0`, `experience=0`, `stat_points=0`,
  `skill_points=0`, all `stat_*=0` (`VS/schema.mysql.sql:45-73`). Therefore a fresh
  character starts at level 0 with 10 base HP, 10 base TP, 20 base SP and 0 in all six
  base stats (`V/Packets.cpp:6337-6338`, `VS/schema.mysql.sql:45-73`).
- `stat_points` and `skill_points` are also saved verbatim
  (`V/Players.cpp:299-300`). There is no explicit upper cap on `base_*` in the server code
  (`V/Packets.cpp:5704-5744`); the only limits are the DB integer columns and EO protocol
  widths (`V/Player.h:168-179`, `P/classes.toml:41-105`).

(**Verified** for stored values and creation; **inferred** only that the DB default rows are
the effective new-character values because the insert omits those columns.)

### 1.2 Effective stats: base + equipment + class

Order of calculation (all **verified** by the cited code):

1. `Player::CalculateAdjStats()` sets
   `adj_stat = base_stat + equip_stat_bonus` for STR, WIS, INT, AGI, CON, CHA
   (`V/Player.cpp:160-168`).
2. `Packets::Player_CalculateStats()` adds the class record's six stats to the already
   adjusted stats: `adj_strength += cls.str`, `adj_intelligence += cls.intl`,
   `adj_wisdom += cls.wis`, `adj_agility += cls.agi`, `adj_constitution += cls.con`,
   `adj_charisma += cls.cha` (`V/Packets.cpp:8413-8419`). Thus
   `adj_x = base_x + equip_bonus_x + class.x` when called after `CalculateAdjStats`.
3. The same function subtracts the previously stored class-derived min/max damage,
   accuracy, evasion, armor (`V/Packets.cpp:8420-8429`), recomputes them from the new
   `adj_*` values by `stat_group` (§1.3), and adds them back to
   `min_damage/max_damage/accuracy/evasion/armor` (`V/Packets.cpp:8463-8467`).

All call sites perform `CalculateAdjStats()` before `Player_CalculateStats()`: login
(`V/Packets.cpp:7222-7225`), equip/unequip (`V/Packets.cpp:3128-3130, 3206-3208`), stat
reset (`V/Packets.cpp:5635-5637`), stat point spend (`V/Packets.cpp:5723-5725`), quest
SetClass (`V/Packets.cpp:7045-7047`), and cursed-item removal (`V/Packets.cpp:2579-2581`).
Because `Player_CalculateStats` mutates `adj_*` by adding `cls.*` each time, calling it
twice without an intervening `CalculateAdjStats` would add the class stats twice
(**verified** from `V/Packets.cpp:8414-8419` and `V/Player.cpp:162-167`).

Class base stats are the `classes.toml` fields `str`, `intl`, `wis`, `agi`, `con`, `cha`
(`P/classes.toml:41-105`), loaded from ECF bytes `buf[2..13]` (`V/Classvalues.cpp:98-112`;
EOSERV reads the same fields at `T/eodata.cpp:390-395`). `classes.toml:parent_type` is
the ECF byte used for class requirements and parent chains
(`P/classes.toml:18-29`, `V/Classvalues.cpp:120-131`); `classes.toml:stat_group` is the
ECF `type` byte used for the combat stat group (`P/classes.toml:31-39`,
`V/Classvalues.cpp:98-105`; EOSERV calls it `ecf.type`, `T/eodata.cpp:387-388`).

Stat point spending (`V/Packets.cpp:5703-5744`):

- Requires `stat_points >= 1` and a stat id in `StatId_Str .. StatId_Cha`; decrements
  `stat_points` by 1 and increments exactly one of `base_strength`, `base_intelligence`,
  `base_wisdom`, `base_agility`, `base_constitution`, `base_charisma` by 1
  (**verified**).
- Each level grants `+3` stat points and `+4` skill points
  (`V/Players.cpp:1457-1461`). The stat/skill reset (Junk) sets base stats to 0, clears
  spells, and restores `stat_points = 3 * level`, `skill_points = 4 * level`
  (`V/Packets.cpp:5600-5637`), so total points at level L are 3L and 4L.
- One skill point raises a known spell by one level; the check rejects spell level > 99
  before raising, so stored spell level reaches at most 100 (`V/Packets.cpp:5746-5755`,
  `V/Players.cpp:904-913`). **Spell level is not used by any combat or heal calculation**
  (grep of the only `Player_GetSpellLevel` call site: `V/Packets.cpp:5751`; only getters
  used in `V/Packets.cpp:9578-9579, 9606, 9924-9926, 9982-9984` are type/tp/hp/cooldown,
  and `V/Packets.cpp:9521` reads `SkillValues::GetCastTime`).
- No cap on `stat_points`/`skill_points` or base stats exists in the server code
  (`V/Players.cpp:1457-1478`, `V/Packets.cpp:5703-5744`).

### 1.3 Class stat groups

The class record's `stat_group` byte selects one of four groups; any other value (including
`4`, the reserved/Peasant value in `formulas.ini`) matches none of the `if` blocks and gives
zero class-derived damage/accuracy/evasion/armor (`V/Packets.cpp:8430-8462`). Every group
uses integer division (`V/Packets.cpp:8431-8462`):

| `stat_group` | Names in `formulas.ini` | `class_min_damage` | `class_max_damage` | `class_accuracy` | `class_evasion` | `class_armor` |
|---|---|---|---|---|---|---|
| 0 | Melee | `adj_str / 3` | `adj_str / 3` | `adj_agi / 3` | `adj_agi / 5` | `adj_con / 4` |
| 1 | Rogue | `adj_str / 5` | `adj_str / 5` | `adj_agi / 3` | `adj_agi / 3` | `adj_con / 4` |
| 2 | Magic | `adj_int / 3` | `adj_int / 3` | `adj_wis / 3` | `adj_agi / 4` | `adj_con / 5` |
| 3 | Archer | `adj_str / 6` | `adj_str / 6` | `adj_agi / 5` | `adj_agi / 4` | `adj_con / 5` |
| anything else (4, 255, ...) | Peasant for 4 | 0 | 0 | 0 | 0 | 0 |

Citation: the five group bodies are `V/Packets.cpp:8431-8462`; the names in the second
column are comments in `TD/formulas.ini:38-66` (**verified** mapping of numbers; names are
from EOSERV's comments, **inferred** as labels for the original server, which has no names
in code). Note that `adj_str/int/agi/con` already include the class's own ECF stats
(§1.2), so the class's stat fields feed the group formulas too (`V/Packets.cpp:8414-8419`,
`V/Packets.cpp:8431-8462`).

Clean infix definitions (all divisions integer, `adj_*` = effective stats):

```text
class_damage_both  = min_damage and max_damage contribution = group-specific:
  group 0: floor(adj_str/3)
  group 1: floor(adj_str/5)
  group 2: floor(adj_int/3)
  group 3: floor(adj_str/6)
  otherwise: 0
class_accuracy     = g0: floor(adj_agi/3); g1: floor(adj_agi/3); g2: floor(adj_wis/3); g3: floor(adj_agi/5); else 0
class_evasion      = g0: floor(adj_agi/5); g1: floor(adj_agi/3); g2: floor(adj_agi/4); g3: floor(adj_agi/4); else 0
class_armor        = g0: floor(adj_con/4); g1: floor(adj_con/4); g2: floor(adj_con/5); g3: floor(adj_con/5); else 0
```

### 1.4 HP, TP, SP and max weight

**Base growth per level** (`V/Players.cpp:1457-1478`). `Player_LevelUp` increments level
first, then:

```cpp
// V/Players.cpp:1459-1477
player->level++;
player->stat_points += 3;
player->skill_points += 4;
int hp_bonus = player->level / 10;
player->base_hp += 2;
player->base_hp += random(2);       // 0 or 1
player->base_hp += hp_bonus;
player->base_tp += 2;
player->base_tp += random(2);       // 0 or 1
int sp_bonus = player->level / 20;
player->base_sp++;
player->base_sp += sp_bonus;
if (player->base_hp > 64000) player->base_hp = 64000;
if (player->base_tp > 64000) player->base_tp = 64000;
if (player->base_sp > 64000) player->base_sp = 64000;
player->CalculateHP_TP_SP();
```

Clean infix for the level-up base increments, with `L` = the **new** level after increment:

```text
base_hp(L) = min(64000, base_hp(L-1) + 2 + random(2) + floor(L/10))
base_tp(L) = min(64000, base_tp(L-1) + 2 + random(2))
base_sp(L) = min(64000, base_sp(L-1) + 1 + floor(L/20))
```

Two RNG draws per level-up, in order: HP `random(2)`, then TP `random(2)`
(`V/Players.cpp:1463-1467`). Initial values are 10, 10, 20 (`V/Packets.cpp:6337-6338`).

**Derived maxima** (`V/Player.cpp:170-198`). The code is:

```cpp
// V/Player.cpp:171-198
void Player::CalculateHP_TP_SP()
{
    max_hp = base_hp;
    max_tp = base_tp;
    max_sp = base_sp;
    double level_mult = (level + 10) / 10;  // an int division: the level counts in steps of 10
    double con_bonus = adj_constitution * 1.25;
    double int_bonus = adj_intelligence * 1.25;
    double wis_bonus = adj_wisdom * 0.75;
    double sp_base_bonus = (adj_constitution + 1) / 3;
    double sp_extra_bonus = (adj_constitution + 1) / 3;
    max_hp = max_hp + level_mult * con_bonus;
    max_tp = max_tp + level_mult * int_bonus;
    max_tp = max_tp + level_mult * wis_bonus;
    max_sp = max_sp + level_mult * sp_base_bonus;
    max_sp = max_sp + level_mult * sp_extra_bonus;
    max_hp = max_hp + equip_bonus_hp;
    max_tp = max_tp + equip_bonus_tp;
    weight_max = adj_strength + 70;
    if (weight_max > WEIGHT_DISPLAY_MAX)   // 250 (V/Player.h:38)
        weight_max = WEIGHT_DISPLAY_MAX;
    if (max_hp > 64000) max_hp = 64000;
    if (max_tp > 64000) max_tp = 64000;
    if (max_sp > 64000) max_sp = 64000;
}
```

Clean infix, preserving the C++ integer/truncation points:

```text
level_mult = floor((level + 10) / 10)                 // int division, then widened to double
max_hp = trunc(base_hp + level_mult * (adj_con * 1.25)) + equip_bonus_hp
         capped at 64000
max_tp = trunc(trunc(base_tp + level_mult * (adj_int * 1.25))
                    + level_mult * (adj_wis * 0.75)) + equip_bonus_tp
         capped at 64000
max_sp = trunc(trunc(base_sp + level_mult * floor((adj_con + 1) / 3))
                    + level_mult * floor((adj_con + 1) / 3))    // both bonuses are the same int division
         capped at 64000
max_weight = min(250, adj_str + 70)                   // WEIGHT_DISPLAY_MAX = 250
```

Exact details to preserve:

- `(adj_constitution + 1) / 3` is **integer** division before conversion to `double`
  (`V/Player.cpp:180-181`). Thus SP scales with `floor((adj_con+1)/3)`, not a fractional
  value.
- Each assignment to `max_hp`, `max_tp`, `max_sp` is to an `int`, so fractional parts from
  the double products are truncated at each assignment (`V/Player.cpp:182-186`).
  `level_mult` is always a whole number because of its integer division (`V/Player.cpp:176`).
- `equip_bonus_hp` and `equip_bonus_tp` are added after the level/stat terms
  (`V/Player.cpp:187-188`); there is no equipment SP bonus field (`V/Player.h:160-161`).
- Caps are only upper bounds at 64000; no lower clamp is present
  (`V/Player.cpp:192-197`).
- `weight_max` is `adj_strength + 70`, capped at 250 (`V/Player.cpp:189-191`,
  `V/Player.h:38`). Attack and spell execution are refused when
  `weight_max + 2 < weight_current` (allowed up to `max + 2`;
  `V/Packets.cpp:9090-9091, 9511-9512`). This is the only encumbrance combat check.
- Regeneration (once per game minute): standing `hp += max_hp/10 + 1`,
  `tp += max_tp/10 + 1`; sitting `hp += max_hp/5 + 1`, `tp += max_tp/5 + 1`, each clamped
  to `max_hp`/`max_tp` (`V/Players.cpp:1378-1410`, invoked every 61st one-second tick at
  `V/Packets.cpp:168-184`). Sitting here is the `sitting` flag only, not `on_chair`
  (`V/Players.cpp:1384`). NPC regeneration is `max_hp/10 + 1` every 451 NPC ticks
  (`V/Npccontrol.cpp:102-103, 118-124`).

### 1.5 Equipment contributions

There are two paths that apply item fields:

1. **Login / full rebuild** `Player_ApplyEquipmentBonuses` (`V/Packets.cpp:8471-8872`),
   called once after loading character rows (`V/Packets.cpp:7212-7225`).
2. **Live equip / unequip** handlers add/subtract the same fields directly from the item
   record (`V/Packets.cpp:3112-3130, 3190-3208`), and cursed-item removal subtracts them
   (`V/Players.cpp:937-1265`).

For each equipped slot whose item's `type` matches the slot (`V/Packets.cpp:8481-8846`,
slot types in `V/Itemvalue.h:17-39`; item fields in `P/items.toml:101-201, 212-486`):

```text
if item.element < ELEMENT_COUNT(7):
    element_resistances[item.element] += item.element_damage
min_damage  += item.min_damage
max_damage  += item.max_damage
accuracy    += item.accuracy
evasion     += item.evade
armor       += item.armor
equip_bonus_hp += item.hp
equip_bonus_tp += item.tp
equip_strength_bonus    += item.str
equip_wisdom_bonus      += item.wis
equip_intelligence_bonus+= item.intl
equip_agility_bonus     += item.agi
equip_constitution_bonus+= item.con
equip_charisma_bonus    += item.cha
weight_current += item.weight        // login rebuild (V/Packets.cpp:8487 etc.)
```

Citations for the repeated block: boots `V/Packets.cpp:8481-8506`, accessory
`V/Packets.cpp:8507-8532`, gloves `V/Packets.cpp:8533-8558`, armor `V/Packets.cpp:8559-8584`,
belt `V/Packets.cpp:8585-8610`, necklace `V/Packets.cpp:8611-8636`, hat
`V/Packets.cpp:8637-8662`, shield `V/Packets.cpp:8663-8688`, weapon `V/Packets.cpp:8689-8714`,
ring1/ring2 `V/Packets.cpp:8715-8766`, armlet1/2 `V/Packets.cpp:8767-8818`, bracer1/2
`V/Packets.cpp:8819-8871`. Live equip does the same additions at `V/Packets.cpp:3112-3127`
and live unequip subtracts at `V/Packets.cpp:3190-3205`; note the live paths use
`item.strength/intelligence/wisdom/agility/constitution/charisma/evade`
(`V/Itemvalue.h:56-65`) and do **not** change `weight_current` (item moves between
inventory and equipment; total carried weight stays the same — **inferred** from absence of
weight changes in `V/Packets.cpp:3110-3130, 3188-3208`).

**Verified quirks in the original server:**

- `Player_ApplyEquipmentBonuses` adds `bracer1->min_damage` **twice**:
  `V/Packets.cpp:8826-8827` has two consecutive `player->min_damage += bracer1->min_damage;`
  lines. The live equip/unequip paths add/subtract it once (`V/Packets.cpp:3115, 3193`) and
  cursed removal subtracts once (`V/Players.cpp:1225`). This means a login rebuild of a
  character wearing a bracer in slot 1 gives +2× the item's `min_damage` after that
  login rebuild; live equip/unequip/stat recalculations do not rebuild from zero, so the
  extra copy persists for that session (unequip subtracts once, leaving one extra; a
  relogin rebuild applies the double again).
  **EO Studio decision (M4.7 Q1):** this is a server bug and is not inherited. The default
  `formulas.toml` `equip_min_damage` counts the bracer1 slot once, like every other
  equipment slot, and the simulator uses that sum.
- Item fields `return_damage` and the six explicit resistance fields
  `light_resistance, dark_resistance, earth_resistance, air_resistance, water_resistance,
  fire_resistance` are stored in `ItemValue` (`V/Itemvalue.h:59,66-71`,
  `V/Itemvalues.cpp:122-153`) but **never read** anywhere in `V/*.cpp` (grep shows only
  declarations/assignments in `V/Itemvalues.cpp`, `V/Itemvalues.h`, `V/Itemvalue.h`).
  The resistance array is populated only from `item.element`/`item.element_damage` above
  (`V/Packets.cpp:8484-8485`, `V/Packets.cpp:3113-3114`).
- `item.element < ELEMENT_COUNT` includes `element == 0` (`None`), so an item with
  `element=0` and nonzero `element_damage` still adds to `element_resistances[0]` (slot 0
  is never used by any element multiplier; `V/Gamecontrol.cpp:93-105` checks `element.x > 0`
  and the callers only check 1..6, e.g. `V/Packets.cpp:9322-9345`). (**Verified** code path;
  consequence **inferred**.)
- `item.return_damage` is never applied to damage returned to an attacker; the server has
  no damage-reflection code for items or NPCs (grep of `V/*.cpp` for `return_damage` finds
  only load/copy in `V/Itemvalues.cpp:122,141` and `V/Npcvalues.cpp:291,310`).
- `item.weight` is only used for the carried-weight total and inventory/container
  bookkeeping; it does not affect combat damage (`V/Packets.cpp:8487, 8700` etc).

Equipment stat requirements and class requirements are checked at equip time, not in combat
formulas: class via `ClassMatches(player->class_id, item.class_requirement)`, level via
`player->level < item.level_requirement`, and each `adj_*` against
`*_requirement` (`V/Packets.cpp:3087-3107`). `ClassMatches` follows `parent_type` links
until 0 (`V/Classvalues.cpp:120-131`).

### 1.6 Experience curve and levels

`Game::Exp_RequiredForLevel` (`V/Gamecontrol.cpp:17-24`) is:

```cpp
int Game::Exp_RequiredForLevel(int level)
{
    int required_exp = 0;
    if (level > 0)
        required_exp = level * 1.1 * (level * 1.1) * (level * 1.1) * 100.0;
    return required_exp;
}
```

Clean infix (for `level > 0`; for `level <= 0` it returns 0):

```text
exp_required(level) = trunc( ((level * 1.1) * (level * 1.1) * (level * 1.1)) * 100.0 )
                    // trunc toward zero of the double result; all factors are double because of 1.1
```

This is mathematically ≈ `133.1 * level^3` with truncation, not rounding. Examples:
level 1 = 133, level 2 = 1064 (133.1·8 = 1064.8), level 3 = 3593 (3593.7)
(computed from `V/Gamecontrol.cpp:22`; exact values depend on IEEE double evaluation of the
expression order shown). Level 252 = 2,130,000,364 fits signed 32-bit; level 253 =
2,155,458,268 > `INT_MAX` 2,147,483,647, so the conversion to `int` is out of range at
level 253 (C++ floating-to-int overflow is undefined; **inferred** practical ceiling from
`int` return type, `V/Gamecontrol.cpp:18-23`). The server has **no explicit max level
check**: `Player_TryLevelUp` loops while `Exp_RequiredForLevel(level + 1) <= experience`
with no upper bound (`V/Players.cpp:1444-1454`). The protocol encodes level in one byte in
welcome/character list packets (`V/Packets.cpp:1546, 1717, 7245`), so values above 255
cannot be represented normally (**inferred** protocol ceiling; the encoder can widen in
some places, `V/Constants.h:18-58`).

Progression mechanics:

- On kill (or quest/item exp), `Player_TryLevelUp` repeatedly calls `Player_LevelUp` until
  the next level requirement exceeds current experience (`V/Players.cpp:1445-1453`).
- Each level gives +3 stat points, +4 skill points, and the base HP/TP/SP growth in §1.4
  (`V/Players.cpp:1457-1478`).
- `experience` is added as an `int` and is saved in a 12-digit DB column
  (`V/Players.cpp:297`, `V/Packets.cpp:9392`); there is no explicit `MaxExp` clamp in
  eo-verity's `Player_TryLevelUp` path (contrast EOSERV's `MaxExp` default 2,000,000,000,
  `T/eoserv_config.cpp:145`). (**Verified** absence of clamp in the cited original path.)

**Level cap (EO Studio decision, M4.7 Q1).** `formulas.toml` carries `max_level = 253`
(see `Formulas::max_level`; older files without the key load the same default). The
experience table generated from `exp_to_level` covers levels `0..=max_level` and stops at
253; there are no rows above the cap. This matches the original overflow ceiling
(level 253 is the last level before the `int` requirement overflows) and EOSERV's
`std::array<int, 254> exp_table` (`T/world.hpp:132`, `T/world.cpp:519-523`). The simulator
clamps character levels to `1..=max_level`, validation reports any level field or map warp
level above `min(max_level, field encoding capacity)` as `level-above-cap`, and the preset
schema level fields declare the largest value their encoding can hold: the short-encoded
`items.level_requirement` and `spells.max_skill_level` declare `max = 253`, while the
char-encoded level fields (`npcs.level`, shop/inn thresholds and skill-master level
requirements) declare `max = 252`, so their spin boxes also stop at 252.

### 1.7 Simulator "Auto stats" rule (EO Studio)

The original server has no automatic stat allocation; the simulator therefore uses an
EO Studio rule for its **Auto stats** checkbox. Auto stats sets the six displayed stat
values to the class record's base stats (`classes.toml` `str`, `intl`, `wis`, `agi`, `con`,
`cha`) plus **3 stat points for each level from 2 to L**, i.e. `3 * max(0, L - 1)` points
(levels 0 and 1 add no points). Points are assigned one at a time round-robin in the class
stat group's main-stat order:

| `stat_group` | Main stats (round-robin order) |
|---|---|
| 0 (Melee), 1 (Rogue), 3 (Archer) | STR, AGI, CON |
| 2 (Magic) | INT, WIS, AGI, CON |
| anything else (Peasant/unknown) | STR, INT, WIS, AGI, CON, CHA |

The main stats are the stats each group's class-derived formulas read (§1.3). The simulator
treats the six values as the character's base stats including the class contribution:
because `Character::build` adds the class stats itself, the simulator subtracts the class's
base stats before building, so effective stats equal the displayed base stats plus equipment
bonuses. Unticking Auto stats keeps the computed values as editable manual base stats.

## 2. Player vs NPC and NPC vs player melee

### 2.1 Two percentage helpers: hit rate and armor penetration

Both helpers are in `V/Gamecontrol.cpp`. They share a shape: start at 50, map a difference
to a span, clamp to a floor/ceiling, then convert `double` to `int` (truncation toward
zero; all values are non-negative here).

**Hit rate helper** `Combat_CalcHitRate(int accuracy, int evade, double factor)`
(`V/Gamecontrol.cpp:59-90`):

```cpp
int Game::Combat_CalcHitRate(int accuracy, int evade, double factor)
{
    double result = 50.0;
    if (accuracy < evade) {
        double low_limit = evade;
        low_limit = low_limit - low_limit * factor;
        if (low_limit < 0.0) low_limit = 0.0;
        double accuracy_shortfall = evade - accuracy;
        double low_span = evade - low_limit;
        double low_rating = accuracy_shortfall / low_span * 30.0;
        if (accuracy < low_limit) result = 20.0;
        else result -= low_rating;
    }
    if (accuracy > evade) {
        double high_limit = evade;
        high_limit = high_limit * factor + high_limit + 1.0;
        double accuracy_excess = accuracy - evade;
        double high_span = high_limit - evade;
        double high_rating = accuracy_excess / high_span * 30.0;
        if (accuracy > high_limit) result = 80.0;
        else result += high_rating;
    }
    return result;                    // double -> int truncation
}
```

Clean infix (`a=accuracy`, `e=evade`, `f=factor`, all non-negative):

```text
combat_hit_rate(a,e,f):
  if a < e:
    low_limit = max(0, e - e*f)
    if a < low_limit: return 20
    return trunc( 50 - ((e - a) / (e - low_limit)) * 30 )
  if a > e:
    high_limit = e*f + e + 1
    if a > high_limit: return 80
    return trunc( 50 + ((a - e) / (high_limit - e)) * 30 )
  return 50
```

**Armor penetration helper** `Combat_CalcArmorPen(int avg_dmg, int armor, double factor)`
(`V/Gamecontrol.cpp:26-57`) is the same with `30.0` replaced by `40.0`, floor `10` instead
of `20`, ceiling `90` instead of `80`, and `acc/eva` replaced by `avg_dmg/armor`:

```text
combat_armor_pen(d,a,f):
  if d < a:
    low_limit = max(0, a - a*f)
    if d < low_limit: return 10
    return trunc( 50 - ((a - d) / (a - low_limit)) * 40 )
  if d > a:
    high_limit = a*f + a + 1
    if d > high_limit: return 90
    return trunc( 50 + ((d - a) / (high_limit - a)) * 40 )
  return 50
```

Properties (all **verified** by the algebra and code `V/Gamecontrol.cpp:27-90`):

- Equal attacker/defender stat returns exactly 50 (both helpers).
- `factor` controls the width: the value reaches the extreme when the relevant stat is
  `factor` times away (floor side) or `factor` times plus 1 above (ceiling side).
- Hit calls use `factor = 0.9`; damage armor calls use `factor = 0.8`
  (`V/Packets.cpp:9167-9172, 9302-9307, 9643-9651, 9759-9767`;
  `V/Npccontrol.cpp:407,414`).
- Division by zero is avoided for `e > 0` in hit rate (`low_span = e*(1-f) > 0`) and for
  `a > 0` in armor pen (`high_span = a*f+1 > 0`); if evade/armor is 0 and the comparison
  branch would divide by zero it cannot be entered with non-negative opponent stats except
  equal (0 == 0 returns 50) (`V/Gamecontrol.cpp:30-55, 63-88`).
- All stat values are `int` at these call sites; for player stats `short` promotes to `int`
  (`V/Player.h:149-153`; `V/Npc.h:29-33`).

**Which helper is used where (verified):**

| Attack path | Hit check helper | Hit factor | Armor helper | Armor factor | Citation |
|---|---|---|---|---|---|
| Player melee → NPC, or player → player PK melee | `Combat_CalcHitRate` | 0.9 | `Combat_CalcArmorPen` | 0.8 | `V/Packets.cpp:9167-9172, 9302-9307` |
| Player spell → NPC | **`Combat_CalcArmorPen`** | 0.9 | `Combat_CalcArmorPen` | 0.8 | `V/Packets.cpp:9759-9767` |
| Player spell → player on PK map | **`Combat_CalcArmorPen`** | 0.9 | `Combat_CalcArmorPen` | 0.8 | `V/Packets.cpp:9643-9651` |
| NPC → player | **`Combat_CalcArmorPen`** | 0.9 | `Combat_CalcArmorPen` | 0.8 | `V/Npccontrol.cpp:407-414` |

Note the important original-server quirk: spell hit checks and NPC hit checks call
`Combat_CalcArmorPen` (range 10..90) even though it is named "armor pen"; only player
melee calls `Combat_CalcHitRate` (range 20..80). The values are integer percentages
(`V/Gamecontrol.cpp:56, 89`).

### 2.2 Common damage-roll algorithm (melee and spells)

All damage paths use the same construction with slightly different `min`/`max` inputs and
armor target (`V/Packets.cpp:9171-9181, 9306-9316, 9650-9660, 9766-9776`;
`V/Npccontrol.cpp:414-423`). In C++ (player melee → NPC shown):

```cpp
// V/Packets.cpp:9306-9316
if (random(100) < npc_hit_rate)
{
    npc_hit_rate = GUI->game_control->Combat_CalcArmorPen(
        (attacker->min_damage + attacker->max_damage) / 2, (*npc)->armor, 0.8);
    double scaled_damage = attacker->min_damage;
    if (scaled_damage < 1.0)
        scaled_damage = 1.0;
    scaled_damage = 0.01L * scaled_damage;
    scaled_damage = npc_hit_rate * scaled_damage;
    scaled_damage = random(attacker->max_damage - attacker->min_damage + 2) + scaled_damage;
    npc_hit_damage = scaled_damage;             // double -> int truncation
    if (npc_hit_damage < 1)
        npc_hit_damage = 1;
}
```

Clean infix, given integer `min`, `max`, `armor`, and hit flag:

```text
avg = floor((min + max) / 2)                    // integer division (positive inputs)
pen = combat_armor_pen(avg, armor, 0.8)          // integer 10..90
base_term = 0.01 * max(min, 1)
R = random(max - min + 2)                        // integer in 0 .. (max - min + 1)
if not hit:
    damage_after_armor = 0
else:
    damage_after_armor = max(1, trunc(pen * base_term + R))
```

Key exactness points:

- `random(max - min + 2)` yields `max - min + 2` possible values `0..max-min+1`
  (**verified** from `random(n)` definition §0.1 and each call argument
  `V/Packets.cpp:9178, 9313, 9657, 9773`, `V/Npccontrol.cpp:420`). Thus the range includes
  one value above `max - min` (the upper endpoint is inclusive and one extra integer is
  possible).
- The armor helper uses the **integer average** `(min + max) / 2` (truncated), not the
  fractional average (`V/Packets.cpp:9306-9307`, `V/Npccontrol.cpp:414`).
- `0.01L` is a `long double` literal; with MSVC/BCB x87 `long double` on x86, the
  intermediate is evaluated at long-double precision and then assigned to `double` and
  then `int` (`V/Packets.cpp:9308-9314`). For ordinary values the displayed expression
  is exact; preserving the exact literal/assignment order is safest for bit-for-bit
  replication on x86 (**verified** code text; x87 rounding detail **inferred** from the
  Borland build).
- The minimum clamp is applied after the truncation: `if (damage < 1) damage = 1`
  (`V/Packets.cpp:9315-9316`).
- A miss leaves damage 0; element and back-bonus code still runs on 0 (multiplying 0
  stays 0; `V/Packets.cpp:9318-9349`).

### 2.3 Player melee versus NPC

**Preconditions and targeting** (`V/Packets.cpp:9083-9300`):

- Requires logged in, map id > 0, and `weight_max + 2 >= weight_current`
  (`V/Packets.cpp:9086-9091`).
- Attacker may not be sitting or on a chair (`V/Packets.cpp:9096-9097`); a sitting target
  is **not** given any special to-hit modifier on player melee (no target sitting check in
  the player attack block; compare NPC attack §2.4) (`V/Packets.cpp:9160-9209`,
  `V/Packets.cpp:9248-9360`).
- Client clock: `elapsed = attack_tick - last_client_tick`; a negative elapsed across the
  wrap threshold `CLIENT_TICK_WRAP_MIN = 7500000` is treated as 44; if `elapsed < 44`
  (44 hundredths of a second = 0.44 s) the attack is rejected (`V/Packets.cpp:50,
  9100-9107`). Server-side action pacing is in §2.6.
- Direction byte is decoded and must be 0..3 (`V/Packets.cpp:9129-9134`).
- Reach starts at 1; if `weapon_map->IsRangedWeapon(attacker->weapon_graphic_id)` it is 6
  tiles, except Harp and Guitar which set reach 0 and cannot hit
  (`V/Packets.cpp:9132-9142`). Ranged graphic ids are Bow 42, Crossbow 43, Harp 49,
  Guitar 50, Gun 58, ScavBow 73 (`V/Weaponmap.h:16-24`, `V/Weaponmap.cpp:16-23`). Ranged
  detection is by **weapon graphic**, not `items.toml:subtype` (**verified** in
  `V/Packets.cpp:9136`, `V/Weaponmap.cpp:16-23`).
- A weapon with `subtype == 1` (Ranged) requires a shield item with `subtype == 2`
  (Arrows); otherwise the attack returns without hitting
  (`V/Packets.cpp:9143-9146`; subtype definitions `P/items.toml:52-57`).
- On a PK map (`map_type == 3`, constant `MAP_TYPE_PK` at `V/Packets.cpp:51`) the code
  first searches each tile along the ray for a player on the map who is not a party member
  and resolves a player hit instead (`V/Packets.cpp:9148-9246`); this uses the same melee
  hit/damage helpers and is detailed below.
- Otherwise each tile along the ray is checked in order: off-map or blocked tile stops the
  swing; the first living NPC whose id has `npc_type` in 1..5 is attacked
  (`V/Packets.cpp:9247-9300`). An NPC being chased by a different player (and not the
  attacker's party member) rejects the attack as contested (`V/Packets.cpp:9286-9299`).
- `npc_type` is loaded from ENF (`V/Npcvalues.cpp:289-302, 367-381`) and preset enum values
  are Friendly=0, Passive=1, Aggressive=2, Reserved3..5=3..5, Shop=6, etc.
  (`P/npcs.toml:18-35`). The server's "types 1 to 5 fight" check is
  `npc_type.x > 0 && npc_type.x < 6` (`V/Packets.cpp:9282-9284`).

**Hit and damage for player → NPC** (`V/Packets.cpp:9301-9349`):

```text
hit_rate = combat_hit_rate(player.accuracy, npc.evade, 0.9)   // integer 20..80
if random(100) < hit_rate:
    pen = combat_armor_pen(floor((player.min_damage + player.max_damage) / 2), npc.armor, 0.8)
    R = random(player.max_damage - player.min_damage + 2)
    damage = max(1, trunc(pen * 0.01 * max(player.min_damage, 1) + R))
else:
    damage = 0
```

Then, in order:

1. **Element multiplier** if `attacker->weapon_item_id > 0`: look up weapon
   `element`/`element_damage` (`V/Itemvalues.cpp:216-228`), force
   `npc_hit_element.element_damage = 0` (`V/Packets.cpp:9320-9321`), then for element 1..6
   multiply `damage` by `combat_element_mult(...)` using the mapping in §5
   (`V/Packets.cpp:9322-9345`). The multiplication result assigned back to `int` truncates
   (`V/Packets.cpp:9322-9325`). Note the weapon's own `element_damage` is **not** used as
   the `element.y` argument here; it was added to `player.element_resistances[element]` on
   equip, and that resistance array entry is passed as `atk_power` (§5).
2. **Facing/full-HP bonus**: if `npc.facing == attacker.direction` **or**
   `npc.hp == npc.max_hp`, then `damage += damage / 2` (integer division)
   (`V/Packets.cpp:9347-9349`). This is the original server's only "critical/back" rule for
   player melee; there is no random critical roll anywhere in `Attack_Execute`
   (**verified** absence in `V/Packets.cpp:9083-9502`).
3. Boss children are aggroed if `npc.boss > 0` (`V/Packets.cpp:9350-9351`).
4. NPC becomes aggressive, `leash_timer = random(50) + 100` (range 100..149), and if fewer
   than 2 NPCs are chasing this player and `behavior_id == 0` (`!npc_type.y`), its
   `chase_target_id` becomes the attacker (`V/Packets.cpp:9352-9357`).
5. `npc.hp -= damage`; `hp_percent = 100 * npc.hp / npc_values.GetMaxHp(npc.id)` (integer
   division; may be negative on overkill) (`V/Packets.cpp:9358-9359`). Player damage is
   **not** capped at remaining NPC HP; the kill packet reports full `damage` (overkill) and
   death checks `npc.hp < 1` (`V/Packets.cpp:9362, 9386`).
6. If dead, XP, drop, death stamp, alive=false, child-kill, and corpse removal
   (§4); otherwise damage result broadcast (`V/Packets.cpp:9361-9421, 9422-9434`).
   The `hp_percent` in the result packet is `100 * hp / max_hp` from line 9359.

**Player → player melee on a PK map** (`V/Packets.cpp:9147-9246`) is the same sequence with
the target player's `evasion`, `armor`, and `element_resistances`:

- `pk_hit_rate = combat_hit_rate(attacker.accuracy, target.evasion, 0.9)`; hit roll
  `random(100) < pk_hit_rate`; damage computed with `attacker.min/max_damage` and
  `target.armor` using §2.2 (`V/Packets.cpp:9166-9182`).
- Weapon element uses `attacker->element_resistances[attacker_element]` against
  `target->element_resistances[mapped opponent]` (`V/Packets.cpp:9183-9205`; mapping §5).
  Again weapon `element_damage` is zeroed before the call (`V/Packets.cpp:9186`).
- Back bonus: if `target.direction == attacker.direction`, `damage += damage / 2`; there is
  no full-HP bonus in the PK path (`V/Packets.cpp:9206-9208`).
- Target HP is clamped to `min(hp, max_hp)` then `< 1` becomes `0`; if dead, respawn and
  quest trigger (`V/Packets.cpp:9209-9239`). Damage is reported in the packet, and the
  target's gamebar is updated (`V/Packets.cpp:9220-9234`).
- The PK path is resolved before NPC search, even if the direction is not a valid PK map
  attack; it does not skip party members when searching (`!attacker->IsPartyMember`, so
  party members are not valid PK targets; `V/Packets.cpp:9163-9164`).

### 2.4 NPC versus player

`NpcController::Npc_AttackPlayer` (`V/Npccontrol.cpp:403-489`) runs for an aggressive
NPC at distance ≤ 1 (§2.5):

```cpp
// V/Npccontrol.cpp:405-453 (abridged to formulas)
int accuracy = GUI->game_control->Combat_CalcArmorPen(npc->accuracy, player->evasion, 0.9);
int damage = 0;
if (player->on_chair || player->sitting)
    accuracy = 100;
if (random(100) < accuracy) {
    accuracy = GUI->game_control->Combat_CalcArmorPen(
        (npc->min_damage + npc->max_damage) / 2, player->armor, 0.8);
    double scaled_damage = npc->min_damage;
    if (scaled_damage < 1.0) scaled_damage = 1.0;
    scaled_damage = 0.01L * scaled_damage;
    scaled_damage = accuracy * scaled_damage;
    scaled_damage = random(npc->max_damage - npc->min_damage + 2) + scaled_damage;
    damage = scaled_damage;
    if (damage < 1) damage = 1;
}
// element block (see §5)
if (npc->facing == player->direction)
    damage += damage / 2;
// ... NPC turns to face player ...
player->hp -= damage;
if (player->hp <= 0) { player->dead = true; player->hp = 0; }
```

Clean infix:

```text
npc_hit_percent = (player.sitting or player.on_chair) ? 100
                                                       : combat_armor_pen(npc.accuracy, player.evasion, 0.9)
if random(100) < npc_hit_percent:
    pen = combat_armor_pen(floor((npc.min_damage + npc.max_damage) / 2), player.armor, 0.8)
    R = random(npc.max_damage - npc.min_damage + 2)
    damage = max(1, trunc(pen * 0.01 * max(npc.min_damage, 1) + R))
else:
    damage = 0
damage = apply_npc_element(damage, npc, player)                 // §5
if npc.facing == player.direction:
    damage += floor(damage / 2)
player.hp = max(0, player.hp - damage)                         // if <=0: dead=true, hp=0
```

Details:

- Sitting/on-chair target: `accuracy` is overwritten with 100 before the roll; because
  `random(100)` returns 0..99, `random(100) < 100` is always true (always hits)
  (`V/Npccontrol.cpp:409-412`, §0.1).
- Otherwise the hit chance is `Combat_CalcArmorPen(npc.accuracy, player.evasion, 0.9)`,
  range 10..90, **not** `Combat_CalcHitRate` (`V/Npccontrol.cpp:407`,
  `V/Gamecontrol.cpp:26-57`). The variable named `accuracy` is then reused for the armor
  penetration percentage (`V/Npccontrol.cpp:414-423`).
- NPC element uses `npc->element_weakness` and `npc->element_weakness_damage_table` rather
  than the ENF `element`/`element_damage` fields; see §5 for exact mapping and unused
  fields (`V/Npccontrol.cpp:425-449`, `V/Mapcontrol.cpp:939-943`).
- Back/facing bonus: `npc.facing == player.direction` adds `damage / 2` (integer floor).
  There is no full-HP condition for NPC attacks (`V/Npccontrol.cpp:450-452`). Note the NPC
  then turns to face the player after resolving the hit (`V/Npccontrol.cpp:453-467`).
- Player HP subtraction is not capped to `max_hp` upward and goes straight to `hp -=
  damage`, then if `<=0` sets `dead=true, hp=0` (`V/Npccontrol.cpp:468-473`). `hp_percent
  = 100 * hp / max_hp` integer (`V/Npccontrol.cpp:474`). `stats_dirty` is set so the
  client receives the new HP/TP in the next NPC packet (`V/Npccontrol.cpp:475,
  355-368`).
- No critical roll; same random draw order: hit roll then (if hit) damage roll
  (`V/Npccontrol.cpp:412, 420`). If miss, damage = 0 and element/back still process 0.

### 2.5 NPC attack rate, movement and range

**Tick clock.** The VCL timer runs every 10 ms nominal; it calls `NpcController::Tick()`
every 20 timer ticks = 200 ms nominal (`V/MainForm.cpp:215-230`). Comments in the server
also state the 200 ms period (`V/Npccontrol.cpp:38`). The simulator should treat it as a
200 ms step; actual wall-clock jitter is **inferred** and irrelevant to a discrete
simulator.

**NPC action period** (`V/Npc.cpp:10-28`, `V/Npccontrol.cpp:39-49, 164-283`):

- `NpcController::Tick` increments `act_counter` each call; `act_counter` wraps to 0 when
  it exceeds 23, so its values are 1..24 (`V/Npccontrol.cpp:41-42, 313-314`).
- Each NPC has `act_ticks` from the map spawn's spawn type (`V/Npc.cpp:12-28`; the spawn
  record's spawn type is passed at `V/Mapcontrol.cpp:920-923`):

| spawn_type | `act_ticks` | Effective one-action period (`2 * act_ticks * 200 ms`) |
|---:|---:|---:|
| 0 or 1 | 1 | 400 ms |
| 2 | 2 | 800 ms |
| 3 | 3 | 1200 ms |
| 4 | 6 | 2400 ms |
| 5 | 12 | 4800 ms |
| 6 | 24 | 9600 ms |
| ≥ 7 | 48 | never triggers (see below) |

  Citation for table values: `V/Npc.cpp:12-28`; the action gate is
  `if (!(act_counter % npc->act_ticks)) { npc->act_counter++; if (npc->act_counter >= 2) {
  npc->act_counter = 0; ... act ... } }` at `V/Npccontrol.cpp:167-173` (aggressive) and
  `V/Npccontrol.cpp:286-292` (calm). Because two matching global ticks are required, the
  period is `2 * act_ticks * 200 ms` for `act_ticks` dividing 24. For `act_ticks == 48`
  the global `act_counter` only reaches 24, so `act_counter % 48` is never zero and the
  NPC never acts (**verified** code consequence; "never triggers" is **inferred** from
  the range; spawn type 7 is used for "still" NPCs in tests, e.g.
  `../eo-verity/tests/server/world/levelup_kill_test.cpp:65`).
- `Npc` constructor initializes `npc->act_counter = 4` (`V/Npc.cpp:43`); because the
  action gate increments and tests `>= 2`, the first matching tick acts immediately and
  resets `npc->act_counter` to 0, after which the steady-state period in the table applies
  (**verified** code `V/Npc.cpp:43`, `V/Npccontrol.cpp:169-172`).
- A calm NPC uses the same period to wander; an aggressive NPC uses it to chase or attack
  (`V/Npccontrol.cpp:164-308`). NPCs are idle while `map->npc_act_ticks < 1`; a map gets
  `npc_act_ticks = 202` when a player enters and decrements it each tick only while
  `player_count < 1` (`V/Mapcontrol.cpp:70-76`, `V/Npccontrol.cpp:135-142`).
- During each NPC tick, alive NPCs regenerate every 451 ticks (`regen_counter > 450`) by
  `hp_regen = max_hp/10 + 1` capped at `max_hp`; this is reset every 451 ticks
  (`V/Npccontrol.cpp:43, 102-103, 118-124, 315-316`). At nominal 200 ms this is 90.2 s
  (**verified** arithmetic; `regen_counter` reset at >450).

**Aggression, targeting and range** (`V/Npccontrol.cpp:164-280, 388-401`):

- Distance is Manhattan: `|npc.x - player.x| + |npc.y - player.y|`
  (`V/Npccontrol.cpp:388-401`).
- An NPC attacks when distance ≤ 1 (the code takes the `else` of `distance > 1`; so
  distance 0 or 1, i.e. same tile or orthogonally adjacent) (`V/Npccontrol.cpp:245-280`).
- If distance > 1: a new target without an existing chase target is only engaged when
  distance ≤ 11; an existing chase target is dropped when distance > 16
  (`V/Npccontrol.cpp:245-257`). It moves one step toward the target using
  `Npc_ChaseTarget` (`V/Npccontrol.cpp:258, 573-810`).
- Target selection for an aggressive NPC: if `chase_target_id > 0`, use that player
  (or `target_player_id` if set); if the target is in a party and distance > 1, scan party
  members on the same map and switch to a member at distance ≤ current distance
  (`V/Npccontrol.cpp:174-213`). With no chase target, scan all logged-in players on the
  same map and choose the nearest (ties replaced by `<=`, so last in list wins)
  (`V/Npccontrol.cpp:214-239`).
- NPCs with `npc_type == 2` (Aggressive) are marked `aggressive = true` and
  `always_aggressive = true` on map load (`V/Mapcontrol.cpp:925-929`). Passive NPCs
  become aggressive when damaged by player melee or spell (`V/Packets.cpp:9352, 9808`)
  and set `chase_target_id` when the kill threat count allows it (§2.3 step 4).
- `leash_timer` is set to `random(50) + 100` when a player hits an NPC (range 100..149)
  (`V/Packets.cpp:9353, 9809`); it is decremented by 1 each NPC tick while `aggressive`
  and clears aggression/chase when `leash_timer <= 0` **and** `npc.hp_percent > 30`
  (`V/Npccontrol.cpp:125-133`). Thus an NPC can stay aggressive below 30% HP.
- NPC attack targets are normal players (no hidden check in this function); NPC attacks
  go to the player's current HP and death state (`V/Npccontrol.cpp:405-489`).
- A boss's child NPC and NPC spawn placement/respawn are management details; their combat
  relevance is that `boss`/`child` from ENF trigger child aggro/kill
  (`V/Packets.cpp:9350-9351, 9375-9377`) and children wait for a living boss to respawn
  (`V/Npccontrol.cpp:72-74`). ENF preset fields are `P/npcs.toml:69-89`.

**Player attack/spell rate limits and budgets** (for simulator timing):

- The client action clock for melee: at least `44` hundredths of a second between attacks
  (`elapsed < 44` rejects; `V/Packets.cpp:9100-9107`). Spells share the same client tick
  gate in the `AC_TARGET` handler (`elapsed < 44`; `V/Packets.cpp:9536-9542`).
- Packet-level action queue: `OP_ATTACK` and `OP_MAGIC` are queued when packet arrival
  `ActionGapMs < MIN_ACTION_DELAY_MS` (350 ms), with `ACTION_QUEUE_LIMIT = 10`; queued
  actions execute in `Players::Tick` when gap >= 300 ms (or >= 100 ms after a turn)
  (`V/Packets.cpp:49-52, 1300-1328, 1331-1359`; `V/Players.cpp:69-92`). A
  `MIN_ACTION_DELAY_MS` of 350 is in `V/Packets.cpp:52`.
- Attack tokens: start at 40 (`V/Player.cpp:80`); every attack or spell packet decrements
  by 1 (`V/Packets.cpp:1304-1306, 1335-1337`); each second `attack_token_ticks++`; when
  `> 3` tokens reset to 9; when `> 12` (ghost timer) tokens reset to 35
  (`V/Packets.cpp:139-140, 156-167`). These are server anti-flood budgets, not per-weapon
  attack speed; the client-supplied 44-tick (0.44 s) minimum is the only per-attack
  melee/spell timing check (**verified**; "anti-flood" is an **inferred** intent).
- A flagged cheater (`cheater_flag`) drops 6 in 10 attack/spell packets before action
  (`if (cheater_flag && random(100) > 40) return true;`; `V/Packets.cpp:1307, 1338`).
  Not relevant to a normal character unless modelling that flag.

### 2.6 Critical hits and back/full-HP bonuses

The original server has **no random critical-hit roll**. The only multipliers are:

| Path | Bonus condition | Exact increment | Citation |
|---|---|---|---|
| Player melee → NPC | `npc.facing == attacker.direction` **or** `npc.hp == npc.max_hp` | `damage += damage / 2` | `V/Packets.cpp:9347-9349` |
| Player melee → player PK | `target.direction == attacker.direction` | `damage += damage / 2` | `V/Packets.cpp:9206-9208` |
| NPC → player | `npc.facing == player.direction` | `damage += damage / 2` | `V/Npccontrol.cpp:450-452` |
| Player spell → NPC / PK player | none | no facing/full-HP check in spell damage block | `V/Packets.cpp:9658-9684, 9773-9805` |

`damage / 2` is integer division on non-negative damage; equivalent to
`damage = floor(1.5 * damage)` for non-negative integers (e.g. 11→16, 12→18, 13→19).
The NPC `facing` value is initialized from the spawn's attack direction
(`V/Npc.cpp:45`, map spawn passes 0 at `V/Mapcontrol.cpp:920-923`) and updated after each
NPC attack to face the player (`V/Npccontrol.cpp:453-467`), while `direction` is the
walking/graphics direction (`V/Npc.h:52`, `V/Npc.h:28`).

## 3. Spells and skills

### 3.1 Fields the original spell code reads

`V/Skillvalues.cpp:160-249` exposes only these getters, and the spell execution code calls
only these:

| Preset field (`P/spells.toml`) | Runtime field (`V/Skillvalue.h`) | Used for | Citation |
|---|---|---|---|
| `type` | `skill_type` | 0 Heal, 1 Attack; `!=0` self-heal refuses, `==1` NPC/PK damage path | `V/Packets.cpp:9578-9579, 9604, 9632, 9739, 9982-9993` |
| `target_type` | `target_type` | 0 Normal (AC_TARGET), 1 Self (AC_SELF), 3 Group (AC_GROUP); anything else rejected | `V/Packets.cpp:9567-9575, 9913-9921, 9971-9979` |
| `tp_cost` | `tp_cost` | TP cost check and subtraction | `V/Packets.cpp:9579-9589, 9925-9939, 9983-9996` |
| `hp_heal` | `hp_heal` | Heal amount for player, self, group | `V/Packets.cpp:9606-9609, 9926, 9949-9951, 9984, 9995-9998` |
| `min_damage`, `max_damage` | `min_damage`, `max_damage` | Added to caster's min/max damage for damage spells | `V/Skillvalues.cpp:160-172`, `V/Packets.cpp:9647-9650, 9763-9766` |
| `element`, `element_power` | `element`, `element_power` | Element kind/power for damage spells | `V/Skillvalues.cpp:174-186`, `V/Packets.cpp:9780-9804` |
| `cast_time` | `cast_time` | Cast timestamp check | `V/Skillvalues.cpp:236-249`, `V/Packets.cpp:9520-9522` |
| `name`, `chant`, `icon_id`, `graphic_id` | these | Display only in packet handling/UI, not combat math | `V/Skillvalue.h:23-28`, `V/Packets.cpp:9523-9525` |
| `sp_cost`, `nature`, `target_restrict`, `target_time`, `max_skill_level`, `accuracy`, `evade`, `armor`, `return_damage`, `tp_heal`, `sp_heal`, `str/intl/wis/agi/con/cha` | these | **Not read by any server combat code**; only loaded into `SkillValue` | `V/Skillvalues.cpp:112-153`, and grep of getters `V/Skillvalues.cpp:160-249` |

The preset field names and enums are in `P/spells.toml:18-42, 88-378`. `SpellNature`
(`Spell=0, Skill=1`) and `SkillType` (`Heal=0, Attack=1, Bard=2, Discover=3`) come from
`P/spells.toml:18-30`; `target_restrict` (`Npc=0, Friendly=1, Opponent=2`) and
`target_type` (`Normal=0, Self=1, Reserved2=2, Group=3`) from `P/spells.toml:31-42`.
The original server does not consult `target_restrict` at all (grep in `V/*.cpp` finds only
the loading assignment `V/Skillvalues.cpp:132-133`), and skill type 2 (`Bard`) / 3
(`Discover`) fall through the damage/heal branches and do nothing (`V/Packets.cpp:9604,
9632, 9739, 9993`). Skill type 3 Discover doing no damage is an original rule; see also
`../eo-verity/docs/server/ADAPTATIONS.md:119-121`.

### 3.2 Cast request, cast time and TP

Spell execution is `Packets::Spell_Execute` (`V/Packets.cpp:9505-10025`). Common guards:

- Map id must be >= 1; overloaded `weight_max + 2 < weight_current` refuses spell
  (`V/Packets.cpp:9508-9512`).
- Not sitting/on-chair for target/group/self actions (`V/Packets.cpp:9532-9533,
  9907-9908, 9965-9966, 10014-10015`).
- A `REQUEST` (`AC_REQUEST`) packet stages `queued_spell_id` and requires the player to
  know the spell (`V/Packets.cpp:9513-9519`). It computes:

```cpp
// V/Packets.cpp:9520-9522
int cast_time = 30 * GUI->skill_values->GetCastTime(caster->queued_spell_id);
caster->expected_cast_timestamp = cast_time + DecodeNumber((*data).SubString(3, 3)) - 1;
```

Clean infix: `expected_cast_timestamp = 30 * cast_time + request_client_tick - 1`, with
`cast_time` read from `P/spells.toml:cast_time` (`V/Packets.cpp:9521-9522`,
`V/Skillvalues.cpp:236-249`). The comment says the client clock is in hundredths and 30 is
one unit of cast time (`V/Packets.cpp:9520`). Later `AC_TARGET`, `AC_GROUP`, and `AC_SELF`
reject when the supplied cast tick is earlier than `expected_cast_timestamp`, except across
midnight (`V/Packets.cpp:9570-9573, 9916-9918, 9974-9976`). `AC_TARGET`/`AC_GROUP` also
have the 44-hundredth client tick gap check only in `AC_TARGET` (lines 9536-9542); group
and self check cast timestamp but not the 44 tick check in their own handlers
(`V/Packets.cpp:9909-9918, 9967-9976`). The server packet action queue still applies
350 ms pacing to all `OP_MAGIC` packets (`V/Packets.cpp:1331-1359`).

TP and targeting:

- `AC_TARGET` reads `spell_target` (byte 1: 1 = player, 2 = NPC), `target_spell_id`
  (bytes 5-6), `target_id` (bytes 7-8), `target_cast_tick` (bytes 9-11)
  (`V/Packets.cpp:9563-9566`). It requires `target_spell_id == queued_spell_id`
  (`V/Packets.cpp:9568-9569`), requires `target_type == 0` (`if (target_type) return
  true`; `V/Packets.cpp:9574-9575`), requires known spell (`V/Packets.cpp:9576-9577`),
  then checks and subtracts TP before resolving the target (`V/Packets.cpp:9579-9589`).
  If TP is insufficient it sends `AC_RESULT OP_MAGIC` with spell id, HP, TP
  (`V/Packets.cpp:9580-9588`).
- `AC_SELF` reads spell id (bytes 2-3) and cast tick (bytes 4-6), requires
  `target_type == 1`, known spell, skill type 0 (Heal), checks TP, adds `hp_heal`, subtracts
  TP, clamps HP to max (`V/Packets.cpp:9961-10008`). Note it checks `skill_type` after the
  TP check but before subtracting TP (`V/Packets.cpp:9985-9996`); a non-Heal skill with
  target_type 1 is rejected without spending TP.
- `AC_GROUP` reads spell id and cast tick, requires `target_type == 3`, known spell,
  `hp_heal >= 1`, `in_party`, and sufficient TP; then subtracts TP and adds `hp_heal` to
  every party member on the same map with HP capped (`V/Packets.cpp:9903-9959`). It does
  not check `skill_type` (it only reads it at line 9924 but never uses `spell_type`
  afterward; `V/Packets.cpp:9924-9959`).
- `AC_DO` is face-turn for spells (`V/Packets.cpp:10010-10022`).

### 3.3 Damage spells

**Target NPC** (`V/Packets.cpp:9719-9898`):

- Finds NPC by `target_id`; requires `alive`; target must be in view range
  (`Server_InViewRange`; `V/Packets.cpp:9721-9734`, view function
  `V/Packets.cpp:10787-10810`).
- Requires `skill_type == 1` and `npc_type > 0 && npc_type < 6` (same 1..5 fightable check)
  (`V/Packets.cpp:9739`). Contested-NPC check is `chase_target_id != caster &&
  chase_target_id > 0 && !caster.IsPartyMember(...)` (`V/Packets.cpp:9741-9757`).
- Hit check uses **`Combat_CalcArmorPen(caster.accuracy, npc.evade, 0.9)`**, then a
  `random(100) < hit` roll (`V/Packets.cpp:9758-9761`).
- On hit:

```text
min_total = caster.min_damage + spell.min_damage
max_total = caster.max_damage + spell.max_damage
pen = combat_armor_pen(floor((min_total + max_total) / 2), npc.armor, 0.8)
R = random(max_total - min_total + 2)
damage = max(1, trunc(pen * 0.01 * max(min_total, 1) + R))
```

  Citation: `V/Packets.cpp:9763-9777`. Clean infix is identical to §2.2 with the summed
  totals. Note `spell.accuracy/evade/armor/return_damage` are **not** added to these
  totals; only `min_damage`/`max_damage` are added (`V/Packets.cpp:9763-9765`).
- Element: if `target_spell_id > 0`, get `element` and `element_power` from the spell
  (`V/Skillvalues.cpp:174-186`), then multiply damage by `combat_element_mult(...)` using
  the spell element mapping in §5 (`V/Packets.cpp:9778-9805`). Multiplication result is
  assigned back to `int` (truncation; `V/Packets.cpp:9782-9804`).
- There is **no** back/full-HP damage bonus in the spell path (no equivalent of
  `V/Packets.cpp:9348` in `V/Packets.cpp:9778-9813`; **verified** by the block ending at
  line 9805 and proceeding to boss aggro at line 9806).
- Boss children aggro (`V/Packets.cpp:9806-9807`), NPC becomes aggressive, leash timer
  set, chase assignment condition (`V/Packets.cpp:9808-9812`), HP subtraction and
  `hp_percent = 100 * hp / max_hp` (`V/Packets.cpp:9813-9815`), then kill/XP/drop block
  same as melee (`V/Packets.cpp:9816-9878`). Overkill is not capped for NPC HP
  (`V/Packets.cpp:9813, 9816`).
- On a miss, `npc_damage = 0`, element multiplies 0, HP unchanged, reply reports 0
  (`V/Packets.cpp:9758-9777, 9880-9895`).

**Target player on PK map** (`V/Packets.cpp:9591-9716`):

- Player target must exist, be on same map, be in view; otherwise returns after TP was
  already deducted (`V/Packets.cpp:9593-9602`).
- Skill type 0 heals the player target (`V/Packets.cpp:9604-9630`; §3.4). Skill type 1
  only works when `map_type == 3` (PK), target is not self, same map, and not a party
  member (`V/Packets.cpp:9632-9641`).
- Hit uses `Combat_CalcArmorPen(caster.accuracy, target.evasion, 0.9)` and `random(100)`
  (`V/Packets.cpp:9642-9645`), then `min_total/max_total`, `pen`, `R` exactly as NPC
  damage with `target.armor` (`V/Packets.cpp:9647-9660`).
- Element block uses `spell.element` / `element_power` against caster `element_resistances`
  and target `element_resistances` with §5 mapping (`V/Packets.cpp:9662-9683`).
- No back/full-HP bonus; HP then double-clamped (`if hp > max_hp hp=max_hp; if hp<1
  hp=0`) (`V/Packets.cpp:9684-9688`). If dead, `Player_Respawn` is called
  (`V/Packets.cpp:9711-9712`). Packets are sent with the spell id
  (`V/Packets.cpp:9695-9710`).
- `hp_percent` in packets is `100 * hp / max_hp` from `V/Packets.cpp:9699`; `HpPercent()`
  uses a different float rounding (0 if <1%, 100 if >100%, else trunc double percent)
  (`V/Player.cpp:96-107`) for party/gamebar fields.

### 3.4 Heal spells

All heals use the spell's `hp_heal` field unchanged; there is no stat scaling, dice roll,
or level scaling (`V/Packets.cpp:9606, 9949, 9984`; `V/Skillvalues.cpp:224-234`).

**Heal on another player** (`spell_target == 1`, `skill_type == 0`; `V/Packets.cpp:9604-9630`):

```text
target.hp = min(target.max_hp, target.hp + spell.hp_heal)
```

TP cost was deducted before target validation (`V/Packets.cpp:9589`); heal amount shown in
packet is `target_hp_heal` (`V/Packets.cpp:9615`), and `heal_hp_percent = 100 * target.hp /
target.max_hp` (`V/Packets.cpp:9610`).

**Self heal** (`AC_SELF`, `target_type == 1`, `skill_type == 0`;
`V/Packets.cpp:9961-10008`):

```text
caster.hp = min(caster.max_hp, caster.hp + spell.hp_heal)
caster.tp = caster.tp - spell.tp_cost
```

Code adds HP first, then subtracts TP, then clamps HP
(`V/Packets.cpp:9995-9998`). Requires `caster.tp >= spell.tp_cost` before effect
(`V/Packets.cpp:9985-9991`). TP is not spent if `skill_type != 0` (`V/Packets.cpp:9993-9996`).

**Group heal** (`AC_GROUP`, `target_type == 3`; `V/Packets.cpp:9903-9959`):

- Requires `hp_heal >= 1` and `caster.in_party`; insufficient TP replies without spending
  (`V/Packets.cpp:9927-9938`).
- Subtracts TP once (`V/Packets.cpp:9939`), then iterates `party_ids[0..9]` and for every
  `GetById` member with `map_id == caster.map_id` adds `hp_heal` and clamps to that
  member's `max_hp` (`V/Packets.cpp:9944-9957`; `PARTY_MAX_MEMBERS = 10`,
  `V/Player.h:36`). It sends the reply to the whole map (`V/Packets.cpp:9958`).
- `hp_percent = 100 * hp / max_hp` integer (`V/Packets.cpp:9952`).

**No TP/SP heal, stat buff, or debuff effect is executed** even though fields exist in
`P/spells.toml:292-378`; the server's getters/uses do not read `tp_heal`, `sp_heal`, or the
spell stat bonuses (`V/Skillvalues.cpp:160-249`, grep of `V/Packets.cpp`).

## 4. Experience, drops, death and level-up

### 4.1 NPC experience and party sharing

On an NPC kill by melee or spell:

- `exp_gain = GUI->npc_values->GetExp(npc->id)` returns the ENF `experience` field
  (`V/Packets.cpp:9364, 9818`; `V/Npcvalues.cpp:338-350`; preset field `P/npcs.toml:246-255`).
  There is no level or damage scaling in the original server (**verified**:
  `V/Packets.cpp:9364-9393, 9818-9847`).
- `exp_gain = Party_ShareExp(player, exp_gain)` (`V/Packets.cpp:9366, 9820`).
- Then eo-verity calls `verity::v03::CaptchaKill(...)` (`V/Packets.cpp:9367, 9821`), an
  extension hook; with the default config off it returns `exp_gain` unchanged (extension
  hook, outside base formulas; cite for completeness only). The base original formulas
  below are the pre-hook values.
- If the server's `maxkills` limit is configured and the killer's daily kill counter
  exceeds it, `exp_gain = 0` (`V/Packets.cpp:9387-9391, 9842-9846`). Partition/share code
  similarly applies the limit to party members (`V/Packets.cpp:8918-8923`).
- `player->experience += exp_gain`; then `Player_TryLevelUp(player)` (`V/Packets.cpp:9392-
  9393, 9847-9848`). If a level-up happened, the level-up packet is sent and the
  function returns early (the kill is not counted by quest triggers unless the
  eo-verity `count_levelup_kills` option is on; `V/Packets.cpp:9393-9409, 9848-9866`).
- If the killer has `cheater_flag` and did **not** level up, with probability 4/6
  (`random(6) > 2`, values 3..5) `attacker->experience -= exp_gain`; the client is not
  told the loss because it did not get the normal `AC_HIT` reply (`V/Packets.cpp:9414-9418,
  9873-9876`). This is independent of the kill's drop/exp calculation.

`Packets::Party_ShareExp` (`V/Packets.cpp:8888-8947`) exact algorithm:

```text
if not player.in_party: return exp
if player.CountPartyMembers() < 2: return exp          // counts party_ids[0..8] > -1 (V/Player.cpp:109-119)
members = count of party_ids[0..9] whose player exists and has same map_id
if members < 2: return exp
if exp > 3 and members > 2:
    exp = exp + floor(exp / members)                    // integer division; "bonus of a share"
exp = floor(exp / members)
if exp < 1: exp = 1
for each member in party_ids[0..9] with player exists, id != killer.id, same map_id:
    if maxkills configured and IncrementAndGet(member.name) > maxkills: exp = 0
    member.experience += exp
    member.TryLevelUp()
    send member update
return exp                                            // the killer also receives this value
```

Citations for exact order and integer divisions: `V/Packets.cpp:8889-8909, 8913-8947`;
`PARTY_MAX_MEMBERS = 10` (`V/Player.h:36`); `CountPartyMembers()` loops `i < 9`
(`V/Player.cpp:109-119`). Consequences (**verified** from code):

- Party share uses **integer floor division**, minimum 1, not EOSERV's ceil or level-proportional
  split (`V/Packets.cpp:8904-8909`; compare `T/party.cpp:149-217`).
- For 3+ members on map and `exp > 3`, the bonus is `floor(exp / members)` added before
  dividing by `members`: `total_each = floor((exp + floor(exp/members))/members)`.
- The killer's own `experience` is incremented **after** `Party_ShareExp` returns, by the
  returned `exp` (`V/Packets.cpp:9366, 9392`); party members get their share inside the
  function (`V/Packets.cpp:8924`).
- The member loop condition uses `member->player_id != player->player_id`, so the killer is
  skipped in the inside loop and gets the returned value separately.
- If `maxkills` triggers for one member, `exp` local becomes 0 and remains 0 for later
  members in that loop iteration and for the killer return value (unless later incremented
  elsewhere); this is a code quirk (**verified** at `V/Packets.cpp:8918-8923`).

### 4.2 Level-up operation

`Player_TryLevelUp` (`V/Players.cpp:1444-1454`) is the while-loop in §1.6; the
`Player_LevelUp` body is in §1.4 (`V/Players.cpp:1456-1478`). There is no stat-point spend
during level-up; points are only added, and `Player_CalculateStats`/`CalculateHP_TP_SP`
are called immediately on each level-up. Maxima are not restored to full HP/TP/SP on
level-up (only `CalculateHP_TP_SP` updates max fields; `V/Players.cpp:1477`,
`V/Player.cpp:171-198`).

### 4.3 Drops

Drop rolls are **pre-rolled at NPC spawn/respawn**, not at kill time:

- At spawn/respawn each NPC draws `GetDrop(id)` and stores `drop_item_id`/`drop_amount`
  (`V/Npccontrol.cpp:100-106`). `GetDrop` is the known reference algorithm
  (`V/Npcvalues.cpp:256-287`):
  1. `roll = random(64000)` (0..63999), `sum = 0`;
  2. iterate the NPC's drop list in file order, `sum += drop.rate`; the first drop with
     `sum >= roll` wins;
  3. if winning drop has `min_amount > 0`: if `range = max_amount - min_amount > 0`,
     `amount = min_amount + random(range + 1)` (inclusive min..max); else amount =
     min_amount. If `min_amount <= 0`, continuation leaves item_id 0/amount 0 (nothing).
  Preset drop fields `min_amount`, `max_amount`, `rate` are in `P/drops.toml:34-36`;
  `rate` is a chance in 64000; rates are cumulative in list order. Drop rows include only
  `item_id,min_amount,max_amount,rate` (and owner NPC id) per `P/drops.toml:23-37`.
- On kill, if the pre-rolled drop has `item_id > 0` and `amount > 0`, the server places a
  ground item at the NPC's tile with owner = killer's account ident and protection 61
  ticks (`V/Packets.cpp:9368-9370, 9822-9824`; `AddGroundItem` stores owner/protection at
  `V/Mapcontrol.cpp:1375-1395`). The kill packets report the ground-item index, item id,
  NPC x/y, drop amount (`V/Packets.cpp:9381-9385, 9836-9840`). In the original path the
  killer's account is the owner; there is no damage-share drop roll in `Attack_Execute`
  or `Spell_Execute` (**verified**; the damage-share modes are EOSERV's `T/npc.cpp:560-
  668` behaviour, not eo-verity's).
- A drop with `min_amount <= 0` yields no drop even if a drop entry is matched
  (`V/Npcvalues.cpp:273-281`); `GetDrop` returns `item_id=0, amount=0` when no entry
  matches (`V/Npcvalues.cpp:259-261, 273-284`).
- The "already known" drop rates are per 64000, not per 100; `random(64000)` and
  `sum >= roll` mean the first entry with cumulative rate ≥ roll wins, and a total sum
  below 64000 leaves the remainder chance of nothing.
- Drop amount range uses `random(range + 1)` where `random(n)` is exclusive, so values are
  inclusive `min..max` (`V/Npcvalues.cpp:275-280`; §0.1).
- `Npcvalues::GetDrop` loops all records and does not break after finding `npc_id` in the
  outer loop; it only breaks inside the drop loop after selecting a drop
  (`V/Npcvalues.cpp:262-286`). With unique npc ids this is one match; no duplicates
  normally.
- Boss death also kills child NPCs via `KillChildNpcs` after XP/drop handling
  (`V/Packets.cpp:9375-9377, 9829-9831`); boss aggro on hit is triggered by `boss > 0`
  (`V/Packets.cpp:9350-9351, 9806-9807`).

### 4.4 Death, respawn and regen interactions

- Player death from NPC attack sets `dead = true, hp = 0` (`V/Npccontrol.cpp:469-473`).
  There is **no experience loss on player death** in `Player_Respawn`
  (`V/Packets.cpp:8271-8309`); respawn warps to inn/rescue/start based on home, level≤3
  start map (`V/Packets.cpp:8271-8297`). The eo-verity `RestoreHpOnRespawn` port hook is
  conditional (`V/Packets.cpp:8299-8308`); base original path does not restore full HP
  there (**verified** code path; hook default is an eo-verity extension).
- NPC death sets `alive=false`, `death_stamp=now`, resets `chase_target_id=-1`, and boss
  children are removed if applicable (`V/Packets.cpp:9371-9377, 9825-9831`). Respawn is
  checked every 6th `NpcController::Tick` (`act_counter % 6`), comparing `spawn_time` to
  elapsed seconds since death (`V/Npccontrol.cpp:50-113`).
- NPC `hp` at spawn is `GetMaxHp`, which returns the ENF `hp` with a floor of 1 applied
  when records load (`V/Npcvalues.cpp:317-318, 352-364`); `max_hp = hp`
  (`V/Npccontrol.cpp:100-101`). NPC `hp_percent` is computed with integer division and can
  be negative on overkill (`V/Packets.cpp:9359, 9814`).
- Map hazard damage (spikes/drains) exists in `V/Effectcontrol.cpp:44-125` (spike
  `max_hp/5`, drain `max_hp/10` or `max_tp/10` with at-least-1 floors), outside melee/
  spell formulas but part of combat HP handling; if the simulator models maps, cite these
  separately (`V/Effectcontrol.cpp:59-125`).

## 5. Elements and resistances

### 5.1 Element multiplier and score

Both element functions are in `V/Gamecontrol.cpp:92-117`:

```cpp
long double Game::Combat_CalcElementMult(MapCoord element, short atk_power, short target_value)
{
    double result = 1.0;
    if (element.x > 0)
    {
        if (element.x == 2)
            result = atk_power + element.y / 10 + 8;
        else if (target_value > 0)
            result = Combat_ElementScore(element.y + atk_power, target_value);
    }
    if (result > 1.0)
        result = result / 100.0 + 1.0;
    return result;
}

int Game::Combat_ElementScore(int atk_power, int target_value)
{
    if (atk_power > 100) atk_power = 100;
    if (target_value > 100) target_value = 100;
    int score = (atk_power + atk_power + target_value) / 3;
    return score / 3 + 15;
}
```

Clean infix, with `element` = `MapCoord(x=element_kind, y=element_power_or_damage)`,
`atk_power` and `target_value` as the shorts passed by callers:

```text
combat_element_mult(elem, atk_power, target_value):
  if elem == 0: raw = 1.0
  else if elem == 2: raw = atk_power + floor(elem_y / 10) + 8     // element.x == 2 is Dark
  else if target_value > 0:
      a = min(atk_power + elem_y, 100)
      t = min(target_value, 100)
      score = floor((a + a + t) / 3)
      raw = floor(score / 3) + 15
  else: raw = 1.0
  return (raw > 1.0) ? (raw / 100.0 + 1.0) : raw
```

Exact facts:

- For any element **other than Dark (2)** with `target_value <= 0`, multiplier is exactly
  `1.0` (`V/Gamecontrol.cpp:95-102`).
- `Combat_ElementScore` uses **two successive integer divisions**: first
  `score = (2*a + t) / 3`, then `score / 3 + 15` (`V/Gamecontrol.cpp:109-116`). Each
  operand is capped at 100 from above only (`atk_power > 100`, `target_value > 100`);
  no lower bound is applied (`V/Gamecontrol.cpp:111-114`). The result range for
  `0..100` inputs is 15..48, so multiplier for non-Dark elements with a positive target
  value is `1.15 .. 1.48` (raw 15..48 → `raw/100+1`; **verified** arithmetic).
- For Dark (`element.x == 2`), `atk_power + elem_y/10 + 8` is used, ignoring
  `target_value` entirely (`V/Gamecontrol.cpp:98-99`). With nonnegative `atk_power`/`y`,
  raw ≥ 8, so Dark always has at least a `1.08` multiplier (even with zero resistance and
  zero power), and can exceed 1.0 by more (`verified`; note `element.y` is `int` in
  `MapCoord`, `V/Shopvalues.h:24-41`, so `/10` is integer division before conversion to
  double).
- `result > 1.0` test uses double; then `result / 100.0 + 1.0`, returned as `long double`
  (`V/Gamecontrol.cpp:92-105`). Callers multiply an `int` damage by this `long double` and
  assign back to `int`, truncating toward zero (`V/Packets.cpp:9322-9345, 9782-9804`,
  `V/Npccontrol.cpp:431-448`).
- `Combat_CalcElementMult` parameters `atk_power` and `target_value` are `short`
  (`V/Gamecontrol.h:31`, `V/Gamecontrol.cpp:93`), so passing `int` resistance/table values
  narrows to 16-bit; typical preset values fit, but overflow/narrowing is a C++
  implementation detail to preserve if modelling out-of-range data (**verified** signature;
  overflow consequence **inferred**).

### 5.2 Call-site mapping: which resistance/table value is used

Every damage path maps attack element `e` to an attacker "power" value and a defender
"target" value as follows. The **same table** is used for player resistance arrays
(`player.element_resistances[1..6]`) and NPC weakness table
(`npc.element_weakness_damage_table[1..6]`); `table` is the defender's table:

| Attack element `e` (`ElementKind`) | `element.y` passed | `atk_power` passed | `target_value` passed | Citation |
|---|---|---|---|---|
| 1 Light | weapon: 0 (`V/Packets.cpp:9321`, `V/Packets.cpp:9186`); spell: `spell.element_power` (`V/Skillvalues.cpp:182-183`); NPC attack: 0 (`V/Npccontrol.cpp:430`) | `attacker.element_resistances[1]` (or NPC weakness table[1]) | defender `[2]` (`element_resistances[2]` or `element_weakness_damage_table[2]`) | `V/Packets.cpp:9322-9325, 9665-9667, 9781-9784`, `V/Npccontrol.cpp:431-433` |
| 2 Dark | same as above | `[2]` | defender `[1]` | `V/Packets.cpp:9326-9329, 9668-9670, 9785-9788`, `V/Npccontrol.cpp:434-436` |
| 3 Earth | same | `[3]` | defender `[6]` | `V/Packets.cpp:9330-9333, 9671-9673, 9789-9792`, `V/Npccontrol.cpp:437-439` |
| 4 Wind | same | `[4]` | defender `[3]` | `V/Packets.cpp:9334-9337, 9674-9676, 9793-9796`, `V/Npccontrol.cpp:440-442` |
| 5 Water | same | `[5]` | defender `[4]` | `V/Packets.cpp:9338-9341, 9677-9679, 9797-9800`, `V/Npccontrol.cpp:443-445` |
| 6 Fire | same | `[6]` | defender `[5]` | `V/Packets.cpp:9342-9345, 9680-9682, 9801-9804`, `V/Npccontrol.cpp:446-448` |

Details and quirks (**verified** from the cited calls):

- For a **player weapon** in melee, `GetElement(weapon_item_id)` returns the item's
  `element` and `element_damage` (`V/Itemvalues.cpp:216-228`), then the caller overwrites
  `element_damage = 0` (`V/Packets.cpp:9320-9321`, `V/Packets.cpp:9186-9187`). Thus the
  weapon's own `element_damage` field is not passed as `element.y`; it enters combat only
  through the player's `element_resistances[element]` accumulated on equip
  (`V/Packets.cpp:3113-3114`, `V/Packets.cpp:8484-8485`, `V/Packets.cpp:8692-8693`).
- For a **player spell**, `GetElement` returns `(element, element_power)` and **does not**
  zero `element_damage` (`V/Packets.cpp:9664, 9780`); `element.y` is therefore
  `spell.element_power` (`V/Skillvalues.cpp:182-183`). The first argument used as
  `atk_power` is `caster.element_resistances[e]`, not `caster.accuracy` and not a
  spell-specific power field.
- For an **NPC attack**, the local `MapCoord element` has `element.x =
  npc.element_weakness`, `element.y = 0` (`V/Npccontrol.cpp:428-430`), and the call passes
  `npc.element_weakness_damage_table[e]` as `atk_power` (`V/Npccontrol.cpp:431-448`).
  The ENF fields `npc.element` and `npc.element_damage` are parsed into `NpcValue` but are
  never copied into the `Npc` runtime struct or used in combat (`V/Npcvalues.cpp:289-314`,
  `V/Mapcontrol.cpp:939-943`, `V/Npc.h:22-67`; grep finds no `->element` use for NPCs).
  The runtime `Npc` struct has only `element_weakness` and its 7-entry damage table
  (`V/Npc.h:38-39`).
- **NPC weakness table setup**: map loading zeroes all 7 entries, then if
  `npc_value.element_weakness > 0 && < ELEMENT_COUNT` sets
  `npc->element_weakness_damage_table[element_weakness] = element_weakness_damage`
  (`V/Mapcontrol.cpp:939-943`, also `V/Mapcontrol.cpp:1146-1150`). Thus only one table
  entry is nonzero (the NPC's declared weakness index). Because calls check a **different**
  index (`Light` attack reads table[2], `Dark` reads table[1], `Earth` reads table[6],
  `Wind` reads table[3], `Water` reads table[4], `Fire` reads table[5]), an NPC's
  `element_weakness_damage` boosts attacks from the paired element, not the named
  weakness itself (see table mapping; **verified** code paths, consequence **inferred**
  if designers expected the named weak element to be attacked).
- **Player resistance table** starts at zero on login for all 7 entries
  (`V/Packets.cpp:7209-7210`) and is increased by equipped items' `element_damage` in
  `element_resistances[item.element]` (when `item.element < 7`) on equip/login
  (`V/Packets.cpp:3113-3114, 3191-3192, 8484-8485`, etc). It is **not** populated from
  the six item `*_resistance` fields (`P/items.toml:278-336`); those fields are unused by
  the server (see §1.5). A player can therefore have both "attack power" and "resistance"
  increased by the same `element`/`element_damage` fields when attacking with an element
  (since the same array entry is read as `atk_power` for that element;
  `V/Packets.cpp:9324` etc).
- For **PK player spells** and **player→NPC spells**, the `element` multiplier is applied
  regardless of whether the hit roll succeeded (damage 0 * multiplier = 0), and for NPC
  targets the block is guarded by `if (target_spell_id > 0)` (`V/Packets.cpp:9662-9683,
  9778-9805`). For melee, the block is guarded by `if (attacker->weapon_item_id > 0)`
  (`V/Packets.cpp:9183-9205, 9318-9346`). An item/weapon with `weapon_item_id > 0` but
  non-Weapon type yields `GetElement` default None=0 and no multiplier
  (`V/Itemvalues.cpp:217-227`).
- Weapons with `element == None` skip all element branches (no multiplier) even if their
  `element_damage` is nonzero in data; their equip contribution still goes to resistance
  slot 0, which no element branch reads (`V/Packets.cpp:9320-9345`, §1.5).

## 6. EOSERV `formulas.ini` and comparison to the original

### 6.1 How EOSERV parses and evaluates `formulas.ini`

- `formulas.ini` is read as a config file into `world->formulas_config`
  (`T/world.cpp:400`, file default `./data/formulas.ini` at `T/eoserv_config.cpp:79`).
  Config lines are trimmed; blank lines and lines whose first non-space character is `#`
  are ignored; key/value split on the first `=` (`T/config.cpp:47-84`). Values keep
  internal spaces and are not tokenized by Config; the RPN parser splits on spaces
  (`T/util/rpn.cpp:41-68`).
- `rpn_parse` scans the expression from right to left, reversing each token, and pushes
  tokens onto a `std::stack<util::variant>`; consequently the **first token of the line is
  the top of the stack** and the evaluator processes tokens left to right
  (`T/util/rpn.cpp:41-68, 146-180`).
- `rpn_eval` pops tokens; for a binary operator it pops `args[0] = top`, `args[1] = next`,
  then calls the function `f(args[0], args[1])` (`T/util/rpn.cpp:159-174`). Because tokens
  are consumed left-to-right, a binary expression written `a b op` computes `b op a`: the
  operand order is effectively reversed relative to standard postfix. For ternary
  `A B C ?`, `args[0] = C` (condition), `args[1] = B` (true value), `args[2] = A` (false
  value), and `iif` returns `floor(C+0.5) ? B : A` (`T/util/rpn.cpp:99, 161-174`).
  This is **verified** in the code and explains the intended `formulas.ini` expressions
  (for example `2 target_evade * accuracy /` evaluates to `accuracy / (2*target_evade)`).
- All arithmetic is `double`; all variables are `double` (`T/util/rpn.cpp:70-99,
  187-190`). `round(x)` is `floor(x+0.5)`, `floor`/`ceil` standard; comparisons use
  epsilon `rpn_cmp_epsilon = 0.0001` and `rpn_cmp_epsilon_2 = 0.00005`
  (`T/util/rpn.hpp:19-20`, `T/util/rpn.cpp:91-99`). The evaluator only returns a value at
  the end of the token stream/stack (`T/util/rpn.cpp:176-180`).
- Functions/operators recognized (`T/util/rpn.cpp:113-144`): `+ - * / % & | ^ ~`, `pow
  sqrt log exp ln sin cos tan rand min max ceil round floor < lte = gte > ?` (with aliases
  `add sub mul div mod and or xor not lt eq iif`). `mod/and/or/xor/not` round via
  `floor(x+0.5)` to int (`T/util/rpn.cpp:74-78`). `rand(min,max)` calls EOSERV's `util::rand`
  (`T/util.cpp:311-319`), which uses `long_rand()` from the host C library's `std::rand`
  and is not the Borland RNG of the original server (`T/util.cpp:291-318`).
- Formula variables provided for a character are set in `Character::FormulaVars`
  (`T/character.cpp:1925-1936`); for an NPC in `NPC::FormulaVars`
  (`T/npc.cpp:1114-1121`); combat adds `modifier`, `damage`, `critical`
  (`T/map.cpp:1568-1574, 1654-1660, 1992-1998, 2041-2047`;
  `T/npc.cpp:1016-1022`). `target_` prefix is used for defender variables
  (`T/map.cpp:1571, 1657, 1995, 2044`; `T/npc.cpp:1019`). Attacker/defender variable
  names are in §7.
- EOSERV's `util::rand(int min, int max)` returns an inclusive integer
  `int(double(long_rand()) / 4294967296.0 * double(max-min+1) + double(min))`; `rand(double
  min, double max)` returns uniform double in `[min,max)` using the same 32-bit value
  (`T/util.cpp:311-319`). Hit rolls in EOSERV use one `double rand = util::rand(0.0,1.0)`
  per attack and miss if `rand > hit_rate` (`T/map.cpp:1560-1582`; `T/npc.cpp:1011-1030`).
  That `rand` is shared with the critical check (`rand < CriticalRate`), unlike the
  original's separate `random(100)` hit roll and no critical roll. Defaults are
  `MobRate=1.0`, `PKRate=0.75`, `CriticalRate=0.00`
  (`T/eoserv_config.cpp:221-224`), `LimitDamage=true` (`T/eoserv_config.cpp:216`), and
  `ExpRate=1.0` (`T/eoserv_config.cpp:219`); `NPCAdjustMaxDam=3`
  (`T/eoserv_config.cpp:124`).

### 6.2 `formulas.ini` defaults, clean infix, and original comparison

The default file is `TD/formulas.ini:11-66` (key lines quoted below). EOSERV uses these
formulas as defaults loaded at startup unless a server config points elsewhere
(`T/eoserv_config.cpp:79`, `T/world.cpp:400`).

#### 6.2.1 `hp`, `tp`, `sp`, `weight` (`TD/formulas.ini:9-18`)

Raw lines:

```text
hp = 10 2.5 level * 2.5 con * + +
tp = 10 2.5 level * 2.5 int * + 1.5 wis * + +
sp = 20 2 level * +
weight = 70 base_str +
```

Clean infix (variables are EOSERV's adjusted stats; `con=adj_con`, `int=adj_int`,
`wis=adj_wis`, `base_str=raw str` per `T/character.cpp:1929-1930, 1927`):

```text
hp     = 10 + 2.5 * level + 2.5 * con
tp     = 10 + 2.5 * level + 2.5 * int + 1.5 * wis
sp     = 20 + 2 * level
weight = 70 + base_str
```

EOSERV application (`T/character.cpp:1533-1656`):

- Before formulas, `maxhp/maxtp/maxsp/mindam/maxdam/accuracy/evade/armor` reset to 0
  (`T/character.cpp:1546-1553`), then equipment/paperdoll item fields are added:
  `maxhp += item.hp`, `maxtp += item.tp`, damage/accuracy/evade/armor and stat bonuses
  are added from each equipped item (`T/character.cpp:1565-1585`). The formula result is
  then added to `maxhp`/`maxtp`/`maxsp` and cast to `short`
  (`T/character.cpp:1592-1598`). `maxweight` is assigned the `weight` formula cast to
  `short` (`T/character.cpp:1598`).
- EOSERV `maxhp`, `maxtp`, `maxsp` are `short` fields (`T/character.hpp:209-210`), while
  original `max_hp/max_tp/max_sp` are `int` capped at 64000 (`V/Player.cpp:171-197`).
  EOSERV has no 64000 cap in this code; it casts to `short` (range/overflow behaviour
  **inferred** from type).
- EOSERV weight formula uses `base_str` (the raw base stat variable) and then clamps
  `maxweight` to 250 if `<70 || >250`; admin unlimited-weight sets 251
  (`T/character.cpp:1612-1623`). Original formula is `adj_strength + 70` capped only above
  250 (`V/Player.cpp:189-191`). Thus for a character with class/equipment STR bonuses,
  EOSERV's default weight formula ignores them; original includes them.
- Original HP/TP/SP has the level-up base random growth and
  `level_mult=floor((level+10)/10)` scaling of `adj_con*1.25`, `adj_int*1.25`,
  `adj_wis*0.75` and `2*floor((adj_con+1)/3)` (§1.4; `V/Player.cpp:171-198`). EOSERV's
  default formulas are linear in level and do not include the original random base growth
  or the `(level+10)/10` multiplier; they add item HP/TP before the formula result, whereas
  original adds `equip_bonus_hp/tp` after the level/stat term (`V/Player.cpp:182-188`).
- Original `max_weight` is capped 250 and uses effective STR; EOSERV default uses base
  STR and sets `maxweight=250` for values below 70 too (`V/Player.cpp:189-191`,
  `T/character.cpp:1619-1622`).

#### 6.2.2 `hit_rate` and `damage` (`TD/formulas.ini:21-33`)

Raw default lines:

```text
hit_rate = 2 target_evade * accuracy / 0.5 0 accuracy target_evade + = ? 0.2 max 0.8 min 1.0 target_sitting ?
damage = 2 2 target_armor * damage / pow damage * damage 2 target_armor * damage >= ? 1 max  1 1.5 critical ? *
```

Applying the evaluator's reversed-operand/ternary convention gives these clean infixes
(verified by tracing `T/util/rpn.cpp:70-180`; the `0.5 0 accuracy target_evade + = ?`
ternary is `(accuracy + target_evade == 0) ? 0.5 : ...`, and the final `1.0
target_sitting ?` is `target_sitting ? 1.0 : ...`):

```text
hit_rate =
  target_sitting ? 1.0 :
  clamp( (accuracy + target_evade == 0) ? 0.5
        : accuracy / (2 * target_evade),
        0.2, 0.8 )

damage =
  let D = damage;
      A = target_armor;
      raw = (D >= 2*A) ? D : D * ((D / (2*A)) * (D / (2*A)));
      base = max(raw, 1);
      mult = critical ? 1.5 : 1.0;
  in base * mult
```

Note the `max`/`min` order in RPN maps to ordinary `max(x,0.2)` then `min(x,0.8)` as
expected from the defensive formula comments (`TD/formulas.ini:23-25`): the expression
`... 0.2 max 0.8 min` evaluates to `min(max(value,0.2),0.8)`; the `damage` `... 1 max` is
`max(raw,1)`. (`target_sitting` true returns 1.0 after the clamp because it is computed
outside the clamped branch in the expression; trace `TD/formulas.ini:24`.)

EOSERV application and differences from the original:

- **Hit roll**: EOSERV computes `hit_rate` as a `double` and draws `rand = util::rand(0,1)`;
  it misses if `rand > hit_rate` (`T/map.cpp:1560-1582, 1654-1667, 1987-2006`;
  `T/npc.cpp:1011-1029`). Original draws `random(100)` (integer 0..99) and hits when
  `random(100) < integer_percent` (`V/Packets.cpp:9302-9304, 9167-9169`,
  `V/Npccontrol.cpp:407-412`). The equality boundary differs: EOSERV hits when
  `rand <= hit_rate` (miss if `rand > hit_rate`), original hits for rolls 0..percent-1
  (miss if roll >= percent); both are standard threshold tests but use different RNG
  domains/rounding (`T/map.cpp:1579-1582`, `V/Packets.cpp:9304`).
- **Which hit formula**: EOSERV uses the same `hit_rate` formula for all attacks (player →
  NPC, PK, spells, NPC → player) (`T/map.cpp:1577, 1663, 2001, 2050`;
  `T/npc.cpp:1025`). Original uses `Combat_CalcHitRate` only for player melee and
  `Combat_CalcArmorPen` for spell hit and NPC hit (§2.1). EOSERV's default `hit_rate`
  gives `accuracy/(2*evade)` clamped 0.2..0.8 with 0.5 at 0/0 and 1.0 when sitting
  (`TD/formulas.ini:24`); original `Combat_CalcHitRate` gives 20..80 around a
  3/4-unit ramp (and `Combat_CalcArmorPen` gives 10..90), with no sitting special except
  NPC always-hit sitting (`V/Gamecontrol.cpp:59-90`, `V/Npccontrol.cpp:409-412`).
- **Damage roll**: EOSERV rolls `amount = util::rand(from.mindam, from.maxdam)` for melee
  (`T/map.cpp:1560`) and `util::rand(mindam+spell.mindam, maxdam+spell.maxdam)` for spells
  (`T/map.cpp:1987, 2036`); for NPC attacks it rolls
  `util::rand(npc.mindam, npc.maxdam + NPCAdjustMaxDam)` with default `NPCAdjustMaxDam=3`
  (`T/npc.cpp:1011`, `T/eoserv_config.cpp:124`). All are
  inclusive integer ranges via `T/util.cpp:311-314`. Original does **not** roll a uniform
  min..max base: it uses armor-penetration percent times min damage plus an extra
  `random(max-min+2)` roll (§2.2; `V/Packets.cpp:9306-9316`, `V/Npccontrol.cpp:414-423`).
  Original NPC max is `max_damage` with no +3 adjustment (`V/Npccontrol.cpp:414-420`).
- **Armor reduction**: EOSERV's default formula uses `target_armor`, `damage`, and the
  piecewise quadratic rule above (`TD/formulas.ini:25`), applied to all paths uniformly;
  original uses `Combat_CalcArmorPen` piecewise linear 10..90 around equal damage/armor
  and then a percent of min-damage hit (`V/Gamecontrol.cpp:26-57`,
  `V/Packets.cpp:9306-9312`). EOSERV's `damage` formula has **no `modifier` variable in
  the default line**; `modifier = MobRate`/`PKRate`/`1/MobRate` is provided
  (`T/map.cpp:1572, 1658, 1996, 2045`, `T/npc.cpp:1020`) for custom formulas/the legacy
  formula (`TD/formulas.ini:28-29`). Original has no configurable MobRate/PKRate
  multiplier (`V/Packets.cpp:9083-9502`, `V/Npccontrol.cpp:405-489`).
- **Critical**: EOSERV computes `critical` as a bool before the formula: for player
  attacks, `std::abs(int(npc.direction) - from.direction) != 2 || rand < CriticalRate`
  (and optionally `CriticalFirstHit` when `npc.hp == npc.ENF.hp` or for PK likewise), and
  for NPC attacks `std::abs(int(target.direction) - this->direction) != 2 || rand <
  CriticalRate` (`T/map.cpp:1561-1566, 1650-1652, 2037-2040`,
  `T/npc.cpp:1012-1014`). Default `CriticalRate=0.00`, `CriticalFirstHit=false`; the
  default formula multiplies damage by 1.5 when `critical` is true (`TD/formulas.ini:25`).
  Original has no random critical and uses facing/full-HP bonus only in specific paths
  (§2.6; `V/Packets.cpp:9347-9349` etc).
- **Limit damage**: EOSERV caps `amount` to `limitamount = min(amount, target.hp)` only when
  config `LimitDamage` is true (default true at `T/eoserv_config.cpp:216`)
  (`T/map.cpp:1584-1593, 2057-2066`). Original
  does not cap NPC damage to remaining NPC HP (overkill reported; `V/Packets.cpp:9358,
  9362, 9386`); original player HP approaches vary (`V/Packets.cpp:9209-9213`,
  `V/Npccontrol.cpp:468-473`).
- **Base damage**: EOSERV adds `BaseMinDamage=0` if `mindam==0 || !BaseDamageAtZero` and
  `BaseMaxDamage=1` if `maxdam==0 || !BaseDamageAtZero` with `BaseDamageAtZero=true`
  default (`T/character.cpp:1644-1648`, `T/eoserv_config.cpp:242-244`). Original has no
  such base-damage adjustment; stats can be 0 and the armor-damage step enforces min 1
  (`V/Packets.cpp:9308-9316`).
- **`target_sitting`**: EOSERV includes `target_sitting` in `hit_rate` (`TD/formulas.ini:24`;
  variable `sitting` from `Character::FormulaVars` line 1934, prefixed `target_sitting` for
  defender). Original only forces a 100% hit for an NPC attacking a sitting/on-chair
  player (`V/Npccontrol.cpp:409-412`); player melee against a sitting target has no such
  check (§2.3), and spells reject sitting casters but do not force hits on sitting targets
  (`V/Packets.cpp:9532-9533, 9758-9761, 9642-9645`).

#### 6.2.3 Class family formulas (`TD/formulas.ini:35-66`)

Raw lines:

```text
class.0.damage = 3 str /
class.0.accuracy = 3 agi /
class.0.evade = 5 agi /
class.0.defence = 4 con /

class.1.damage = 5 str /
class.1.accuracy = 3 agi /
class.1.evade = 3 agi /
class.1.defence = 4 con /

class.2.damage = 3 int /
class.2.accuracy = 3 wis /
class.2.evade = 4 agi /
class.2.defence = 5 con /

class.3.damage = 6 str /
class.3.accuracy = 5 agi /
class.3.evade = 5 agi /
class.3.defence = 5 con /

class.4.damage = 0
class.4.accuracy = 0
class.4.evade = 0
class.4.defence = 0
```

Clean infix under the reversed-operand RPN convention (`3 str /` = `str / 3`, etc):
`class.0` = damage `str/3`, accuracy `agi/3`, evade `agi/5`, defence `con/4`;
`class.1` = damage `str/5`, accuracy `agi/3`, evade `agi/3`, defence `con/4`;
`class.2` = damage `int/3`, accuracy `wis/3`, evade `agi/4`, defence `con/5`;
`class.3` = damage `str/6`, accuracy `agi/5`, evade `agi/4`, defence `con/5`;
`class.4` all zero. Since RPN arithmetic is double and the result is cast to `short`
(`T/character.cpp:1627-1633`), EOSERV truncates each value to short; the original also
truncates to integer `short` fields via integer division
(`V/Packets.cpp:8431-8462`). The numeric coefficients match the original groups 0..3 and
group 4 zero exactly (**verified** by comparing `TD/formulas.ini:38-66` with
`V/Packets.cpp:8431-8462`). Differences in application:

- EOSERV only uses these formulas if `UseClassFormulas=true`; default is `false`
  (`T/eoserv_config.cpp:240`, `T/character.cpp:1625-1642`). When false, EOSERV does:
  `mindam += adj_str/2`, `maxdam += adj_str/2`, `accuracy += adj_agi/2`,
  `evade += adj_agi/2`, `armor += adj_con/2` as C++ integer divisions
  (`T/character.cpp:1637-1641`). The original always uses its stat-group formulas (or 0
  for group 4) and has no `UseClassFormulas` switch (`V/Packets.cpp:8430-8467`).
- Both use `str/int/wis/agi/con` variables equal to **adjusted** stats
  (`T/character.cpp:1929`; original `adj_strength` etc, `V/Packets.cpp:8414-8419,
  8431-8462`). But EOSERV's ECF `type` (`T/eodata.cpp:388`) maps to the preset's
  `stat_group` byte (`P/classes.toml:31-39`); the preset's `parent_type` is ECF `base`
  (`P/classes.toml:18-29`, `T/eodata.cpp:387`).
- EOSERV `damage` formula result is added to both `mindam` and `maxdam` (`T/character.cpp:
  1627-1630`); original computes separate `class_min_damage` and `class_max_damage` with
  the same formula values (`V/Packets.cpp:8433-8461`).

#### 6.2.4 Other EOSERV formulas.ini notes / legacy lines

- `formulas.ini` also contains commented legacy/neo formulas for `hit_rate`/`damage`
  (`TD/formulas.ini:27-33`); they are commented out with `#` and therefore not loaded
  (`T/config.cpp:63-66`). The legacy `damage` line uses `modifier` and `ceil`; the
  "improved EO clone" line uses `exp`/`target_sitting` etc. A project formula editor
  should expose them only as presets/comments, not active defaults.
- EOSERV's `ExpRequired` is separate from `formulas.ini`: it builds
  `exp_table[i] = int(util::round(pow(double(i),3.0) * 133.1))` for i=1..253 (the table
  stops at 253, matching EO Studio's `max_level = 253`)
  (`T/world.cpp:519-523`; `T/util.hpp:95`, `T/util.cpp:321-324`). `util::round` is
  `floor(x+0.5)`, so this rounds to nearest, unlike original's truncation
  (`V/Gamecontrol.cpp:22`). Example difference: level 2 original 1064, EOSERV
  `round(1064.8)=1065`; level 3 original 3593, EOSERV `round(3593.7)=3594`
  (computed from cited expressions; **verified** arithmetic).
- EOSERV caps levelling at `MaxLevel` (default 250) and experience at `MaxExp` (default
  2,000,000,000) in NPC kill/item/quest/party loops (`T/npc.cpp:812-821`,
  `T/party.cpp:201-214`, `T/handlers/Item.cpp:295-301`, `T/quest.cpp:576-585`;
  defaults `T/eoserv_config.cpp:144-145`). Original has no explicit level cap or exp clamp
  in `Players.cpp:1444-1454` (§1.6).
- EOSERV stat/skill points per level defaults are `StatPerLevel=3`, `SkillPerLevel=3`
  (`T/eoserv_config.cpp:140-141`); original adds 3 stat and **4** skill points per level
  and resets to 4L (`V/Players.cpp:1460-1461`, `V/Packets.cpp:5630`). EOSERV resets to
  `level * StatPerLevel` / `level * SkillPerLevel` (`T/character.cpp:1826-1827`).
- EOSERV NPC movement/attack period uses `world_act_npcs` timer with `act_speed` from
  `NPCMovementRate` default `"0.9, 0.6, 1.3, 1.9, 3.7, 7.5, 15.0"` seconds per spawn
  type (indexed spawn_type 0..6; spawn_type 7 returns early) (`T/world.cpp:72-86`,
  `T/eoserv_config.cpp:258`, `T/npc.cpp:36, 164, 199-204`). Original's period is
  `2*act_ticks*200ms` from the table in §2.5 (`V/Npc.cpp:12-28`,
  `V/Npccontrol.cpp:167-173`); e.g. original spawn_type 0/1 = 400 ms vs EOSERV
  `speed_table[0]=0.9 s`, type 2 = 800 ms vs 1.3 s, etc (comparison **inferred** from
  reading both tables). EOSERV attack range checks Manhattan distance `abs(xdiff)==1 &&
  abs(ydiff)==0 || ...` i.e. adjacent, same as original attack distance ≤1
  (`T/npc.cpp:290-301`, `V/Npccontrol.cpp:245-280`).

## 7. Variable glossary and EO Studio source fields

The formula engine for EO Studio can name variables after preset fields and computed
character state. The table maps each variable used above to its source field. `P/` citations
show where the preset field is defined; `V/` citations show where the server reads it.

| Variable | Type / meaning in original formula | EO Studio source field | Server source / citation |
|---|---|---|---|
| `base_str`, `base_int`, `base_wis`, `base_agi`, `base_con`, `base_cha` | character base stats before equipment/class (integers) | character stat sheet; DB columns `stat_strenght`, `stat_intelligence`, `stat_wisdom`, `stat_agility`, `stat_constitution`, `stat_charisma` | `V/Packets.cpp:7188-7193`; `V/Players.cpp:316-322`; base incremented at `V/Packets.cpp:5711-5722` |
| `equip_str`, `equip_int`, `equip_wis`, `equip_agi`, `equip_con`, `equip_cha` | sum of equipped items' stat bonuses | sum of equipped `items.toml:str/intl/wis/agi/con/cha` (`P/items.toml:212-276`) | `V/Packets.cpp:3122-3127, 8495-8500` etc; `V/Itemvalue.h:60-65` |
| `class_str`, `class_int`, `class_wis`, `class_agi`, `class_con`, `class_cha` | class record stat additions | `classes.toml:str`, `intl`, `wis`, `agi`, `con`, `cha` (`P/classes.toml:41-105`) | `V/Packets.cpp:8413-8419`; `V/Classvalues.cpp:98-112` |
| `adj_str`, `adj_int`, `adj_wis`, `adj_agi`, `adj_con`, `adj_cha` | effective stat = base + equipment + class (in code called `adj_strength`, `adj_intelligence`, `adj_wisdom`, `adj_agility`, `adj_constitution`, `adj_charisma`) | computed from three rows above | `V/Player.cpp:160-168`; `V/Packets.cpp:8414-8419` |
| `stat_group` | integer class group selecting §1.3 formula | `classes.toml:stat_group` (`P/classes.toml:31-39`) | `V/Classvalues.cpp:98-105`; `V/Packets.cpp:8430-8462` |
| `parent_type` | ECF parent/base id for class requirement chain | `classes.toml:parent_type` (`P/classes.toml:18-29`) | `V/Classvalues.cpp:72-82, 120-131` |
| `level` | character level (int) | character progression; DB `level` | `V/Packets.cpp:7167`; `VS/schema.mysql.sql:46` |
| `experience` | total experience (int) | character progression; DB `experience` | `V/Packets.cpp:7166`; `V/Players.cpp:297` |
| `exp_required(level)` | experience needed to reach `level` | derived; not a preset field | `V/Gamecontrol.cpp:18-24` |
| `base_hp`, `base_tp`, `base_sp` | stored base maxima before level/stat/equipment formula | character base stats; DB `hp_max/mp_max/sp_max` (`V/Packets.cpp:7177-7181`) | `V/Player.cpp:171-198`; `V/Players.cpp:1462-1477` |
| `equip_bonus_hp`, `equip_bonus_tp` | sum of equipped item `hp`/`tp` | sum of equipped `items.toml:hp,tp` (`P/items.toml:130-150`) | `V/Packets.cpp:3120-3121, 8493-8494` etc; `V/Player.cpp:187-188` |
| `max_hp`, `max_tp`, `max_sp` | derived maxima, capped 64000 | derived | `V/Player.cpp:171-198` |
| `hp`, `tp` | current HP/TP | character state | `V/Player.h:131-138`; `V/Npccontrol.cpp:468-474`; `V/Packets.cpp:174-177, 9231-9234` |
| `weight_max` | max carried weight = min(250, adj_str+70) | derived | `V/Player.cpp:189-191`; `V/Player.h:38` |
| `weight_current` | current total carried weight | sum inventory+equipped weights | `V/Packets.cpp:8487, 8700`; inventory updates `V/Packets.cpp:1987, 2907` etc |
| `min_damage`, `max_damage` | player attack min/max (short) after equipment + class group | sum of equipped `items.toml:min_damage,max_damage` + class group | `V/Packets.cpp:3115-3116, 8414-8467`; `V/Player.h:149-150`; `P/items.toml:152-170` |
| `accuracy`, `evasion`, `armor` | player derived combat stats (short) | `items.toml:accuracy,evade,armor` sums + class group | `V/Packets.cpp:3115-3119, 8414-8467`; `V/Player.h:151-153`; `P/items.toml:172-200` |
| `element_resistances[0..6]` | player's 7-entry element power/resistance array | sum over equipped items with that `element` of `items.toml:element_damage` | `V/Player.h:159`; `V/Packets.cpp:3113-3114, 3191-3192, 8484-8485`; `P/items.toml:456-473` |
| `weapon_item_id` / weapon field | equipped weapon id; `GetElement` only for type Weapon | equipped `items.toml` record whose `type=Weapon` | `V/Packets.cpp:7202, 9320`; `V/Itemvalues.cpp:216-228`; `P/items.toml:456-473` |
| `weapon_element` | `items.toml:element` of equipped weapon (0..6) | `items.toml:element` on weapon record | `V/Itemvalues.cpp:217-227`; `P/items.toml:456-463` |
| `weapon_element_damage` | `items.toml:element_damage` of weapon; applied as resistance on equip, not passed as element.y | `items.toml:element_damage` | `V/Packets.cpp:3113-3114, 9321`; `P/items.toml:465-473` |
| `weapon_subtype` | `items.toml:subtype`; subtype 1 needs shield subtype 2 | `items.toml:subtype` | `V/Packets.cpp:9143-9146`; `P/items.toml:112-119` |
| `weapon_graphic_id` / ranged | `spec1` doll graphic determines range 1/6/0 | `items.toml:spec1` (`spec_value`) of equipped weapon; `P/items.toml:338-348` | `V/Weaponmap.h:16-24`; `V/Packets.cpp:9136-9142` |
| `npc_min_damage`, `npc_max_damage` | NPC attack damage range (int runtime/ENF short) | `npcs.toml:min_damage`, `max_damage` (`P/npcs.toml:137-155`) | `V/Npcvalues.cpp:305-306`; `V/Mapcontrol.cpp:934-935` |
| `npc_accuracy`, `npc_evade`, `npc_armor` | NPC combat stats | `npcs.toml:accuracy`, `evade`, `armor` (`P/npcs.toml:157-185`) | `V/Npcvalues.cpp:307-309`; `V/Mapcontrol.cpp:936-938` |
| `npc_hp`, `npc_max_hp` | current/max NPC HP; max from ENF hp (floor 1) | `npcs.toml:hp` (`P/npcs.toml:114-124`) | `V/Npcvalues.cpp:303, 317-318, 352-364`; `V/Npccontrol.cpp:100-101` |
| `npc_type` | NPC behaviour type; 1..5 fightable, 2 always aggressive | `npcs.toml:type` (`P/npcs.toml:91-99`) | `V/Npcvalues.cpp:301, 367-381`; `V/Mapcontrol.cpp:925-929`; `V/Packets.cpp:9284` |
| `npc_behavior_id` | behaviour id; `0` permits chase assignment | `npcs.toml:behavior_id` (`P/npcs.toml:101-112`) | `V/Npcvalues.cpp:302`; `V/Packets.cpp:9355-9357` |
| `npc_boss`, `npc_child` | boss/child flags for child aggro/removal | `npcs.toml:boss`, `child` (`P/npcs.toml:69-89`) | `V/Npcvalues.cpp:299-300`; `V/Mapcontrol.cpp:932-933`; `V/Packets.cpp:9350-9351, 9375-9377` |
| `npc_element_weakness`, `npc_element_weakness_damage` | element weakness index and its damage table value | `npcs.toml:element_weakness`, `element_weakness_damage` (`P/npcs.toml:216-233`) | `V/Npcvalues.cpp:313-314`; `V/Mapcontrol.cpp:939-943` |
| `npc_experience` | XP awarded on kill | `npcs.toml:experience` (`P/npcs.toml:246-255`) | `V/Npcvalues.cpp:316, 338-350`; `V/Packets.cpp:9364` |
| `npc_facing`, `npc_direction` | facing (for back bonus) and walking direction | runtime NPC state from map spawn/attack; spawn attack direction 0 initially | `V/Npc.h:28,52`; `V/Npccontrol.cpp:453-467`; `V/Mapcontrol.cpp:920-923` |
| `player_direction`, `player_sitting`, `player_on_chair` | facing and sitting flags | character runtime state | `V/Player.h:121,258-259`; `V/Packets.cpp:8964, 9006-9007, 9060-9071, 9129` |
| `spell_type` (`skill_type`) | 0 Heal, 1 Attack, 2 Bard, 3 Discover | `spells.toml:type` (`P/spells.toml:141-149`) | `V/Skillvalues.cpp:200-209`; `V/Packets.cpp:9578-9579, 9632, 9739, 9993` |
| `spell_target_type` (`target_type`) | 0 Normal, 1 Self, 2 Reserved, 3 Group | `spells.toml:target_type` (`P/spells.toml:179-186`) | `V/Skillvalues.cpp:188-198`; `V/Packets.cpp:9567-9575, 9913-9921, 9971-9979` |
| `spell_tp_cost` | TP deducted on cast | `spells.toml:tp_cost` (`P/spells.toml:88-97`) | `V/Skillvalues.cpp:212-222`; `V/Packets.cpp:9589, 9939, 9996` |
| `spell_hp_heal` | flat HP healed | `spells.toml:hp_heal` (`P/spells.toml:281-290`) | `V/Skillvalues.cpp:224-234`; `V/Packets.cpp:9606, 9926, 9984` |
| `spell_min_damage`, `spell_max_damage` | added to caster min/max damage | `spells.toml:min_damage`, `max_damage` (`P/spells.toml:221-239`) | `V/Skillvalues.cpp:160-172`; `V/Packets.cpp:9647-9650, 9763-9766` |
| `spell_element`, `spell_element_power` | element kind and power (`element.y` for spell multiplier) | `spells.toml:element`, `element_power` (`P/spells.toml:151-168`) | `V/Skillvalues.cpp:174-186`; `V/Packets.cpp:9664, 9780` |
| `spell_cast_time` | cast time units; `30 * cast_time` client tick offset | `spells.toml:cast_time` (`P/spells.toml:110-118`) | `V/Skillvalues.cpp:236-249`; `V/Packets.cpp:9520-9522` |
| `spell_sp_cost` | SP cost field | `spells.toml:sp_cost` (`P/spells.toml:99-108`); **unused by original server** | `V/Skillvalues.cpp:112-153` (no getter/use) |
| `spell_nature` | Spell/Skill nature field | `spells.toml:nature` (`P/spells.toml:120-127`); **unused in combat** | `V/Skillvalue.h:32`; `V/Skillvalues.cpp:128` |
| `spell_target_restrict` | target restriction enum | `spells.toml:target_restrict` (`P/spells.toml:170-177`); **unused by server** | `V/Skillvalue.h:37`; `V/Skillvalues.cpp:133` |
| `spell_element`/`element_power` in EOSERV | EOSERV ESF doesn't expose these in formulas.ini; original mapping above | `spells.toml:element`, `element_power` | `V/Skillvalues.cpp:174-186` |
| `last_client_tick`, `attack_tick`, `cast_time` | client timing gates | runtime packet fields; not preset | `V/Packets.cpp:9100-9107, 9520-9522, 9536-9542` |
| `random(n)` result | Borland RTL draw 0..n-1 | RNG stream; not a data field | `VC/BorlandRandom.cpp:65-71`; §0.1 |
| EOSERV variables `str,int,wis,agi,con,cha` | EOSERV `FormulaVars` map these to `adj_str/adj_intl/...` (adjusted stats, not base) | same as `adj_*` above | `T/character.cpp:1929` |
| EOSERV `base_str,base_int,base_wis,base_agi,base_con,base_cha` | EOSERV maps these to raw base stats | base character stats | `T/character.cpp:1930` |
| EOSERV `level, experience, hp, maxhp, tp, maxtp, maxsp, weight, maxweight, karma, mindam, maxdam` | character formula variables | character state / derived; see `V/` equivalents | `T/character.cpp:1927-1928` |
| EOSERV `display_str,...`, `admin, bot, usage, class, gender, race, hairstyle, haircolor, mapid, x, y, direction, sitting, hidden, whispers, goldbank, statpoints, skillpoints` | extra EOSERV vars available to custom formulas | runtime/character fields; not part of original combat formulas | `T/character.cpp:1931-1935` |
| EOSERV NPC vars `npc, hp, maxhp, mindam, maxdam, accuracy, evade, armor, x, y, direction, mapid` | NPC formula variables; `target_` prefix for defender | NPC preset fields / runtime | `T/npc.cpp:1114-1121`; `P/npcs.toml:114-238` |
| EOSERV `modifier, damage, critical` | combat-call variables | `damage` = rolled base damage; `modifier` = MobRate/PKRate; `critical` bool | `T/map.cpp:1568-1574, 1654-1660, 1992-1998, 2041-2047`; `T/npc.cpp:1016-1022`; `T/eoserv_config.cpp:221-224` |

Unused preset combat-related fields (documented here so the formula/UI does not imply
they affect combat): item `return_damage`, `light_resistance`, `dark_resistance`,
`earth_resistance`, `air_resistance`, `water_resistance`, `fire_resistance`
(`P/items.toml:202-210, 278-336`; grep in `V/*.cpp` only load/copy); NPC `tp`,
`return_damage`, `element`, `element_damage`, `level` (`P/npcs.toml:127-135, 187-214,
235-244`; not copied to runtime `Npc` in `V/Mapcontrol.cpp:932-943`); spell `sp_cost`,
`nature`, `target_restrict`, `target_time`, `reserved_skill_range_area`, `max_skill_level`,
`accuracy`, `evade`, `armor`, `return_damage`, `tp_heal`, `sp_heal`, `str,intl,wis,agi,con,
cha` (`P/spells.toml:99-128, 170-219, 241-279, 292-378`; no getters/uses in
`V/Skillvalues.cpp:160-249`). NPC `level`/`race` may be used outside combat in other
systems, but not in any formula in §1-§5 (`V/Npcvalues.cpp:289-316`; `V/Packets.cpp`
combat blocks).

## 8. Worked example

The 0.3.x presets define fields but do not ship record values; the following uses
**symbolic/illustrative values** that are valid values of the preset fields. Names are
illustrative labels only; substitute actual EIF/ENF/ECF records when test data is available.
All steps use the exact formulas and integer/float truncation rules above.

### 8.1 Inputs

Class record (class id 1) with preset fields (`P/classes.toml:18-105`):

| field | value |
|---|---:|
| `parent_type` | 0 |
| `stat_group` | 0 (Melee; if your class-1 record has a different `stat_group`, use that group's row in §1.3) |
| `str` | 5 |
| `intl` | 2 |
| `wis` | 2 |
| `agi` | 4 |
| `con` | 3 |
| `cha` | 0 |

Level-10 character with given base stats and only a weapon equipped (all other base
equipment bonuses 0; all element resistances 0; no sitting):

| character field | value |
|---|---:|
| level | 10 |
| base_str / base_int / base_wis / base_agi / base_con / base_cha | 20 / 5 / 5 / 15 / 10 / 0 |
| stat_points / skill_points | 27 / 36 (not needed for combat; 3·9 / 4·9 for the nine level-ups from 1 to 10) |
| equipped weapon | "Short Sword" (named illustrative weapon) |

Weapon record "Short Sword" using `items.toml` fields (`P/items.toml:101-200, 202-210,
456-473`) — all unspecified fields 0/None:

| item field | value |
|---|---:|
| `type` | Weapon (10) |
| `subtype` | None (0) |
| `min_damage` | 5 |
| `max_damage` | 10 |
| `accuracy` | 2 |
| `evade` | 0 |
| `armor` | 0 |
| `str/intl/wis/agi/con/cha` | 0 / 0 / 0 / 0 / 0 / 0 |
| `element` | None (0) |
| `element_damage` | 0 |
| `weight` | arbitrary (not needed for combat; say 1) |

NPC "Rat" using `npcs.toml` fields (`P/npcs.toml:114-236, 246-255`) — all unspecified
fields 0/None:

| NPC field | value |
|---|---:|
| `type` | Passive (1; fightable types are 1..5) |
| `hp` | 100 |
| `min_damage` | 3 |
| `max_damage` | 6 |
| `accuracy` | 10 |
| `evade` | 5 |
| `armor` | 4 |
| `element_weakness` | None (0) |
| `element_weakness_damage` | 0 |
| `experience` | 10 |
| `boss` / `child` | 0 / 0 |

### 8.2 Character effective stats

Using §1.2-§1.3 and the cited server code:

```text
adj_str  = 20 + 0 + 5 = 25
adj_int  = 5  + 0 + 2 = 7
adj_wis  = 5  + 0 + 2 = 7
adj_agi  = 15 + 0 + 4 = 19
adj_con  = 10 + 0 + 3 = 13
adj_cha  = 0  + 0 + 0 = 0

stat_group 0:
  class_min_damage = class_max_damage = floor(25 / 3) = 8
  class_accuracy   = floor(19 / 3) = 6
  class_evasion    = floor(19 / 5) = 3
  class_armor      = floor(13 / 4) = 3

equipment (weapon only): min_damage +5, max_damage +10, accuracy +2, evade +0, armor +0
  min_damage   = 5 + 8  = 13
  max_damage   = 10 + 8 = 18
  accuracy     = 2 + 6  = 8
  evasion      = 0 + 3  = 3
  armor        = 0 + 3  = 3
```

Citations for the input effects/order: `V/Packets.cpp:7222-7225`,
`V/Packets.cpp:8414-8467`, `V/Packets.cpp:3112-3127`; preset fields
`P/classes.toml:41-105`, `P/items.toml:152-200`. The class/weapon/NPC numbers are
illustrative inputs, not extracted game data.

### 8.3 Player "Short Sword" swing at NPC "Rat"

Target is within reach 1, attacker not sitting, weight check passes; direction valid.
Player melee uses `Combat_CalcHitRate` and §2.2 (§2.1-§2.3 citations).

**Hit chance**

`accuracy = 8`, `evade = 5`, factor `0.9`:

```text
a > e:
  high_limit = e*f + e + 1 = 5*0.9 + 5 + 1 = 10.5
  high_span  = high_limit - e = 5.5
  result_double = 50 + ((8 - 5) / 5.5) * 30
                = 50 + (3/5.5)*30
                = 50 + 16.363636... = 66.363636...
  hit_rate = trunc(66.363636...) = 66   // integer percent
```

So the hit roll is `random(100) < 66`: values `0..65` hit, `66..99` miss. Hit probability =
`66/100` for the exact `random(100)` distribution (modulo bias described in §0.1:
probability is `#{r∈0..99: r<66}` = 0.66 because the 31-bit draw mod100 is mapped to
rolls; exact per-roll probabilities are `P(roll=k) = #{x in 0..2^31-1 : x mod100 = k}/2^31`,
with `k=0..65` summing to slightly above/below 0.66 depending on n; the threshold condition
is exactly 66 of 100 outcomes).

**Damage when hit**

```text
avg = floor((13 + 18) / 2) = 31 / 2 = 15          // integer division
pen = combat_armor_pen(15, 4, 0.8)
    since 15 > 4:
      high_limit = 4*0.8 + 4 + 1 = 8.2
      high_span  = 8.2 - 4 = 4.2
      since 15 > 8.2: pen = 90

base_term = 0.01 * max(13, 1) = 0.13
R = random(18 - 13 + 2) = random(7) ∈ {0,1,2,3,4,5,6}
raw = trunc(90 * 0.13 + R) = trunc(11.7 + R)
damage = max(1, raw)
       = 11, 12, 13, 14, 15, 16, 17 for R = 0..6
```

Element is None: `element` branch does not multiply (`V/Packets.cpp:9322-9345`).
Rat is at full HP on the first hit (and/or if `npc.facing == attacker.direction`):
`damage += damage / 2` (§2.6; `V/Packets.cpp:9347-9349`). If instead the Rat is already
damaged and not facing the same direction, this bonus does not apply.

| R (`random(7)`) conditional on hit | after armor damage | first-blow/full-HP bonus `damage + damage/2` |
|---:|---:|---:|
| 0 | 11 | 11 + 5 = 16 |
| 1 | 12 | 12 + 6 = 18 |
| 2 | 13 | 13 + 6 = 19 |
| 3 | 14 | 14 + 7 = 21 |
| 4 | 15 | 15 + 7 = 22 |
| 5 | 16 | 16 + 8 = 24 |
| 6 | 17 | 17 + 8 = 25 |

All seven `R` values are equally likely conditional on a hit (each corresponds to one
`random(7)` result, modulo the same RNG bias; the mapping is deterministic and strictly
order-preserving here; `V/Packets.cpp:9313-9316`). Therefore, conditional on the hit roll
passing:

- Damage distribution when **not** full HP and not same-direction facing:
  `P(11)=P(12)=...=P(17)=1/7` (each `1/7 ≈ 14.2857%`).
- Damage distribution on a **full-HP or same-facing** target:
  `P(16)=P(18)=P(19)=P(21)=P(22)=P(24)=P(25)=1/7` (no duplicate values in this example;
  note `damage + damage/2` is integer-divided and can collide for other ranges but here all
  seven results are distinct).
- Unconditional per attack (including miss), first-blow/full-HP case:
  `P(0) = 34/100` (miss; no damage roll consumed), and for each `v` in
  `{16,18,19,21,22,24,25}`, `P(v) = (66/100) * (1/7) = 66/700 ≈ 0.0942857`.
  (The exact 31-bit modulo probabilities of hit roll and `random(7)` are given by §0.1;
  treating `random(7)` outcomes as seven equiprobable buckets is the intended
  distribution.)
- If Rat has 100 HP and this is the first hit at full HP: `16..25` (mean
  `(16+18+19+21+22+24+25)/7 = 145/7 ≈ 20.71` conditional on hit). Hit points after first
  hit are `100 - v` for each v; no kill in one hit. Subsequent hits have no full-HP bonus
  unless facing condition applies.

If the weapon had a non-None element, insert §5's `combat_element_mult` before the full-HP
bonus using the mapping table; here `element=0` gives multiplier 1.0 (`V/Packets.cpp:9318-
9345`). Experience on killing the Rat is its `experience = 10` (solo, no party:
§4.1; `V/Packets.cpp:9364-9392`).

## 9. Open questions

1. **Real class-1 record vs preset schema.** `classes.toml` defines fields only; the test
   data ECF is not in the repo, so the worked example assumes class 1 has `stat_group=0`.
   Which `stat_group` do the shipped 0.3.x classes use, and should the simulator expose
   the class name/group mapping read from the project data? (`P/classes.toml:18-105`;
   `V/Classvalues.cpp:98-112`.)
2. **Level cap and overflow — resolved (M4.7 Q1).** The decision is `max_level = 253` in
   `formulas.toml` and its defaults. The exp table stops at 253, the simulator clamps
   levels to `1..=max_level`, validation errors above `min(max_level, field encoding
   capacity)` (`level-above-cap`), and level spin boxes stop at their schema encoding
   capacity (253 for short fields, 252 for char fields). Original code has no explicit `MaxLevel`
   clamp in `Players.cpp:1444-1454`; `Exp_RequiredForLevel` overflows `int` at level 253
   (`V/Gamecontrol.cpp:18-24`). EOSERV defaults `MaxLevel=250`, `MaxExp=2,000,000,000`
   (`T/eoserv_config.cpp:144-145`) and its exp table array has entries 0..=253.
3. **Element mapping oddities.** The original mapping sends `Earth` to defender index 6,
   `Wind` to 3, `Water` to 4, `Fire` to 5, and grants `Dark` a special
   `atk_power + element.y/10 + 8` branch that ignores `target_value`
   (`V/Packets.cpp:9322-9345, 9781-9804`; `V/Gamecontrol.cpp:92-116`). Are these
   intentional original formulas to preserve as defaults, or should EO Studio offer a
   "sensible" element table as an alternate? Also, should `NPC.element`/`element_damage`
   (currently unused) have a formula slot in the editor?
4. **Spell and NPC unused fields.** `spells.toml:sp_cost`, `nature`, `target_restrict`,
   `target_time`, `max_skill_level`, `accuracy/evade/armor/return_damage`, `tp_heal`,
   `sp_heal` and stat bonuses; `npcs.toml:tp,return_damage,element,element_damage,level`;
   `items.toml:return_damage` and the six `*_resistance` fields are not read by combat
   (`V/Skillvalues.cpp:160-249`, `V/Mapcontrol.cpp:932-943`, `V/Itemvalues.cpp:122-153`).
   Confirm they should be shown as unused in the formula editor and omitted from simulator
   variables (as opposed to future formula slots).
5. **Bracer1 double `min_damage` bug — resolved (M4.7 Q1).** It is a server bug and is
   not inherited: the default `equip_min_damage` formula counts the bracer1 slot's
   `min_damage` once, matching live equip (`V/Packets.cpp:3115`), and the simulator uses
   that single count. `V/Packets.cpp:8826-8827` still documents the original login-rebuild
   double addition for reference.
6. **Encumbrance threshold and weight tracking.** Attack/spell refuses when
   `weight_max + 2 < weight_current`, i.e. allows up to 252 if `weight_max=250`
   (`V/Packets.cpp:9090-9091, 9511-9512`). Should the simulator's weight check use this
   `max+2` quirk or strict `weight_current > weight_max`? Also `item.weight` for equipped
   items is added at login rebuild but live equip/unequip does not adjust total weight
   (`V/Packets.cpp:8487, 3110-3130` — **inferred** total stays same); if the simulator
   tracks weight from inventory + equipment directly, it should sum both.
7. **Sitting/on-chair and hit formulas.** Original player melee does not auto-hit sitting
   targets, spells do not check target sitting, NPC attacks force 100% on sitting/on-chair
   players (`V/Npccontrol.cpp:409-412`, `V/Packets.cpp:9160-9209`). EOSERV's default
   `hit_rate` uses `target_sitting ? 1.0` for every path (`TD/formulas.ini:24`). Which
   behaviour should the editable `hit_rate` default expose: original path-specific
   condition or a single formula with `target_sitting`? Also `on_chair` vs `sitting` are
   separate flags (`V/Player.h:258-259`, `V/Player.cpp` references) but EOSERV only has one
   `sitting` var (`T/character.cpp:1934`).
8. **Original `Combat_CalcArmorPen` reused as spell/NPC hit chance.** Is the use of
   `Combat_CalcArmorPen` instead of `Combat_CalcHitRate` for spell/NPC hit checks
   (`V/Packets.cpp:9643, 9759`; `V/Npccontrol.cpp:407`) intended original behaviour that
   the project formula set should encode, or a quirk to be made configurable? It changes
   the range from 20..80 to 10..90 and the ramp.
9. **EOSERV reversed RPN operand order.** EOSERV's evaluator treats `a b op` as `b op a`
   and `A B C ?` as `C ? B : A` (`T/util/rpn.cpp:70-180`), while `formulas.ini` comments
   call the format RPN (`TD/formulas.ini:1-2`). When EO Studio converts `formulas.toml`
   infix to/from EOSERV RPN, should it emit tokens in EOSERV's reversed operand order (to
   match EOSERV's evaluator) or conventional postfix? This must be pinned before round-trip
   tests; otherwise EOSERV would evaluate a converted formula with swapped operands for
   subtraction/division/ternary.
10. **Drops and RNG coupling.** Original pre-rolls drops at NPC spawn using the shared
    RNG (`V/Npccontrol.cpp:104-106`), whereas EOSERV rolls at kill with configurable share
    and drop-rate modes (`T/npc.cpp:560-668`). If the simulator models drops, should the
    spawn-time pre-roll timing be modelled (otherwise NPC spawn consumes RNG differently
    from combat), and should drop ownership be always killer (eo-verity) or damage share?
11. **Party roster edge.** `CountPartyMembers()` counts `party_ids[0..8]` (9 slots,
    `V/Player.cpp:109-119`) while `PARTY_MAX_MEMBERS=10` and party share loops
    `party_ids[0..9]` (`V/Player.h:36`, `V/Packets.cpp:8896, 8941`). Is the 10th slot
    intentionally unused (off-by-one in original code) and should the simulator use 9 or
    10? Also party share modifies local `exp` to 0 for later members if maxkills triggers
    on one member (`V/Packets.cpp:8918-8923`); preserve or fix?
12. **Maxkills/Captcha/cheater hooks.** `CaptchaKill` (`V/Packets.cpp:9367, 9821`),
    `maxkills` exp zeroing (`V/Packets.cpp:9387-9391, 9842-9846`), and cheater exp removal
    (`V/Packets.cpp:9414-9418, 9873-9876`) are eo-verity/original server conditions
    external to the base combat math. Should the default project formulas include hooks
    for them or leave them as simulator options (default off)?
13. **Regeneration timing.** Player regen triggers at `recover_ticks > 60` on one-second
    game ticks (`V/Packets.cpp:168-184`) and NPC regen at `regen_counter > 450` on 200 ms
    NPC ticks (`V/Npccontrol.cpp:118-124, 315-316`); both are nominal timer periods (10 ms
    VCL timer nominal, `V/MainForm.cpp:140-142, 215-229`). Should the simulator expose
    nominal 200 ms/1 s intervals as constants or ignore regen? And `Player_RegenHpTp` heals
    `sitting` but not `on_chair` (`V/Players.cpp:1384-1406`); on-chair is not treated as
    sitting for regen although NPC attack treats both as always hit
    (`V/Npccontrol.cpp:410`).
14. **`Combat_CalcElementMult` short parameter narrowing and `element_power` sign/range.**
    The function signature takes `short atk_power` and `short target_value`
    (`V/Gamecontrol.cpp:93`, `V/Gamecontrol.h:31`) and `SkillValue::element_power` is
    `short` (`V/Skillvalue.h:36`). Preset fields allow up to 64008, beyond signed 16-bit;
    should EO Studio clamp/mask these as the server's narrowing conversion does, or reject
    out-of-range values in validation? (C++ narrowing is **inferred** implementation
    specific.)
15. **EOSERV class group 4 and default fallback.** EOSERV's `UseClassFormulas=false`
    default (`T/eoserv_config.cpp:240`) uses `str/2` for all classes, which differs from
    original's stat-group formulas and group-4 zero (`T/character.cpp:1625-1642`,
    `V/Packets.cpp:8430-8467`). When exporting original defaults to `formulas.ini`, should
    it also set `UseClassFormulas=true`? Need decide how project export maps the
    `UseClassFormulas` flag. Also EOSERV's `class.4` keys exist but `formulas.ini` has no
    `class` fallback for a missing index; original groups beyond 4 silently give zero
    (`V/Packets.cpp:8430-8462`) whereas EOSERV looks up `class.<ecf.type>.*` and would
    throw/underflow if missing? (`T/character.cpp:1627-1633`; EOSERV config validator does
    not show validation of required formula keys — `T/eoserv_config.cpp:79` only sets
    filename; **inferred** failure if key absent). Should EO Studio define `class.*` for
    every `stat_group` present in project data.

