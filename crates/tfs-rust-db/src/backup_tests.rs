use super::*;

fn at(text: &str) -> NaiveDateTime {
    NaiveDateTime::parse_from_str(text, "%Y-%m-%d %H:%M").expect("time")
}

fn target(database: &str) -> BackupTarget {
    BackupTarget::from(&DbConnectParts {
        host: "db.example",
        port: 3307,
        user: "tibia",
        password: "p@ss:w/rd#1%?",
        database,
        socket: None,
    })
}

/// An empty folder of its own for each test, gone afterwards.
struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tfs-backup-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("folder");
        Self(path)
    }

    fn backup(&self, programs: &[&str]) -> Backup {
        let settings = BackupSettings {
            folder: self.0.join("backups"),
            keep_recent: 2,
            keep_days: 3,
        };
        Backup {
            programs: programs.iter().map(OsString::from).collect(),
            ..Backup::new(target("tibia"), settings)
        }
    }

    /// The files in the backup folder, in order.
    fn names(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.0.join("backups")) else {
            return Vec::new();
        };
        let mut names: Vec<_> = entries
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    fn packed(&self, name: &str, text: &str) -> PathBuf {
        let path = self.0.join(name);
        let mut file = GzEncoder::new(File::create(&path).expect("file"), Compression::fast());
        file.write_all(text.as_bytes()).expect("write");
        file.finish().expect("finish");
        path
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn a_url_is_read_as_the_server_reads_it() {
    let url = "mysql://ti%40bia:p%40ss%3Aw%2Frd%231%25%3F@db.example:3307/world%20one";
    let read = BackupTarget::from_url(url).expect("url");
    assert_eq!(read.user, "ti@bia");
    assert_eq!(read.password, "p@ss:w/rd#1%?");
    assert_eq!((read.host.as_str(), read.port), ("db.example", 3307));
    assert_eq!(read.database(), "world one");
    assert_eq!(read.socket, None);

    let by_socket = "mysql://tibia@localhost/tibia?socket=/run/my.sock";
    let read = BackupTarget::from_url(by_socket).expect("url");
    assert_eq!(read.password, "");
    assert_eq!(read.socket, Some(PathBuf::from("/run/my.sock")));

    // A certificate the owner wants checked is checked here too.
    let args = |url| BackupTarget::from_url(url).expect("url").tls.join(" ");
    let plain = args("mysql://tibia@localhost/tibia");
    assert!(plain.contains("--loose-skip-ssl-verify-server-cert"));
    let strict = args("mysql://tibia@db/tibia?ssl-mode=VERIFY_CA&ssl-ca=%2Fetc%2Fca.pem");
    assert!(!strict.contains("skip"), "{strict}");
    assert!(strict.contains("--loose-ssl-mode=VERIFY_CA --ssl-ca=/etc/ca.pem"));

    let nameless = BackupTarget::from_url("mysql://tibia@localhost");
    let message = nameless.err().expect("no database").to_string();
    assert!(message.contains("names no database"), "{message}");
}

#[test]
fn a_file_name_tells_its_database_and_time() {
    let when = at("2026-12-28 04:30");
    let name = file_name("tibia", when);
    assert_eq!(name, "tibia_2026-12-28_04-30-00.sql.gz");
    assert_eq!(stamp_of(&name, "tibia", ENDING), Some(when));
    // Other databases, and files somebody else put there.
    for (name, database) in [
        ("tibia_2026-12-28_04-30-00.sql.gz", "tib"),
        ("tibia_860_2026-12-28_04-30-00.sql.gz", "tibia"),
        ("tibia_2026-12-28_04-30-00.sql.gz.part", "tibia"),
        ("tibia_2026-12-28_4-30-00.sql.gz", "tibia"),
        ("tibia_before-update.sql.gz", "tibia"),
        ("notes.txt", "tibia"),
    ] {
        assert_eq!(stamp_of(name, database, ENDING), None, "{name}");
    }
    // Never a way out of the folder.
    assert_eq!(prefix("../a b"), "%2e%2e%2fa%20b_");
}

#[test]
fn the_newest_and_one_of_each_day_stay() {
    let stamps = [
        at("2026-12-28 18:00"),
        at("2026-12-28 12:00"),
        at("2026-12-28 06:00"),
        at("2026-12-27 18:00"),
        at("2026-12-27 12:00"),
        // Off for months: this is still the third day.
        at("2026-08-01 18:00"),
        at("2026-08-01 12:00"),
        at("2026-07-31 18:00"),
    ];
    let mut stay = kept(&stamps, 2, 3);
    stay.sort();
    stay.dedup();
    assert_eq!(stay, [stamps[5], stamps[3], stamps[1], stamps[0]]);
    assert_eq!(kept(&stamps, 1, 0), [stamps[0]]);
    // The last copy is never thrown away.
    assert_eq!(kept(&stamps, 0, 0), [stamps[0]]);
    assert!(kept(&[], 8, 30).is_empty());
}

#[test]
fn a_copy_without_its_end_is_found_out() {
    let folder = Folder::new("check");
    let end = "-- Dump completed on 2026-12-28  4:30:00\n";
    let rows = "INSERT INTO players VALUES (1);\n".repeat(20_000);
    let whole = folder.packed("whole", &format!("{rows}{end}"));
    check(&whole).expect("whole");

    let message = |path: &Path| check(path).expect_err("not whole").to_string();
    let no_end = folder.packed("no-end", &rows);
    assert!(message(&no_end).contains("not complete"));
    // The words in the middle, such as in a letter of a player, are not the end.
    let quoted = folder.packed("quoted", &format!("{end}{rows}"));
    assert!(message(&quoted).contains("not complete"));

    let bytes = fs::read(&whole).expect("read");
    let cut = folder.0.join("cut");
    fs::write(&cut, &bytes[..bytes.len() - 20]).expect("write");
    assert!(message(&cut).contains("damaged"));
    let plain = folder.0.join("plain");
    fs::write(&plain, end).expect("write");
    assert!(message(&plain).contains("damaged"));
}

#[test]
fn a_trigger_of_root_belongs_to_who_puts_it_back() {
    let copy = "INSERT INTO `guilds` VALUES ('/*!50017 DEFINER=`root`@`localhost`*/');\n\
                /*!50003 CREATE*/ /*!50017 DEFINER=`root`@`localhost`*/ /*!50003 TRIGGER `a`\n\
                CREATE DEFINER=`root`@`localhost` TRIGGER `b`\n\
                /*!50013 DEFINER=`ti@bia`@`%` SQL SECURITY DEFINER */\n\
                /*!50003 SET sql_mode = '' */ ;\n\
                -- Dump completed";
    let mut put_back = Vec::new();
    hand_over(copy.as_bytes(), &mut put_back).expect("write");
    assert_eq!(
        String::from_utf8(put_back).expect("text"),
        "INSERT INTO `guilds` VALUES ('/*!50017 DEFINER=`root`@`localhost`*/');\n\
         /*!50003 CREATE*/ /*!50017 */ /*!50003 TRIGGER `a`\n\
         CREATE  TRIGGER `b`\n\
         /*!50013  SQL SECURITY DEFINER */\n\
         /*!50003 SET sql_mode = '' */ ;\n\
         -- Dump completed"
    );
}

#[test]
fn the_next_copy_is_counted_from_the_last_one() {
    let folder = Folder::new("due");
    let backup = folder.backup(&[]);
    let (six, hour) = (Duration::from_secs(6 * 3600), Duration::from_secs(3600));
    let now = at("2026-12-28 12:00");
    assert_eq!(backup.due_in(six, now), Duration::ZERO);

    fs::create_dir_all(&backup.settings.folder).expect("folder");
    let put = |when| {
        let name = file_name("tibia", at(when));
        fs::write(backup.settings.folder.join(name), "").expect("write");
    };
    put("2026-12-28 03:00");
    assert_eq!(backup.due_in(six, now), Duration::ZERO);
    put("2026-12-28 07:00");
    assert_eq!(backup.due_in(six, now), hour);
    // Made while the clock was wrong.
    put("2027-01-15 07:00");
    assert_eq!(backup.due_in(six, now), Duration::ZERO);
}

#[test]
fn a_missing_program_is_named() {
    let folder = Folder::new("missing");
    let backup = folder.backup(&["no-such-dump", "nor-this-one"]);
    let message = backup.copy().expect_err("no program").to_string();
    assert!(
        message.contains("no-such-dump or nor-this-one is not installed"),
        "{message}"
    );
    assert!(folder.names().is_empty());
}

/// With shell scripts in place of the dump program.
#[cfg(unix)]
mod with_programs {
    use super::*;
    use std::os::unix::fs::PermissionsExt;

    fn script(folder: &Folder, body: &str) -> String {
        let path = folder.0.join("dump.sh");
        fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("script");
        fs::set_permissions(&path, fs::Permissions::from_mode(0o700)).expect("mode");
        path.to_string_lossy().into_owned()
    }

    #[test]
    fn a_copy_is_whole_private_and_replaces_the_oldest() {
        let folder = Folder::new("copy");
        // Writes down how it was called.
        let dump = script(
            &folder,
            "echo \"-- $*\"\necho \"-- password $MYSQL_PWD\"\necho '-- Dump completed'",
        );
        let backup = folder.backup(&["no-such-dump", &dump]);
        let into = &backup.settings.folder;
        fs::create_dir_all(into).expect("folder");
        for name in [
            "tibia_2026-01-01_12-00-00.sql.gz",
            "tibia_2026-01-02_12-00-00.sql.gz",
            "tibia_2026-01-03_06-00-00.sql.gz",
            "tibia_2026-01-03_12-00-00.sql.gz",
            "other_2026-01-01_12-00-00.sql.gz",
            "tibia_my-own.sql.gz",
        ] {
            fs::write(into.join(name), "").expect("write");
        }

        let path = backup.copy().expect("copy");
        let mut text = String::new();
        let mut copy = unpacked(&path).expect("open");
        copy.read_to_string(&mut text).expect("read");
        let (arguments, rest) = text.split_once('\n').expect("lines");
        assert!(arguments.starts_with("-- --no-defaults --protocol=tcp"));
        assert!(arguments.contains("--host=db.example --port=3307 --user=tibia"));
        assert!(arguments.ends_with("-- tibia"), "{arguments}");
        assert!(!arguments.contains("p@ss"), "{arguments}");
        assert!(rest.starts_with("-- password p@ss:w/rd#1%?\n"), "{rest}");
        let mode = fs::metadata(&path).expect("file").permissions().mode();
        assert_eq!(mode & 0o777, 0o600);

        // Two newest, and the last of three days, which has them both.
        let made = path.file_name().expect("name").to_string_lossy();
        assert_eq!(
            folder.names(),
            [
                "other_2026-01-01_12-00-00.sql.gz",
                "tibia_2026-01-02_12-00-00.sql.gz",
                "tibia_2026-01-03_12-00-00.sql.gz",
                &made,
                "tibia_my-own.sql.gz",
            ]
        );
    }

    #[test]
    fn a_failed_copy_leaves_nothing_and_says_why() {
        for (name, body, says) in [
            (
                "refused",
                "echo \"unknown option '--loose-x'\" >&2; echo 'Access denied' >&2; exit 2",
                "exit status: 2): Access denied",
            ),
            // Ends well, but not at the end.
            ("short", "echo 'CREATE TABLE players'", "not complete"),
            // Killed in the middle, such as by a system without memory left.
            ("killed", "echo '-- Dump completed'; kill -9 $$", "signal"),
        ] {
            let folder = Folder::new(name);
            let dump = script(&folder, body);
            let backup = folder.backup(&[&dump]);
            fs::create_dir_all(&backup.settings.folder).expect("folder");
            let old = "tibia_2026-01-01_12-00-00.sql.gz";
            fs::write(backup.settings.folder.join(old), "").expect("write");

            let message = backup.copy().expect_err(name).to_string();
            assert!(message.contains(says), "{name}: {message}");
            assert_eq!(folder.names(), [old], "{name}");
        }
    }

    #[test]
    fn a_stuck_program_is_given_up() {
        let folder = Folder::new("stuck");
        let dump = script(&folder, "echo 'CREATE TABLE players'; exec sleep 60");
        let backup = Backup {
            patience: Duration::from_millis(300),
            ..folder.backup(&[&dump])
        };
        let begun = std::time::Instant::now();
        let message = backup.copy().expect_err("stuck").to_string();
        assert!(message.contains("stuck"), "{message}");
        assert!(begun.elapsed() < Duration::from_secs(20));
        assert!(folder.names().is_empty());
    }

    #[test]
    fn only_old_unfinished_files_are_cleared_away() {
        let folder = Folder::new("unfinished");
        let dump = script(&folder, "echo '-- Dump completed'");
        let backup = folder.backup(&[&dump]);
        let into = &backup.settings.folder;
        fs::create_dir_all(into).expect("folder");
        let (old, new) = (
            "tibia_2026-01-01_12-00-00.sql.gz.part",
            "tibia_2026-01-02_12-00-00.sql.gz.part",
        );
        for (name, age) in [(old, 2 * ABANDONED), (new, Duration::ZERO)] {
            let file = File::create(into.join(name)).expect("file");
            file.set_modified(SystemTime::now() - age).expect("time");
        }
        backup.copy().expect("copy");
        let names = folder.names();
        assert!(!names.iter().any(|name| name == old), "{names:?}");
        assert!(names.iter().any(|name| name == new), "{names:?}");
    }
}
