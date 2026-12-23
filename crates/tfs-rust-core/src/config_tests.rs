use super::*;

fn config_from_lua(lua_source: &str) -> ConfigManager {
    let lua = Lua::new();
    lua.load(lua_source)
        .exec()
        .expect("config chunk should load");
    ConfigManager {
        lua,
        nothing: Vec::new(),
    }
}

#[test]
fn net_config_defaults_when_keys_missing() {
    let cfg = config_from_lua("");
    let net = NetConfig::from_config(&cfg).expect("defaults should be applied");

    assert_eq!(net.ip, "127.0.0.1");
    assert!(!net.bind_only_global_address);
    assert_eq!(net.login_port, 7171);
    assert_eq!(net.game_port, 7172);
}

#[test]
fn net_config_reads_all_keys() {
    let cfg = config_from_lua(
        r#"
            ip = "10.20.30.40"
            bindOnlyGlobalAddress = true
            loginProtocolPort = 9001
            gameProtocolPort = 9002
            "#,
    );
    let net = NetConfig::from_config(&cfg).expect("net config should parse");

    assert_eq!(net.ip, "10.20.30.40");
    assert!(net.bind_only_global_address);
    assert_eq!(net.login_port, 9001);
    assert_eq!(net.game_port, 9002);
}

#[test]
fn net_config_rejects_out_of_range_port_values() {
    let cfg_zero = config_from_lua("loginProtocolPort = 0");
    let err = NetConfig::from_config(&cfg_zero).expect_err("port 0 must fail");
    assert!(matches!(err, TfsRustError::Config(_)));

    let cfg_too_high = config_from_lua("gameProtocolPort = 70000");
    let err = NetConfig::from_config(&cfg_too_high).expect_err("port > 65535 must fail");
    assert!(matches!(err, TfsRustError::Config(_)));
}

#[test]
fn db_config_defaults_when_keys_missing() {
    let cfg = config_from_lua("");
    let db = DbConfig::from_config(&cfg).expect("defaults should be applied");

    assert_eq!(db.host, "127.0.0.1");
    assert_eq!(db.user, "forgottenserver");
    assert_eq!(db.pass, "");
    assert_eq!(db.database, "forgottenserver");
    assert_eq!(db.port, 3306);
}

#[test]
fn db_config_reads_all_keys() {
    let cfg = config_from_lua(
        r#"
            mysqlHost = "db.internal"
            mysqlUser = "otuser"
            mysqlPass = "secret"
            mysqlDatabase = "otdb"
            mysqlPort = 43306
            "#,
    );
    let db = DbConfig::from_config(&cfg).expect("db config should parse");

    assert_eq!(db.host, "db.internal");
    assert_eq!(db.user, "otuser");
    assert_eq!(db.pass, "secret");
    assert_eq!(db.database, "otdb");
    assert_eq!(db.port, 43306);
}

#[test]
fn db_config_rejects_out_of_range_port_values() {
    let cfg_zero = config_from_lua("mysqlPort = 0");
    let err = DbConfig::from_config(&cfg_zero).expect_err("port 0 must fail");
    assert!(matches!(err, TfsRustError::Config(_)));

    let cfg_too_high = config_from_lua("mysqlPort = 70000");
    let err = DbConfig::from_config(&cfg_too_high).expect_err("port > 65535 must fail");
    assert!(matches!(err, TfsRustError::Config(_)));
}

#[test]
fn mysql_pool_config_defaults_when_keys_missing() {
    let cfg = config_from_lua("");
    let p = MysqlPoolConfig::from_config(&cfg).expect("pool defaults");
    assert_eq!(p.min_connections, 1);
    assert_eq!(p.max_connections, 16);
    assert_eq!(p.save_connections, 2);
    assert_eq!(p.idle_timeout_secs, 300);
    assert_eq!(p.acquire_timeout_secs, 10);
}

#[test]
fn mysql_save_pool_is_small_and_never_closes_idle_connections() {
    let cfg = config_from_lua("mysqlSaveConnectionPoolSize = 3");
    let p = MysqlPoolConfig::from_config(&cfg).expect("pool");
    let save = p.to_save_pool_options().expect("own save pool");
    assert_eq!(save.max_connections, 3);
    assert_eq!(save.min_connections, 1);
    assert_eq!(save.idle_timeout, None);
}

#[test]
fn mysql_save_pool_size_zero_shares_the_main_pool() {
    let cfg = config_from_lua("mysqlSaveConnectionPoolSize = 0");
    let p = MysqlPoolConfig::from_config(&cfg).expect("pool");
    assert!(p.to_save_pool_options().is_none());
}

#[test]
fn mysql_save_pool_size_rejects_negative() {
    let cfg = config_from_lua("mysqlSaveConnectionPoolSize = -1");
    assert!(MysqlPoolConfig::from_config(&cfg).is_err());
}

#[test]
fn mysql_pool_config_reads_keys() {
    let cfg = config_from_lua(
        r"
            mysqlConnectionPoolSize = 3
            mysqlConnectionMaxPoolSize = 15
            mysqlConnectionTimeout = 120
            mysqlConnectionAcquireTimeout = 5
            ",
    );
    let p = MysqlPoolConfig::from_config(&cfg).expect("pool");
    assert_eq!(p.min_connections, 3);
    assert_eq!(p.max_connections, 15);
    assert_eq!(p.idle_timeout_secs, 120);
    assert_eq!(p.acquire_timeout_secs, 5);
}

#[test]
fn mysql_pool_config_rejects_min_greater_than_max() {
    let cfg = config_from_lua(
        r"
            mysqlConnectionPoolSize = 10
            mysqlConnectionMaxPoolSize = 2
            ",
    );
    let err = MysqlPoolConfig::from_config(&cfg).expect_err("min > max");
    assert!(matches!(err, TfsRustError::Config(_)));
}

#[test]
fn password_hash_config_defaults_when_keys_missing() {
    let cfg = config_from_lua("");
    let p = password_hash_config_from(&cfg).expect("defaults");
    assert!(p.legacy_sha1_enabled);
    assert_eq!(p.bcrypt_cost, 12);
    assert!(p.upgrade_sha1_on_login);
}

#[test]
fn password_hash_config_reads_keys() {
    let cfg = config_from_lua(
        r"
            legacySha1Enabled = false
            passwordHashCost = 10
            upgradeSha1OnLogin = false
            ",
    );
    let p = password_hash_config_from(&cfg).expect("password hash config");
    assert!(!p.legacy_sha1_enabled);
    assert_eq!(p.bcrypt_cost, 10);
    assert!(!p.upgrade_sha1_on_login);
}

#[test]
fn parse_upgrade_sha1_env_accepts_common_flags() {
    assert_eq!(parse_upgrade_sha1_env("0"), Some(false));
    assert_eq!(parse_upgrade_sha1_env("1"), Some(true));
    assert_eq!(parse_upgrade_sha1_env(" false "), Some(false));
    assert_eq!(parse_upgrade_sha1_env("True"), Some(true));
    assert_eq!(parse_upgrade_sha1_env("maybe"), None);
}

#[test]
fn password_hash_config_rejects_invalid_cost() {
    let cfg = config_from_lua("passwordHashCost = 3");
    let err = password_hash_config_from(&cfg).expect_err("cost too low");
    assert!(matches!(err, TfsRustError::Config(_)));
}

#[test]
fn rate_experience_defaults_to_one() {
    let cfg = config_from_lua("");
    assert_eq!(cfg.rate_experience().expect("rateExp default"), 1.0);
}

#[test]
fn rate_experience_reads_config_value() {
    let cfg = config_from_lua("rateExp = 3.5");
    assert_eq!(cfg.rate_experience().expect("rateExp"), 3.5);
}

#[test]
fn rate_skill_and_magic_defaults_and_values() {
    let cfg = config_from_lua("");
    assert_eq!(cfg.rate_skill().expect("rateSkill default"), 1.0);
    assert_eq!(cfg.rate_magic().expect("rateMagic default"), 1.0);

    let cfg = config_from_lua("rateSkill = 3\nrateMagic = 3");
    assert_eq!(cfg.rate_skill().expect("rateSkill"), 3.0);
    assert_eq!(cfg.rate_magic().expect("rateMagic"), 3.0);
}

fn check(source: &str) -> Result<()> {
    ConfigManager::from_source(source, "config.lua").map(drop)
}

#[test]
fn a_wrong_rate_stops_the_load_and_every_one_is_named() {
    for good in ["", "rateSkill = 0\nrateLoot = 1.5\nrateSpawn = 0.5"] {
        check(good).expect(good);
    }
    for (bad, key) in [
        ("rateSkill = -1", "rateSkill"),
        ("rateLoot = \"two\"", "rateLoot"),
        ("rateMagic = 0/0", "rateMagic"),
        ("rateExp = 1/0", "rateExp"),
        ("rateSpawn = 0", "rateSpawn"),
    ] {
        let err = check(bad).expect_err(bad);
        assert!(err.to_string().contains(key), "{bad}: {err}");
    }
    let all =
        "rateExp = \"5\"\nrateSkill = -1\nrateSpawn = 0\nexpStages = true\nexperienceStages = {}";
    let err = check(all).expect_err("all wrong").to_string();
    for key in ["rateExp", "rateSkill", "rateSpawn", "experienceStages"] {
        assert!(err.contains(key), "{key}: {err}");
    }
}

#[test]
fn a_wrong_experience_stage_stops_the_load() {
    let check_stages =
        |stages: &str| check(&format!("expStages = true\nexperienceStages = {stages}"));
    check_stages(
        "{ { minlevel = 1, maxlevel = 8, multiplier = 7 }, { minlevel = 9, multiplier = 0.5 } }",
    )
    .expect("good stages");
    check("expStages = false\nexperienceStages = { 7 }").expect("stages that are off");
    for (bad, says) in [
        ("nil", "no stage"),
        ("{}", "no stage"),
        ("{ first = { minlevel = 1, multiplier = 7 } }", "no stage"),
        ("{ 7 }", "stage 1"),
        ("{ { maxlevel = 8, multiplier = 7 } }", "minlevel"),
        (
            "{ { minlevel = 1, multiplier = 7 }, { minlevel = 9 } }",
            "stage 2",
        ),
        ("{ { minlevel = 1, multiplier = -1 } }", "multiplier"),
        ("{ { minlevel = 1, multiplier = 0/0 } }", "multiplier"),
        (
            "{ { minlevel = 9, maxlevel = 8, multiplier = 7 } }",
            "maxlevel",
        ),
    ] {
        let err = check_stages(bad).expect_err(bad).to_string();
        assert!(
            err.contains("experienceStages") && err.contains(says),
            "{bad}: {err}"
        );
    }
    let err = check("expStages = \"yes\"");
    assert!(
        err.expect_err("no boolean")
            .to_string()
            .contains("expStages")
    );
}

#[test]
fn pvp_config_defaults_and_reads_lock_times() {
    let cfg = config_from_lua("");
    let pvp = PvpConfig::from_config(&cfg).expect("pvp defaults");
    assert_eq!(pvp.pz_locked_ms, 60_000);
    assert_eq!(pvp.white_skull_time_secs, 15 * 60);
    assert_eq!(pvp.pz_locked_rounds(), 60);
    assert_eq!(pvp.white_skull_rounds(), 900);
    assert_eq!(pvp.unjust_day_secs, 86_400);
    assert_eq!(pvp.kills_day_red, 3);
    assert_eq!(pvp.kills_day_ban, 6);
    assert_eq!(pvp.red_skull_duration_secs, 30 * 24 * 60 * 60);

    let cfg = config_from_lua(
        r"
            pzLocked = 120000
            whiteSkullTime = 30 * 60
            killsDayBanishment = 7
            ",
    );
    let pvp = PvpConfig::from_config(&cfg).expect("pvp custom");
    assert_eq!(pvp.pz_locked_ms, 120_000);
    assert_eq!(pvp.white_skull_time_secs, 1800);
    assert_eq!(pvp.pz_locked_rounds(), 120);
    assert_eq!(pvp.white_skull_rounds(), 1800);
    assert_eq!(pvp.kills_day_ban, 7);
}

#[test]
fn experience_rate_for_level_uses_flat_rate_when_stages_disabled() {
    let cfg = config_from_lua(
        r"
            rateExp = 5.5
            expStages = false
            experienceStages = {
                { minlevel = 1, maxlevel = 10, multiplier = 100 },
            }
            ",
    );
    assert_eq!(cfg.experience_rate_for_level(1).expect("rate"), 5.5);
    assert_eq!(cfg.experience_rate_for_level(500).expect("rate"), 5.5);
}

#[test]
fn experience_rate_for_level_uses_stage_table_when_enabled() {
    let cfg = config_from_lua(
        r"
            rateExp = 5.5
            expStages = true
            experienceStages = {
                { minlevel = 1, maxlevel = 10, multiplier = 100 },
                { minlevel = 11, maxlevel = 20, multiplier = 20 },
                { minlevel = 21, multiplier = 12 },
            }
            ",
    );
    assert_eq!(cfg.experience_rate_for_level(1).expect("rate"), 100.0);
    assert_eq!(cfg.experience_rate_for_level(15).expect("rate"), 20.0);
    assert_eq!(cfg.experience_rate_for_level(200).expect("rate"), 12.0);
}

#[test]
fn protocol_version_defaults_when_key_missing() {
    let cfg = config_from_lua("");
    let v = protocol_version_from_config(&cfg).expect("default 1098");
    assert_eq!(v, ProtocolVersion::V1098);
}

#[test]
fn protocol_version_reads_772() {
    let cfg = config_from_lua("clientVersion = 772");
    let v = protocol_version_from_config(&cfg).expect("772");
    assert_eq!(v, ProtocolVersion::V772);
}

#[test]
fn protocol_version_rejects_unsupported() {
    let cfg = config_from_lua("clientVersion = 999");
    let err = protocol_version_from_config(&cfg).expect_err("unsupported");
    assert!(matches!(err, TfsRustError::Config(_)));
}

#[test]
fn mechanics_version_defaults_to_the_client() {
    let cfg = config_from_lua("clientVersion = 860");
    let v = mechanics_version_from_config(&cfg, ProtocolVersion::V860).expect("default");
    assert_eq!(v, ProtocolVersion::V860.into());
}

#[test]
fn mechanics_version_740_runs_on_the_772_client_only() {
    let cfg = config_from_lua("clientVersion = 772\nmechanicsVersion = 740");
    let client = protocol_version_from_config(&cfg).expect("client");
    let v = mechanics_version_from_config(&cfg, client).expect("740");
    assert_eq!(v, MechanicsVersion::V740);
    assert_eq!(client, ProtocolVersion::V772);
    let err = mechanics_version_from_config(&cfg, ProtocolVersion::V860).expect_err("wrong client");
    assert!(matches!(err, TfsRustError::Config(_)));
}

#[test]
fn map_name_defaults_to_forgotten() {
    let cfg = config_from_lua("");
    assert_eq!(cfg.map_name().expect("default"), "forgotten");
    assert_eq!(
        cfg.map_otbm_relative().expect("otbm"),
        "world/forgotten.otbm"
    );
    assert_eq!(
        cfg.map_houses_xml_relative().expect("houses"),
        "world/forgotten-houses.xml"
    );
}

#[test]
fn map_name_selects_otbm_and_houses_xml() {
    let cfg = config_from_lua(r#"mapName = "map""#);
    assert_eq!(cfg.map_name().expect("name"), "map");
    assert_eq!(cfg.map_otbm_relative().expect("otbm"), "world/map.otbm");
    assert_eq!(
        cfg.map_houses_xml_relative().expect("houses"),
        "world/map-houses.xml"
    );
    let cfg = config_from_lua(r#"mapName = "forgotten.otbm""#);
    assert_eq!(cfg.map_name().expect("strip"), "forgotten");
}

#[test]
fn persist_map_items_defaults_off() {
    let cfg = config_from_lua("");
    assert!(!cfg.persist_map_items().expect("default"));
    assert_eq!(
        cfg.live_map_relative().expect("path"),
        "world/forgotten-live.bin"
    );
    let on = config_from_lua("persistMapItems = true\nmapName = \"map\"");
    assert!(on.persist_map_items().expect("on"));
    assert_eq!(on.live_map_relative().expect("path"), "world/map-live.bin");
}

/// `map.dat` `RefreshedCylinders = 8` is the default; the key overrides it.
#[test]
fn refreshed_cylinders_defaults_to_the_772_map_dat_value() {
    assert_eq!(
        config_from_lua("").refreshed_cylinders().expect("default"),
        8
    );
    let two = config_from_lua("refreshedCylinders = 2");
    assert_eq!(two.refreshed_cylinders().expect("set"), 2);
    let off = config_from_lua("refreshedCylinders = -3");
    assert_eq!(off.refreshed_cylinders().expect("clamped"), 0);
}

/// The file keeps the name it had for a map picked by `mapName`.
#[test]
fn the_live_map_is_named_after_the_map_file() {
    for name in ["forgotten", "sub/mine"] {
        let by_name = live_map_relative_for_map_name(name);
        let file = otbm_relative_for_map_name(name);
        assert_eq!(live_map_relative_for_map_file(&file), by_name);
    }
    assert_eq!(
        live_map_relative_for_map_file("/maps/other.otbm"),
        "world/other-live.bin"
    );
}

#[test]
fn the_status_port_is_the_login_port_unless_set() {
    let port =
        |source: &str| NetConfig::from_config(&config_from_lua(source)).map(|n| n.status_port);
    assert_eq!(port("").expect("default"), Some(7171));
    assert_eq!(port("loginProtocolPort = 7000").expect("login"), Some(7000));
    assert_eq!(port("statusProtocolPort = 7300").expect("own"), Some(7300));
    assert_eq!(port("statusProtocolPort = 0").expect("off"), None);
    let err = port("statusProtocolPort = 7172").expect_err("game port");
    assert!(err.to_string().contains("gameProtocolPort"), "{err}");
}

#[test]
fn a_mysql_socket_is_used_only_when_named() {
    let socket = |source: &str| {
        DbConfig::from_config(&config_from_lua(source))
            .expect("db")
            .socket
    };
    assert_eq!(socket(""), None);
    assert_eq!(socket("mysqlSock = \"\""), None);
    assert_eq!(
        socket("mysqlSock = \"/run/a.sock\"").as_deref(),
        Some("/run/a.sock")
    );
}
