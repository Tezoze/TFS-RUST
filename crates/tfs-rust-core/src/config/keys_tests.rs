use super::*;

const TEMPLATE: &str = include_str!("../../../../config.lua.dist");

fn refused(source: &str) -> String {
    match ConfigManager::from_source(source, "config.lua") {
        Ok(_) => panic!("accepted: {source}"),
        Err(e) => e.to_string(),
    }
}

fn notes(source: &str) -> KeyNotes {
    ConfigManager::from_source(source, "config.lua")
        .expect(source)
        .key_notes()
        .expect("notes")
}

#[test]
fn a_wrong_value_stops_the_load_and_the_message_names_the_key() {
    for (source, says) in [
        ("worldType = \"pvvp\"", "no-pvp"),
        ("worldType = 1", "text in quotes"),
        ("worldType = optional", "nil"),
        ("worldType = \"no-pvp\"\nworldType = optional", "nil"),
        (
            "serverSaveShutdown = false\nserverSaveShutdown = False",
            "nil",
        ),
        ("mysqlPass = 0012", "text in quotes"),
        ("clientVersion = 861", "860"),
        ("protectionLevel = -1", "0 or more"),
        ("protectionLevel = \"8\"", "whole number"),
        ("pzLocked = 1.5", "1.5"),
        ("whiteSkullTime = 0/0", "whole number"),
        ("unjustDaySeconds = 1e30", "from 0 to"),
        ("killsDayRedSkull = 0", "1 or more"),
        ("banDaysLength = true", "true or false"),
        ("serverSaveTime = \"430\"", "04:30"),
        ("serverSaveTime = 4.30", "text in quotes"),
        ("serverSaveClose = \"true\"", "without quotes"),
        ("serverSaveShutdown = 0", "true or false"),
        ("serverSaveShutdown = False", "written small"),
        ("houseRentPeriod = \"weekly\"", "monthly"),
        ("learnSpells = 1", "true or false"),
        ("motd = {}", "text in quotes"),
        ("maxPlayers = function() end", "function"),
        ("experienceStages = 5", "table"),
        ("rateSpawn = 0", "above 0"),
    ] {
        let err = refused(source);
        let key = source.split(' ').next().unwrap_or_default();
        assert!(err.contains(&format!("`{key}`")), "{source}: {err}");
        assert!(err.contains("config.lua"), "{source}: {err}");
        assert!(err.contains(says), "{source}: {err}");
    }
}

#[test]
fn every_key_refuses_a_wrong_type() {
    for (key, _) in KNOWN {
        for value in ["function() end", "nil"] {
            let err = refused(&format!("{key} = {value}"));
            assert!(err.contains(&format!("`{key}`")), "{err}");
        }
    }
}

#[test]
fn all_mistakes_are_told_at_once_and_no_password() {
    let err = refused("worldType = \"x\"\nserverSaveTime = \"y\"\nrateExp = -1");
    for key in ["worldType", "serverSaveTime", "rateExp"] {
        assert!(err.contains(key), "{key}: {err}");
    }
    let err = refused("mysqlPass = { \"hunter2\" }");
    assert!(!err.contains("hunter2"), "{err}");
}

#[test]
fn good_values_pass() {
    ConfigManager::from_source(
        "worldType = \"Hardcore-PvP\"\nserverSaveTime = \"4:30\"\nmysqlPass = \"0012\"\n\
         whiteSkullTime = 15 * 60\nhouseRentPeriod = \"never\"\nmotd = nil\nmotd = \"hi\"",
        "config.lua",
    )
    .expect("good values");
}

#[test]
fn near_misses_and_dead_keys_are_warned_about() {
    for (key, meant) in [
        ("worldtype", "worldType"),
        ("WorldType", "worldType"),
        ("wordType", "worldType"),
        ("IP", "ip"),
        ("rateSkil", "rateSkill"),
        ("rateSpwan", "rateSpawn"),
        ("protectionLvel", "protectionLevel"),
        ("severSaveTime", "serverSaveTime"),
        ("depotfreelimits", "depotFreeLimit"),
    ] {
        let got = notes(&format!("{key} = 1"));
        assert_eq!(got.warnings.len(), 1, "{key}: {got:?}");
        assert!(
            got.warnings[0].contains(&format!("mean `{meant}`?")),
            "{key}: {got:?}"
        );
    }
    for (key, _) in DEAD {
        let got = notes(&format!("{key} = 1"));
        assert_eq!(got.warnings.len(), 1, "{key}: {got:?}");
        assert!(got.warnings[0].contains("does nothing"), "{key}: {got:?}");
        assert!(!is_known(key), "{key}");
    }
    // A misspelled key at nil is gone from the globals.
    let got = notes("serverSaveShutdwn = False\nmine = nil");
    assert_eq!(got.warnings.len(), 1, "{got:?}");
    assert!(got.warnings[0].contains("mean `serverSaveShutdown`?"));
    assert_eq!(got.others, [""; 0]);
}

#[test]
fn other_keys_are_no_mistake() {
    let own = [
        "days",
        "id",
        "map",
        "myEvent",
        "port",
        "rateGold",
        "rateSpell",
        "url",
    ];
    let source: String = own.iter().map(|key| format!("{key} = 1\n")).collect();
    let got = notes(&format!(
        "{source}\nfunction minutes(n) return n * 60 end\nlocal worldtype = 1\nprint = print"
    ));
    assert_eq!(got.warnings, [""; 0]);
    assert_eq!(got.others, own);
}

#[test]
fn known_keys_are_never_near_misses() {
    let all: String = KNOWN
        .iter()
        .filter(|(_, kind)| matches!(kind, Kind::Flag))
        .map(|(key, _)| format!("{key} = false\n"))
        .collect();
    assert_eq!(notes(&all), KeyNotes::default());
}

/// `mechanicsVersion` is the one key the template shows switched off.
#[test]
fn the_template_has_exactly_the_known_keys_with_good_values() {
    let whole = TEMPLATE.replace("-- mechanicsVersion = ", "mechanicsVersion = ");
    assert_ne!(whole, TEMPLATE);
    let config = ConfigManager::from_source(&whole, "config.lua.dist").expect("template");
    assert_eq!(config.key_notes().expect("notes"), KeyNotes::default());
    let globals = config.lua.globals();
    let missing: Vec<&str> = KNOWN
        .iter()
        .map(|(key, _)| *key)
        .filter(|key| !globals.contains_key(*key).expect("get"))
        .collect();
    assert_eq!(missing, [""; 0]);
}

/// Functions of the file read keys set above them, also after the file is done.
#[test]
fn a_function_of_the_file_sees_its_keys() {
    let config = ConfigManager::from_source(
        "minute = 60\nfunction minutes(n) return n * minute end\npzLocked = minutes(2)\nminute = 1",
        "config.lua",
    )
    .expect("config");
    assert_eq!(config.get_i64("pzLocked").expect("pzLocked"), 120);
    let later: i64 = config.lua.load("return minutes(2)").eval().expect("later");
    assert_eq!(later, 2);
}
