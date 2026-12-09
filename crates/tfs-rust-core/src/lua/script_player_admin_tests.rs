//! The data lib's `Player.addLevel` / `addSkill` and the GM setters, run as
//! Lua against a lent world (they called missing methods before).

use std::path::Path;

use slotmap::Key;
use tfs_rust_common::Position;
use tfs_rust_lua::LuaRuntime;
use tfs_rust_lua::actions::load_data_lib;

use crate::creature::vocation::total_experience_for_level;
use crate::player::combat::SkillNr;
use crate::test_support::{insert_player, minimal_world, test_player};

const SCRIPT: &str = r#"
local p = Player(PLAYER_ID)
p:addLevel(2)
p:addSkill(SKILL_SWORD, 3)
p:addSkill(SKILL_MAGLEVEL, 2)
p:addSkill(SKILL_CLUB, -1)
p:setAccountType(ACCOUNT_TYPE_TUTOR)
Game.setStorageValue(1, p:getExperience())
Game.setStorageValue(2, p:getSkillLevel(SKILL_SWORD))
Game.setStorageValue(3, p:getBaseMagicLevel())
"#;

#[test]
fn gm_progress_helpers_change_the_player() {
    crate::lua::scope::register_lua_mutation_hooks();
    let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../data");
    let runtime = LuaRuntime::new().expect("runtime");
    load_data_lib(&runtime, &data).expect("data lib");
    runtime.register_data_lib_native().expect("native lib");

    let mut world = minimal_world();
    let mut admin = test_player("Admin", Position::new(50, 50, 7));
    admin.experience = total_experience_for_level(admin.level as u32);
    let cid = insert_player(&mut world, admin);
    let (level, sword, club, magic) = {
        let p = world.creatures.player(cid).expect("player");
        (
            p.level,
            SkillNr::Sword.level(&p.skills),
            SkillNr::Club.level(&p.skills),
            p.skills.maglevel,
        )
    };

    // The id as Lua sees it (`player:getId()`), not the raw slotmap key.
    let lua_id = tfs_rust_lua::lua_creature_id::to_lua(cid.data().as_ffi());
    let script = SCRIPT.replace("PLAYER_ID", &lua_id.to_string());
    tfs_rust_lua::with_lua_world(&mut world, true, true, || {
        runtime.exec_chunk("gm_progress", &script)
    })
    .expect("script runs");

    let p = world.creatures.player(cid).expect("player");
    assert_eq!(p.level, level + 2);
    assert_eq!(p.experience, total_experience_for_level((level + 2) as u32));
    assert_eq!(SkillNr::Sword.level(&p.skills), sword + 3);
    assert_eq!(SkillNr::Sword.tries(&p.skills), 0);
    assert_eq!(p.skills.maglevel, magic + 2);
    assert_eq!(SkillNr::Club.level(&p.skills), (club - 1).max(10));
    assert_eq!(p.account_type, 2);
    assert_eq!(
        world.get_global_storage(1),
        Some(i32::try_from(p.experience).expect("exp"))
    );
    assert_eq!(world.get_global_storage(2), Some(sword + 3));
    assert_eq!(world.get_global_storage(3), Some(magic + 2));
}
