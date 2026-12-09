//! The `e` object a generated rule receives: one method per `moveuse.dat` condition and
//! action. Object arguments are the `ItemRules.OBJ1` / `OBJ2` / `USER` / `TEMP` numbers.
//!
//! A condition answers a boolean. An action returns nothing: like `ExecuteAction`, which
//! catches every `RESULT` and logs it (`moveuse.cc:1489-1491`), a failed action is logged
//! and the rule goes on with its next action.

use mlua::{UserData, UserDataMethods, Value};

use super::types::{
    MoveUseAction, MoveUseCompare, MoveUseCondition, MoveUseKind, MoveUseObject, MoveUseObjects,
    MoveUseRef,
};
use crate::context::{CreatureRef, ItemRef};
use crate::world_scope::with_script_host;

/// The objects of one running event.
#[derive(Debug)]
pub struct ItemRuleEvent {
    pub(crate) kind: MoveUseKind,
    pub(crate) objects: MoveUseObjects,
}

impl ItemRuleEvent {
    #[must_use]
    pub fn new(kind: MoveUseKind, objects: MoveUseObjects) -> Self {
        Self { kind, objects }
    }

    fn check(&mut self, condition: MoveUseCondition) -> bool {
        let kind = self.kind;
        let objects = &mut self.objects;
        match with_script_host(|host| host.moveuse_condition(kind, objects, &condition)) {
            Ok(b) => b,
            Err(e) => {
                tracing::warn!(?condition, "moveuse condition failed: {e}");
                false
            }
        }
    }

    fn run(&mut self, action: MoveUseAction) {
        let kind = self.kind;
        let objects = &mut self.objects;
        if let Err(e) = with_script_host(|host| host.moveuse_action(kind, objects, &action)) {
            tracing::warn!(?action, "moveuse action failed: {e}");
        }
    }
}

fn obj(n: i64) -> mlua::Result<MoveUseRef> {
    MoveUseRef::from_number(n)
        .ok_or_else(|| mlua::Error::runtime(format!("moveuse: unknown object number {n}")))
}

fn op(s: &str) -> mlua::Result<MoveUseCompare> {
    MoveUseCompare::parse(s)
        .ok_or_else(|| mlua::Error::runtime(format!("moveuse: unknown operator {s:?}")))
}

impl UserData for ItemRuleEvent {
    fn register(registry: &mut mlua::UserDataRegistry<Self>) {
        crate::class_registry::register_with_recording(registry, "ItemRuleEvent");
    }

    fn add_methods<M: UserDataMethods<Self>>(methods: &mut M) {
        // ---- objects -------------------------------------------------------------
        // `e:object(OBJ1)`: the `Item`, `Player`/`Creature` behind an object number, or nil.
        methods.add_method("object", |lua, this, n: i64| {
            Ok(match this.objects.get(obj(n)?) {
                MoveUseObject::None => Value::Nil,
                MoveUseObject::Item(id) => Value::UserData(lua.create_userdata(ItemRef(id))?),
                MoveUseObject::Creature(id) => {
                    Value::UserData(lua.create_userdata(CreatureRef(id))?)
                }
            })
        });

        // ---- conditions (`CheckCondition`, `moveuse.cc:86-360`) ------------------
        methods.add_method_mut(
            "isPosition",
            |_, this, (o, x, y, z): (i64, u16, u16, u8)| {
                Ok(this.check(MoveUseCondition::IsPosition {
                    obj: obj(o)?,
                    pos: (x, y, z),
                }))
            },
        );
        methods.add_method_mut("isType", |_, this, (o, t): (i64, u16)| {
            Ok(this.check(MoveUseCondition::IsType {
                obj: obj(o)?,
                type_id: t,
            }))
        });
        methods.add_method_mut("isCreature", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::IsCreature { obj: obj(o)? }))
        });
        methods.add_method_mut("isPlayer", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::IsPlayer { obj: obj(o)? }))
        });
        methods.add_method_mut("hasFlag", |_, this, (o, flag): (i64, String)| {
            Ok(this.check(MoveUseCondition::HasFlag { obj: obj(o)?, flag }))
        });
        methods.add_method_mut(
            "hasInstanceAttribute",
            |_, this, (o, attribute, cmp, value): (i64, String, String, i32)| {
                Ok(this.check(MoveUseCondition::HasInstanceAttribute {
                    obj: obj(o)?,
                    attribute,
                    op: op(&cmp)?,
                    value,
                }))
            },
        );
        methods.add_method_mut("isPeaceful", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::IsPeaceful { obj: obj(o)? }))
        });
        methods.add_method_mut("mayLogout", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::MayLogout { obj: obj(o)? }))
        });
        methods.add_method_mut("hasProfession", |_, this, (o, profession): (i64, i32)| {
            Ok(this.check(MoveUseCondition::HasProfession {
                obj: obj(o)?,
                profession,
            }))
        });
        methods.add_method_mut(
            "hasLevel",
            |_, this, (o, cmp, value): (i64, String, i32)| {
                Ok(this.check(MoveUseCondition::HasLevel {
                    obj: obj(o)?,
                    op: op(&cmp)?,
                    value,
                }))
            },
        );
        methods.add_method_mut("hasRight", |_, this, (o, right): (i64, String)| {
            Ok(this.check(MoveUseCondition::HasRight {
                obj: obj(o)?,
                right,
            }))
        });
        methods.add_method_mut(
            "hasQuestValue",
            |_, this, (o, quest, cmp, value): (i64, u32, String, i32)| {
                Ok(this.check(MoveUseCondition::HasQuestValue {
                    obj: obj(o)?,
                    quest,
                    op: op(&cmp)?,
                    value,
                }))
            },
        );
        methods.add_method_mut(
            "testSkill",
            |_, this, (o, skill, difficulty, probability): (i64, String, i32, i32)| {
                Ok(this.check(MoveUseCondition::TestSkill {
                    obj: obj(o)?,
                    skill,
                    difficulty,
                    probability,
                }))
            },
        );
        methods.add_method_mut(
            "countObjects",
            |_, this, (o, cmp, value): (i64, String, i32)| {
                Ok(this.check(MoveUseCondition::CountObjects {
                    obj: obj(o)?,
                    op: op(&cmp)?,
                    value,
                }))
            },
        );
        methods.add_method_mut(
            "countObjectsOnMap",
            |_, this, (x, y, z, cmp, value): (u16, u16, u8, String, i32)| {
                Ok(this.check(MoveUseCondition::CountObjectsOnMap {
                    pos: (x, y, z),
                    op: op(&cmp)?,
                    value,
                }))
            },
        );
        methods.add_method_mut(
            "isObjectThere",
            |_, this, (x, y, z, t): (u16, u16, u8, u16)| {
                Ok(this.check(MoveUseCondition::IsObjectThere {
                    pos: (x, y, z),
                    type_id: t,
                }))
            },
        );
        methods.add_method_mut("isCreatureThere", |_, this, (x, y, z): (u16, u16, u8)| {
            Ok(this.check(MoveUseCondition::IsCreatureThere { pos: (x, y, z) }))
        });
        methods.add_method_mut("isPlayerThere", |_, this, (x, y, z): (u16, u16, u8)| {
            Ok(this.check(MoveUseCondition::IsPlayerThere { pos: (x, y, z) }))
        });
        methods.add_method_mut(
            "isObjectInInventory",
            |_, this, (o, t, count): (i64, u16, i32)| {
                Ok(this.check(MoveUseCondition::IsObjectInInventory {
                    obj: obj(o)?,
                    type_id: t,
                    count,
                }))
            },
        );
        methods.add_method_mut("isProtectionZone", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::IsProtectionZone { obj: obj(o)? }))
        });
        methods.add_method_mut("isHouse", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::IsHouse { obj: obj(o)? }))
        });
        methods.add_method_mut("isHouseOwner", |_, this, (o, c): (i64, i64)| {
            Ok(this.check(MoveUseCondition::IsHouseOwner {
                obj: obj(o)?,
                creature: obj(c)?,
            }))
        });
        methods.add_method_mut("isDressed", |_, this, o: i64| {
            Ok(this.check(MoveUseCondition::IsDressed { obj: obj(o)? }))
        });
        methods.add_method_mut("random", |_, this, percent: i32| {
            Ok(this.check(MoveUseCondition::Random { percent }))
        });

        // ---- actions (`ExecuteAction`, `moveuse.cc:946-1493`) --------------------
        methods.add_method_mut(
            "createOnMap",
            |_, this, (x, y, z, t, value): (u16, u16, u8, u16, Option<i32>)| {
                this.run(MoveUseAction::CreateOnMap {
                    pos: (x, y, z),
                    type_id: t,
                    value: value.unwrap_or(0),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "create",
            |_, this, (o, t, value): (i64, u16, Option<i32>)| {
                this.run(MoveUseAction::Create {
                    obj: obj(o)?,
                    type_id: t,
                    value: value.unwrap_or(0),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "monsterOnMap",
            |_, this, (x, y, z, monster): (u16, u16, u8, String)| {
                this.run(MoveUseAction::MonsterOnMap {
                    pos: (x, y, z),
                    monster,
                });
                Ok(())
            },
        );
        methods.add_method_mut("monster", |_, this, (o, monster): (i64, String)| {
            this.run(MoveUseAction::Monster {
                obj: obj(o)?,
                monster,
            });
            Ok(())
        });
        methods.add_method_mut(
            "effectOnMap",
            |_, this, (x, y, z, effect): (u16, u16, u8, u8)| {
                this.run(MoveUseAction::EffectOnMap {
                    pos: (x, y, z),
                    effect,
                });
                Ok(())
            },
        );
        methods.add_method_mut("effect", |_, this, (o, effect): (i64, u8)| {
            this.run(MoveUseAction::Effect {
                obj: obj(o)?,
                effect,
            });
            Ok(())
        });
        methods.add_method_mut(
            "textOnMap",
            |_, this, (x, y, z, text, radius): (u16, u16, u8, String, i32)| {
                this.run(MoveUseAction::TextOnMap {
                    pos: (x, y, z),
                    text,
                    radius,
                });
                Ok(())
            },
        );
        methods.add_method_mut("text", |_, this, (o, text, radius): (i64, String, i32)| {
            this.run(MoveUseAction::Text {
                obj: obj(o)?,
                text,
                radius,
            });
            Ok(())
        });
        methods.add_method_mut(
            "changeOnMap",
            |_, this, (x, y, z, old, new, value): (u16, u16, u8, u16, u16, Option<i32>)| {
                this.run(MoveUseAction::ChangeOnMap {
                    pos: (x, y, z),
                    old_type: old,
                    new_type: new,
                    value: value.unwrap_or(0),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "change",
            |_, this, (o, new, value): (i64, u16, Option<i32>)| {
                this.run(MoveUseAction::Change {
                    obj: obj(o)?,
                    new_type: new,
                    value: value.unwrap_or(0),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "changeRel",
            |_, this, (o, dx, dy, dz, old, new, value): (i64, i32, i32, i32, u16, u16, Option<i32>)| {
                this.run(MoveUseAction::ChangeRel {
                    obj: obj(o)?,
                    rel: (dx, dy, dz),
                    old_type: old,
                    new_type: new,
                    value: value.unwrap_or(0),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "setAttribute",
            |_, this, (o, attribute, value): (i64, String, i32)| {
                this.run(MoveUseAction::SetAttribute {
                    obj: obj(o)?,
                    attribute,
                    value,
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "changeAttribute",
            |_, this, (o, attribute, amount): (i64, String, i32)| {
                this.run(MoveUseAction::ChangeAttribute {
                    obj: obj(o)?,
                    attribute,
                    amount,
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "setQuestValue",
            |_, this, (o, quest, value): (i64, u32, i32)| {
                this.run(MoveUseAction::SetQuestValue {
                    obj: obj(o)?,
                    quest,
                    value,
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "damage",
            |_, this, (attacker, victim, damage_type, amount): (i64, i64, i32, i32)| {
                this.run(MoveUseAction::Damage {
                    attacker: obj(attacker)?,
                    victim: obj(victim)?,
                    damage_type,
                    amount,
                });
                Ok(())
            },
        );
        methods.add_method_mut("setStart", |_, this, (o, x, y, z): (i64, u16, u16, u8)| {
            this.run(MoveUseAction::SetStart {
                obj: obj(o)?,
                pos: (x, y, z),
            });
            Ok(())
        });
        methods.add_method_mut(
            "writeName",
            |_, this, (w, format, t): (i64, String, i64)| {
                this.run(MoveUseAction::WriteName {
                    writer: obj(w)?,
                    format,
                    target: obj(t)?,
                });
                Ok(())
            },
        );
        methods.add_method_mut("writeText", |_, this, (text, o): (String, i64)| {
            this.run(MoveUseAction::WriteText { text, obj: obj(o)? });
            Ok(())
        });
        methods.add_method_mut("logout", |_, this, o: i64| {
            this.run(MoveUseAction::Logout { obj: obj(o)? });
            Ok(())
        });
        methods.add_method_mut(
            "moveAllOnMap",
            |_, this, (x, y, z, tx, ty, tz): (u16, u16, u8, u16, u16, u8)| {
                this.run(MoveUseAction::MoveAllOnMap {
                    from: (x, y, z),
                    to: (tx, ty, tz),
                });
                Ok(())
            },
        );
        methods.add_method_mut("moveAll", |_, this, (o, x, y, z): (i64, u16, u16, u8)| {
            this.run(MoveUseAction::MoveAll {
                obj: obj(o)?,
                to: (x, y, z),
            });
            Ok(())
        });
        methods.add_method_mut(
            "moveAllRel",
            |_, this, (o, dx, dy, dz): (i64, i32, i32, i32)| {
                this.run(MoveUseAction::MoveAllRel {
                    obj: obj(o)?,
                    rel: (dx, dy, dz),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "moveTopOnMap",
            |_, this, (x, y, z, t, tx, ty, tz): (u16, u16, u8, u16, u16, u16, u8)| {
                this.run(MoveUseAction::MoveTopOnMap {
                    pos: (x, y, z),
                    type_id: t,
                    to: (tx, ty, tz),
                });
                Ok(())
            },
        );
        methods.add_method_mut("moveTop", |_, this, (o, x, y, z): (i64, u16, u16, u8)| {
            this.run(MoveUseAction::MoveTop {
                obj: obj(o)?,
                to: (x, y, z),
            });
            Ok(())
        });
        methods.add_method_mut(
            "moveTopRel",
            |_, this, (o, dx, dy, dz): (i64, i32, i32, i32)| {
                this.run(MoveUseAction::MoveTopRel {
                    obj: obj(o)?,
                    rel: (dx, dy, dz),
                });
                Ok(())
            },
        );
        methods.add_method_mut("move", |_, this, (o, x, y, z): (i64, u16, u16, u8)| {
            this.run(MoveUseAction::Move {
                obj: obj(o)?,
                to: (x, y, z),
            });
            Ok(())
        });
        methods.add_method_mut(
            "moveRel",
            |_, this, (o, r, dx, dy, dz): (i64, i64, i32, i32, i32)| {
                this.run(MoveUseAction::MoveRel {
                    obj: obj(o)?,
                    reference: obj(r)?,
                    rel: (dx, dy, dz),
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "retrieve",
            |_, this, (o, fx, fy, fz, tx, ty, tz): (i64, i32, i32, i32, i32, i32, i32)| {
                this.run(MoveUseAction::Retrieve {
                    obj: obj(o)?,
                    from_rel: (fx, fy, fz),
                    to_rel: (tx, ty, tz),
                });
                Ok(())
            },
        );
        methods.add_method_mut("deleteAllOnMap", |_, this, (x, y, z): (u16, u16, u8)| {
            this.run(MoveUseAction::DeleteAllOnMap { pos: (x, y, z) });
            Ok(())
        });
        methods.add_method_mut(
            "deleteTopOnMap",
            |_, this, (x, y, z, t): (u16, u16, u8, u16)| {
                this.run(MoveUseAction::DeleteTopOnMap {
                    pos: (x, y, z),
                    type_id: t,
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "deleteOnMap",
            |_, this, (x, y, z, t): (u16, u16, u8, u16)| {
                this.run(MoveUseAction::DeleteOnMap {
                    pos: (x, y, z),
                    type_id: t,
                });
                Ok(())
            },
        );
        methods.add_method_mut("delete", |_, this, o: i64| {
            this.run(MoveUseAction::Delete { obj: obj(o)? });
            Ok(())
        });
        methods.add_method_mut(
            "deleteInInventory",
            |_, this, (o, t, value): (i64, u16, Option<i32>)| {
                this.run(MoveUseAction::DeleteInInventory {
                    obj: obj(o)?,
                    type_id: t,
                    value: value.unwrap_or(0),
                });
                Ok(())
            },
        );
        methods.add_method_mut("description", |_, this, (o, c): (i64, i64)| {
            this.run(MoveUseAction::Description {
                obj: obj(o)?,
                creature: obj(c)?,
            });
            Ok(())
        });
        methods.add_method_mut(
            "loadDepot",
            |_, this, (x, y, z, t, c, depot): (u16, u16, u8, u16, i64, i32)| {
                this.run(MoveUseAction::LoadDepot {
                    pos: (x, y, z),
                    type_id: t,
                    creature: obj(c)?,
                    depot,
                });
                Ok(())
            },
        );
        methods.add_method_mut(
            "saveDepot",
            |_, this, (x, y, z, t, c, depot): (u16, u16, u8, u16, i64, i32)| {
                this.run(MoveUseAction::SaveDepot {
                    pos: (x, y, z),
                    type_id: t,
                    creature: obj(c)?,
                    depot,
                });
                Ok(())
            },
        );
        methods.add_method_mut("sendMail", |_, this, o: i64| {
            this.run(MoveUseAction::SendMail { obj: obj(o)? });
            Ok(())
        });
    }
}
