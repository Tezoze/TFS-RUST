use super::*;
use mlua::Function;

const FIRE: i32 = 1 << 3;
const PHYSICAL: i32 = 1;

fn runtime_with(src: &str) -> LuaRuntime {
    let runtime = LuaRuntime::new().expect("runtime");
    let data = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    crate::actions::load_data_lib(&runtime, &data).expect("data lib");
    {
        let _guard = runtime.enter_scripts_interface();
        runtime.exec_chunk("events_test", src).expect("exec");
    }
    runtime.sync_event_callbacks_from_lua().expect("sync");
    runtime.install_pending_creature_events().expect("install");
    runtime
}

fn global<T: mlua::FromLua>(runtime: &LuaRuntime, name: &str) -> T {
    runtime.lua.globals().get(name).expect("global")
}

#[test]
fn nothing_registered_answers_none() {
    let runtime = runtime_with("");
    for kind in CallbackKind::ALL {
        assert_eq!(
            runtime.call_callback(*kind, &[]).expect("call"),
            EventReply::None
        );
    }
    assert!(!runtime.has_creature_hook(CreatureHook::Advance));
}

/// The ids in `CallbackKind` are those of the Lua constants.
#[test]
fn callback_ids_match_the_script_constants() {
    let runtime = runtime_with("");
    for kind in CallbackKind::ALL {
        let name = format!("EVENT_CALLBACK_ON{kind:?}")
            .to_uppercase()
            .replace("ONPARTY", "ON");
        assert_eq!(global::<i32>(&runtime, &name), kind.id(), "{name}");
    }
}

#[test]
fn arguments_arrive_as_script_values() {
    let runtime = runtime_with(
        r"
        local ec = EventCallback
        ec.onMoveItem = function(...)
            ARGS = {...}
            return 9
        end
        ec:register()
        ",
    );
    let pos = tfs_rust_common::Position { x: 5, y: 6, z: 7 };
    let reply = runtime
        .call_callback(
            CallbackKind::MoveItem,
            &[
                EventArg::Creature(1),
                EventArg::int(3),
                EventArg::Position(pos),
                EventArg::Text("hi".into()),
                EventArg::Bytes(vec![0, 255]),
                EventArg::Bool(true),
                EventArg::Outfit(vec![("lookType", 128)]),
            ],
        )
        .expect("call");
    assert_eq!(reply, EventReply::Number(9.0));
    runtime
        .exec_chunk(
            "check",
            r#"
            assert(type(ARGS[1]) == "userdata")
            assert(ARGS[2] == 3)
            assert(ARGS[3].x == 5 and ARGS[3].z == 7)
            assert(ARGS[4] == "hi")
            assert(ARGS[5] == "\0\255")
            assert(ARGS[6] == true)
            assert(ARGS[7].lookType == 128)
            "#,
        )
        .expect("the arguments");
}

/// Each callback of an amount gets what the one before it decided on; one that returns nothing
/// changes nothing.
#[test]
fn amounts_go_from_callback_to_callback() {
    let runtime = runtime_with(
        r"
        local ec = EventCallback
        ec.onGainExperience = function(player, source, exp) return exp * 2 end
        ec:register()
        ec.onGainExperience = function(player, source, exp) SEEN = exp end
        ec:register()
        ",
    );
    let reply = runtime
        .call_callback(
            CallbackKind::GainExperience,
            &[
                EventArg::Creature(1),
                EventArg::Nil,
                EventArg::int(50),
                EventArg::int(50),
            ],
        )
        .expect("call");
    assert_eq!(reply.amount_or(50), 100);
    assert_eq!(global::<i64>(&runtime, "SEEN"), 100);
}

const TWO_ADVANCES: &str = r#"
    ORDER = ""
    for _, name in ipairs({"B", "A"}) do
        local e = CreatureEvent(name)
        function e.onAdvance(player, skill, old, new)
            ORDER = ORDER .. name .. new
        end
        e:register()
    end
    local e = CreatureEvent("Other")
    function e.onThink() ORDER = ORDER .. "think" end
    e:register()
"#;

#[test]
fn hooks_run_by_name_or_in_the_order_given() {
    let args = [
        EventArg::Creature(1),
        EventArg::int(8),
        EventArg::int(1),
        EventArg::int(2),
    ];
    let runtime = runtime_with(TWO_ADVANCES);
    runtime
        .call_creature_hook(CreatureHook::Advance, None, &args)
        .expect("all");
    assert_eq!(global::<String>(&runtime, "ORDER"), "A2B2");

    let runtime = runtime_with(TWO_ADVANCES);
    let names = ["B", "Other", "gone", "A"].map(String::from);
    runtime
        .call_creature_hook(CreatureHook::Advance, Some(&names), &args)
        .expect("named");
    assert_eq!(global::<String>(&runtime, "ORDER"), "B2A2");
    assert!(runtime.has_creature_hook(CreatureHook::Think));
    assert!(!runtime.has_creature_hook(CreatureHook::TextEdit));
}

#[test]
fn a_failing_hook_does_not_stop_the_next_but_false_does() {
    let runtime = runtime_with(
        r#"
        RAN = ""
        local function add(name, f)
            local e = CreatureEvent(name)
            e.onPrepareDeath = function() RAN = RAN .. name return f() end
            e:register()
        end
        add("a", function() error("boom") end)
        add("b", function() return false end)
        add("c", function() end)
        "#,
    );
    let names = ["a", "b", "c"].map(String::from);
    let reply = runtime
        .call_creature_hook(
            CreatureHook::PrepareDeath,
            Some(&names),
            &[EventArg::Creature(1)],
        )
        .expect("call");
    assert!(reply.refuses());
    assert_eq!(global::<String>(&runtime, "RAN"), "ab");
}

fn health_change(body: &str) -> ScriptDamage {
    let runtime = runtime_with(&format!(
        r#"
        local e = CreatureEvent("hc")
        function e.onHealthChange(creature, attacker, primaryDamage, primaryType, secondaryDamage, secondaryType, origin)
            {body}
        end
        e:register()
        "#
    ));
    let before = ScriptDamage {
        primary: (PHYSICAL, -40),
        secondary: (0, 0),
    };
    runtime
        .call_health_change(&["hc".into()], 1, None, before, 1)
        .expect("call")
}

#[test]
fn health_change_takes_the_returned_damage() {
    let damage = |body: &str| health_change(body).primary;
    assert_eq!(damage("return"), (PHYSICAL, -40));
    assert_eq!(
        damage("return primaryDamage * 2, primaryType"),
        (PHYSICAL, -80)
    );
    assert_eq!(damage("return 15"), (PHYSICAL, -15), "a sign is not needed");
    assert_eq!(damage(&format!("return 15, {FIRE}")), (FIRE, -15));
    assert_eq!(damage("return -15, COMBAT_HEALING"), (COMBAT_HEALING, 15));
    assert_eq!(damage("return 0/0"), (PHYSICAL, -40));
    assert_eq!(damage("error('boom')"), (PHYSICAL, -40));
    let both = health_change(&format!("return 1, {PHYSICAL}, 2, {FIRE}"));
    assert_eq!(both.secondary, (FIRE, -2));
}

/// A script that asks for its own function again must not find the registry borrowed.
#[test]
fn hooks_may_call_hooks() {
    let runtime = std::rc::Rc::new(runtime_with(TWO_ADVANCES));
    let inner = std::rc::Rc::clone(&runtime);
    let nested: Function = runtime
        .lua
        .create_function(move |_, ()| {
            inner.install_pending_creature_events().expect("reinstall");
            Ok(())
        })
        .expect("function");
    runtime.lua.globals().set("nested", nested).expect("set");
    runtime
        .exec_chunk(
            "nested",
            r#"
            local e = CreatureEvent("N")
            function e.onKill() nested() end
            e:register()
            "#,
        )
        .expect("exec");
    runtime.install_pending_creature_events().expect("install");
    runtime
        .fire_registered_creature_events(
            crate::CreatureEventKind::Kill,
            1,
            Some(2),
            &["N".into()],
            None,
        )
        .expect("fire");
}

#[test]
fn a_refusal_is_not_undone_by_the_next_script() {
    let runtime = runtime_with(
        r"
        local ec = EventCallback
        ec.onMoveItem = function() return 13 end
        ec:register()
        ec.onMoveItem = function() ASKED = true return RETURNVALUE_NOERROR end
        ec:register()
        ec.onLook = function() return false end
        ec:register()
        ",
    );
    let reply = runtime.call_callback(CallbackKind::MoveItem, &[]);
    assert_eq!(reply.expect("call"), EventReply::Number(13.0));
    assert_eq!(global::<Option<bool>>(&runtime, "ASKED"), None);
    let args = [
        EventArg::Nil,
        EventArg::Nil,
        EventArg::Nil,
        EventArg::Nil,
        EventArg::Text("You see.".into()),
    ];
    let reply = runtime.call_callback(CallbackKind::Look, &args);
    assert_eq!(reply.expect("call"), EventReply::Bool(false));
}

#[test]
fn a_failing_script_does_not_silence_the_others() {
    let runtime = runtime_with(
        r"
        local ec = EventCallback
        ec.onGainExperience = function(player, source, exp) return exp * 2 end
        ec:register()
        ec.onGainExperience = function() error('oops') end
        ec:register()
        ec.onGainExperience = function(player, source, exp) return exp + 1 end
        ec:register()
        ",
    );
    let args = [
        EventArg::Nil,
        EventArg::Nil,
        EventArg::int(10),
        EventArg::int(10),
    ];
    let reply = runtime.call_callback(CallbackKind::GainExperience, &args);
    assert_eq!(reply.expect("call"), EventReply::Number(21.0));
}

#[test]
fn a_failing_script_refuses_nothing() {
    let runtime = runtime_with(
        "local ec = EventCallback ec.onTurn = function() error('oops') end ec:register()",
    );
    let reply = runtime.call_callback(CallbackKind::Turn, &[]);
    assert_eq!(reply.expect("call"), EventReply::None);
}
