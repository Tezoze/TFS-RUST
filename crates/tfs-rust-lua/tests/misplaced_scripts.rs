//! A script that does nothing gets a warning: it registers a type its folder is not for, or it
//! never calls `register()`.

#[path = "support/edited_pack.rs"]
mod edited_pack;
#[path = "support/warnings.rs"]
mod warnings;

use edited_pack::EditedPack;
use tfs_rust_common::{DataPaths, MechanicsVersion, ProtocolVersion};
use tfs_rust_lua::{
    LuaRuntime, inject_door_tables_from_global, load_action_scripts, load_all_talkaction_scripts,
    load_chat_channel_scripts, load_data_lib, load_move_event_scripts, load_scripts_interface,
};
use warnings::warnings_of;

/// Every script loader, in the order of a start.
fn load_all(pack: &EditedPack, version: MechanicsVersion) -> LuaRuntime {
    let data = pack.root();
    let paths = DataPaths::for_version(data, version);
    let items = tfs_rust_content::items::ItemDatabase::load_paths(&paths).expect("items");
    let mut lua = LuaRuntime::new().expect("lua");
    lua.set_data_paths(paths).expect("paths");
    load_chat_channel_scripts(&mut lua, data).expect("channels");
    load_all_talkaction_scripts(&mut lua, data).expect("talkactions");
    inject_door_tables_from_global(&lua, data).expect("tables");
    load_data_lib(&lua, data).expect("lib");
    lua.register_data_lib_native().expect("native lib");
    load_scripts_interface(&lua, data).expect("events");
    load_action_scripts(&mut lua, data).expect("actions");
    load_move_event_scripts(&mut lua, data).expect("movements");
    lua.load_weapon_scripts(data).expect("weapons");
    lua.load_spell_scripts(data).expect("spells");
    lua.load_npc_definitions(data, &items).expect("npcs");
    lua
}

fn warnings_for(files: &[(&str, &str)]) -> Vec<String> {
    let pack = EditedPack::new(files);
    warnings_of(|| load_all(&pack, ProtocolVersion::V772.into())).0
}

#[test]
fn the_shipped_scripts_are_quiet() {
    let pack = EditedPack::new(&[]);
    for version in [
        MechanicsVersion::V740,
        ProtocolVersion::V772.into(),
        ProtocolVersion::V800.into(),
        ProtocolVersion::V860.into(),
    ] {
        let (warnings, _) = warnings_of(|| load_all(&pack, version));
        assert_eq!(warnings, [] as [&str; 0], "{version:?}");
    }
}

const ACTION: &str = "local a = Action()\nfunction a.onUse() return true end\na:id(3031)\n";
const TALK: &str = "local t = TalkAction('!x')\nfunction t.onSay() return false end\n";
const MOVE: &str = "local m = MoveEvent()\nfunction m.onStepIn() return true end\nm:id(3031)\n";
const LOGIN: &str = "local c = CreatureEvent('x')\nfunction c.onLogin() return true end\n";
const TIMER: &str = "local g = GlobalEvent('x')\nfunction g.onStartup() return true end\n";
const CHANNEL: &str = "local c = Channel(77, 'x')\n";
const SPELL: &str = "local s = Spell(SPELL_INSTANT)\nfunction s.onCastSpell() return true end\ns:name('x')\ns:words('x')\n";
const WEAPON: &str = "local w = Weapon(WEAPON_WAND)\nw:id(3074)\n";
const NPC: &str = "local n = NpcType('Bob')\n";
const EVENT: &str = "local ec = EventCallback\nec.onLook = function() end\n";

/// Every type in every folder: only its own folder takes it.
#[test]
fn a_type_in_the_wrong_folder_is_reported() {
    let types = [
        ("Action", ACTION, "a", "data/scripts/actions/"),
        ("TalkAction", TALK, "t", "data/scripts/talkactions/"),
        ("MoveEvent", MOVE, "m", "data/scripts/movements/"),
        ("CreatureEvent", LOGIN, "c", "data/scripts/creaturescripts/"),
        ("GlobalEvent", TIMER, "g", "data/scripts/globalevents/"),
        ("Channel", CHANNEL, "c", "data/scripts/chatchannels/"),
        ("Spell", SPELL, "s", "data/scripts/spells/"),
        ("Weapon", WEAPON, "w", "data/scripts/weapons/"),
        ("NpcType", NPC, "n", "data/npc/scripts/"),
        ("EventCallback", EVENT, "ec", "data/scripts/eventcallbacks/"),
    ];
    let events = ["CreatureEvent", "GlobalEvent", "EventCallback"];
    let mut files = Vec::new();
    let mut expected = Vec::new();
    for (folder, own) in [
        ("scripts/chatchannels", &["Channel"][..]),
        ("scripts/talkactions", &["TalkAction"]),
        ("scripts/creaturescripts", &events),
        ("scripts/globalevents", &events),
        ("scripts/eventcallbacks", &events),
        ("scripts/actions", &["Action"]),
        ("scripts/movements", &["MoveEvent"]),
        ("scripts/weapons", &["Weapon"]),
        ("scripts/spells", &["Spell"]),
        ("npc/scripts", &["NpcType"]),
        ("npc/lib", &[]),
        ("scripts", &[]),
        ("scripts/lib", &[]),
    ] {
        for (name, script, var, right) in types.iter().filter(|(name, ..)| !own.contains(name)) {
            let file = format!("{folder}/zz_{name}.lua");
            expected.push((
                format!("{file}: its {name} "),
                format!("move it to {right}"),
            ));
            files.push((file, format!("{script}{var}:register()")));
        }
    }
    let files: Vec<(&str, &str)> = files.iter().map(|(p, t)| (&**p, &**t)).collect();
    let warnings = warnings_for(&files);
    assert_eq!(warnings.len(), expected.len(), "{warnings:#?}");
    for (start, end) in expected {
        let found = warnings
            .iter()
            .any(|w| w.contains(&start) && w.ends_with(&end));
        assert!(found, "{start}..{end}: {warnings:#?}");
    }
}

/// One file with several types: the one that fits its folder works, the others are reported.
#[test]
fn a_file_with_several_types_keeps_its_own() {
    let both = format!("{ACTION}a:register()\n{TALK}t:register()");
    let pack = EditedPack::new(&[("scripts/talkactions/both.lua", &both)]);
    let mut lua = LuaRuntime::new().expect("lua");
    // The second time is what `/reload talkactions` does.
    for _ in 0..2 {
        let (warnings, defs) = warnings_of(|| load_all_talkaction_scripts(&mut lua, pack.root()));
        assert!(defs.expect("commands").iter().any(|d| d.words == "!x"));
        let [warning] = &warnings[..] else {
            panic!("{warnings:#?}");
        };
        assert!(warning.contains("both.lua: ") && warning.contains("Action"));
    }
}

#[test]
fn an_object_without_register_is_reported() {
    let scripts = [
        ("scripts/actions/zz.lua", ACTION, "Action"),
        ("scripts/talkactions/zz.lua", TALK, "TalkAction"),
        ("scripts/movements/zz.lua", MOVE, "MoveEvent"),
        ("scripts/creaturescripts/zz.lua", LOGIN, "CreatureEvent"),
        ("scripts/globalevents/zz.lua", TIMER, "GlobalEvent"),
        ("scripts/eventcallbacks/zz.lua", EVENT, "EventCallback"),
        ("scripts/chatchannels/zz.lua", CHANNEL, "Channel"),
        ("scripts/spells/zz.lua", SPELL, "Spell"),
        ("scripts/weapons/zz.lua", WEAPON, "Weapon"),
        ("npc/scripts/zz.lua", NPC, "NpcType"),
    ];
    let warnings = warnings_for(&scripts.map(|(file, script, _)| (file, script)));
    assert_eq!(warnings.len(), scripts.len(), "{warnings:#?}");
    for (file, _, name) in scripts {
        let text = format!("{file}: 1 {name} made without a call of :register()");
        assert!(
            warnings.iter().any(|w| w.contains(&text)),
            "{text}: {warnings:#?}"
        );
    }
}

/// `EventCallback` is one shared table, so it can lose a function or an event name.
#[test]
fn an_event_callback_that_is_lost_is_reported() {
    let twice = "local ec = EventCallback\nec.onLook = print\nec.onTurn = print\nec:register()";
    let typo = "local ec = EventCallback\nec.onLok = print";
    let no_function = "local ec = EventCallback\nec.onLook = 5";
    let warnings = warnings_for(&[
        ("scripts/eventcallbacks/twice.lua", twice),
        ("scripts/eventcallbacks/typo.lua", typo),
        ("scripts/eventcallbacks/value.lua", no_function),
        (
            "scripts/eventcallbacks/empty.lua",
            "EventCallback:register()",
        ),
        (
            "scripts/eventcallbacks/fine.lua",
            "local ec = EventCallback\nec.onLook = print\nec:register()\nec.onTurn = print\nec:register()",
        ),
    ]);
    assert_eq!(warnings.len(), 4, "{warnings:#?}");
    for text in [
        "twice.lua: EventCallback.onTurn takes the place of one",
        "typo.lua: EventCallback.onLok is not an event",
        "value.lua: EventCallback.onLook must be a function",
        "empty.lua: EventCallback:register() has no function",
    ] {
        assert!(
            warnings.iter().any(|w| w.contains(text)),
            "{text}: {warnings:#?}"
        );
    }
}

/// `for` loops make many objects under one name; one that is not registered is found.
#[test]
fn objects_are_counted_one_by_one() {
    let script = format!(
        "for i = 1, 3 do\n{ACTION}\nif i ~= 2 then a:register() end\nend\ncollectgarbage()"
    );
    let warnings = warnings_for(&[("scripts/actions/zz.lua", &script)]);
    assert_eq!(warnings.len(), 1, "{warnings:#?}");
}

/// An NPC file: fields the server does not know, and two conditions in one table.
#[test]
fn npc_typos_are_reported() {
    let script = r#"
local n = NpcType("Bob")
n:appearance({ lookTyp = 130 })
n:movement({ radius = 3, spede = 10 })
n:voice({ text = "a", interval = 1000, chance = 5, yell = true })
n:shop({ item = {}, items = { { id = 3031, byu = 5 } }, messages = { bougth = "a" } })
n:destinations({ { name = "a", x = 1, y = 1, z = 7, prise = 5 }, prices = 5 })
n:dialogue(NpcDialogue({
	polici = "queued_single_focus",
	rules = {
		{
			lines = 3,
			when = { { situation = "address", words = { "hi$" } } },
			actions = { { say = "Hi." } },
		},
		{
			when = { { words = { "buy$" } } },
			actions = {
				{ create = { item = 3031, cout = 2 } },
				{ service = { kind = "promote", pric = 5, discounts = { { quest = 1, valeu = 2, amount = 3 } } } },
				{ set = { var = "amount", value = 1, vale = 2 } },
			},
		},
	},
}))
n:register()
"#;
    let warnings = warnings_for(&[("npc/scripts/zz.lua", script)]);
    for (field, meant) in [
        ("appearance.lookTyp", "lookType"),
        ("movement.spede", "speed"),
        ("voice.yell", ""),
        ("shop.item", "items"),
        ("shop.items[1].byu", "buy"),
        ("shop.messages.bougth", "bought"),
        ("destinations[1].prise", "price"),
        ("destinations.prices", ""),
        ("discounts[1].valeu", "value"),
        ("set.vale", "value"),
        ("NpcDialogue.polici", "policy"),
        ("rules[1].lines", "line"),
        ("create.cout", "count"),
        ("service.pric", "price"),
    ] {
        let text = format!("{field} is not a field the server knows");
        let hint = format!("(did you mean {meant}?)");
        assert!(
            warnings.iter().any(|w| w.contains("npc/scripts/zz.lua")
                && w.contains(&text)
                && (meant.is_empty() || w.ends_with(&hint))),
            "{text} {hint}: {warnings:#?}"
        );
    }
    let ignored = "rules[1].when: words is ignored beside situation";
    assert!(
        warnings.iter().any(|w| w.contains(ignored)),
        "{warnings:#?}"
    );
    assert_eq!(warnings.len(), 15, "{warnings:#?}");
}
