//! Copies of the database, made and put back by the programs of MariaDB or MySQL.
//!
//! A copy is the output of `mariadb-dump`, compressed. It gets its name only once it was read
//! back to the end, so a file with that name is always a whole one. It is put back only into an
//! empty database, so nothing is ever written over.
//!
//! All of this blocks. The server runs it on a thread of its own ([`Backup::keep`]): neither the
//! game nor the network waits for it, and an exit does not either.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, BufWriter, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::thread;
use std::time::{Duration, SystemTime};

use chrono::{Local, NaiveDateTime, TimeZone};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use sqlx::mysql::{MySqlConnectOptions, MySqlSslMode};
use tracing::{error, info, warn};

use crate::error::{DbError, Result};
use crate::lock::DatabaseLock;
use crate::pool::{DbConnectParts, DbPool};

/// How the dump programs end a copy that has everything.
const END: &[u8] = b"-- Dump completed";
const ENDING: &str = ".sql.gz";
const UNFINISHED: &str = ".part";
const STAMP: &str = "%Y-%m-%d_%H-%M-%S";
/// A dump program that says nothing for this long is stuck.
const PATIENCE: Duration = Duration::from_secs(600);
/// The longest wait for the next try after a copy failed.
const RETRY: Duration = Duration::from_secs(3600);
/// An unfinished file this old belongs to no copy that still runs.
const ABANDONED: Duration = Duration::from_secs(24 * 3600);
const CHUNK: usize = 256 * 1024;

fn failed(message: impl Into<String>) -> DbError {
    DbError::Invalid(message.into())
}

/// Adds what was being done to an error of the file system.
fn while_doing(what: String) -> impl FnOnce(std::io::Error) -> DbError {
    move |e| failed(format!("{what}: {e}"))
}

/// Where the database is. It has no `Debug`, since it holds the password.
#[derive(Clone)]
pub struct BackupTarget {
    host: String,
    port: u16,
    user: String,
    password: String,
    database: String,
    socket: Option<PathBuf>,
    tls: Vec<String>,
}

/// The connection is encrypted as that of SQLx: if the database can, unless told otherwise.
/// MariaDB and MySQL have other names for this. With "loose" each passes over what it does
/// not know.
fn tls_args(mode: MySqlSslMode) -> Vec<String> {
    let (on, check, name) = match mode {
        MySqlSslMode::Disabled => ("skip-ssl", "skip-ssl-verify-server-cert", "DISABLED"),
        MySqlSslMode::Preferred => ("ssl", "skip-ssl-verify-server-cert", "PREFERRED"),
        MySqlSslMode::Required => ("ssl", "skip-ssl-verify-server-cert", "REQUIRED"),
        MySqlSslMode::VerifyCa => ("ssl", "ssl-verify-server-cert", "VERIFY_CA"),
        MySqlSslMode::VerifyIdentity => ("ssl", "ssl-verify-server-cert", "VERIFY_IDENTITY"),
    };
    vec![
        format!("--loose-{on}"),
        format!("--loose-{check}"),
        format!("--loose-ssl-mode={name}"),
    ]
}

impl BackupTarget {
    /// From a `DATABASE_URL`, read as SQLx reads it.
    pub fn from_url(url: &str) -> Result<Self> {
        let options: MySqlConnectOptions = url.parse().map_err(DbError::from)?;
        // SQLx does not tell the password.
        let parsed = url::Url::parse(url).map_err(|e| failed(format!("DATABASE_URL: {e}")))?;
        let password = percent_encoding::percent_decode_str(parsed.password().unwrap_or_default())
            .decode_utf8()
            .map_err(|e| failed(format!("the password in DATABASE_URL: {e}")))?;
        let database = options
            .get_database()
            .ok_or_else(|| failed("DATABASE_URL names no database"))?;
        let mut tls = tls_args(options.get_ssl_mode());
        for (key, file) in parsed.query_pairs() {
            match &*key {
                "sslca" | "ssl-ca" => tls.push(format!("--ssl-ca={file}")),
                "sslcert" | "ssl-cert" => tls.push(format!("--ssl-cert={file}")),
                "sslkey" | "ssl-key" => tls.push(format!("--ssl-key={file}")),
                _ => {}
            }
        }
        Ok(Self {
            host: options.get_host().to_owned(),
            port: options.get_port(),
            user: options.get_username().to_owned(),
            password: password.into_owned(),
            database: database.to_owned(),
            socket: options.get_socket().cloned(),
            tls,
        })
    }

    pub fn database(&self) -> &str {
        &self.database
    }

    /// The first of the programs that is installed, started and connected to this database.
    fn start(
        &self,
        programs: &[OsString],
        args: &[&str],
        stdin: fn() -> Stdio,
        stdout: fn() -> Stdio,
    ) -> Result<Child> {
        for program in programs {
            let mut command = Command::new(program);
            // Has to be the first. A my.cnf could name another user or password.
            command.arg("--no-defaults");
            match &self.socket {
                Some(path) => {
                    let mut socket = OsString::from("--socket=");
                    socket.push(path);
                    command.arg("--protocol=socket").arg(socket);
                }
                None => {
                    command
                        .arg("--protocol=tcp")
                        .arg(format!("--host={}", self.host))
                        .arg(format!("--port={}", self.port));
                }
            }
            command
                .arg(format!("--user={}", self.user))
                // Not among the arguments, which every user of the computer can read.
                .env("MYSQL_PWD", &self.password)
                .args(["--default-character-set=utf8mb4", "--max-allowed-packet=1G"])
                .args(&self.tls)
                .args(args)
                .arg("--")
                .arg(&self.database)
                .stdin(stdin())
                .stdout(stdout())
                .stderr(Stdio::piped());
            match command.spawn() {
                Ok(child) => return Ok(child),
                Err(e) if e.kind() == ErrorKind::NotFound => {}
                Err(e) => return Err(while_doing(format!("start {}", program.display()))(e)),
            }
        }
        let names: Vec<_> = programs.iter().map(|p| p.display().to_string()).collect();
        Err(failed(format!(
            "{} is not installed or not on the PATH. It comes with the client programs of \
             MariaDB (mariadb-client) and MySQL",
            names.join(" or ")
        )))
    }
}

impl From<&DbConnectParts<'_>> for BackupTarget {
    fn from(parts: &DbConnectParts<'_>) -> Self {
        Self {
            host: parts.host.to_owned(),
            port: parts.port,
            user: parts.user.to_owned(),
            password: parts.password.to_owned(),
            database: parts.database.to_owned(),
            socket: parts.socket.map(PathBuf::from),
            tls: tls_args(MySqlSslMode::Preferred),
        }
    }
}

/// Where copies go and how many stay.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BackupSettings {
    pub folder: PathBuf,
    /// The newest ones that stay, at least one.
    pub keep_recent: usize,
    /// Of this many days, the last copy of each stays too.
    pub keep_days: usize,
}

pub struct Backup {
    target: BackupTarget,
    settings: BackupSettings,
    programs: Vec<OsString>,
    patience: Duration,
}

impl Backup {
    pub fn new(target: BackupTarget, settings: BackupSettings) -> Self {
        Self {
            target,
            settings,
            programs: vec!["mariadb-dump".into(), "mysqldump".into()],
            patience: PATIENCE,
        }
    }

    /// Copy the database `every` so often, on a thread of its own, until the process ends.
    pub fn keep(self, every: Duration) -> std::io::Result<()> {
        let run = move || {
            // Counted from the last copy, so that starting again and again makes no more.
            thread::sleep(self.due_in(every, Local::now().naive_local()));
            loop {
                let rest = match self.copy() {
                    Ok(_) => every,
                    Err(e) => {
                        let rest = every.min(RETRY);
                        error!(
                            error = %e,
                            "THE DATABASE WAS NOT COPIED; next try in {} minutes",
                            rest.as_secs() / 60
                        );
                        rest
                    }
                };
                thread::sleep(rest);
            }
        };
        thread::Builder::new().name("backup".into()).spawn(run)?;
        Ok(())
    }

    /// Copy the database now. Gives the file, and clears away the copies that are too old.
    pub fn copy(&self) -> Result<PathBuf> {
        let folder = &self.settings.folder;
        create_private_folder(folder).map_err(while_doing(format!(
            "create the folder {}",
            folder.display()
        )))?;
        self.drop_abandoned();
        let name = file_name(&self.target.database, Local::now().naive_local());
        let path = folder.join(&name);
        if path.exists() {
            return Err(failed(format!("{} is there already", path.display())));
        }
        let unfinished = folder.join(name + UNFINISHED);
        // Fails if somebody else is writing it, and then it is not ours to delete.
        let file = create_private_file(&unfinished)
            .map_err(while_doing(format!("create {}", unfinished.display())))?;
        let made = self
            .write(file)
            .and_then(|()| check(&unfinished))
            .and_then(|()| {
                fs::rename(&unfinished, &path)
                    .map_err(while_doing(format!("name the copy {}", path.display())))
            });
        if let Err(e) = made {
            // It is of no use, and may have filled the disk.
            let _ = fs::remove_file(&unfinished);
            return Err(e);
        }
        let kb = fs::metadata(&path).map_or(0, |m| m.len().div_ceil(1024));
        info!(file = %path.display(), kb, "the database was copied");
        self.drop_old();
        Ok(path)
    }

    fn write(&self, file: File) -> Result<()> {
        let args = [
            // All tables as they were at one moment, without locking them.
            "--single-transaction",
            "--quick",
            "--hex-blob",
            "--no-tablespaces",
            // For mysqldump: a MariaDB has no such statistics, and the ids of a replicated
            // database cannot be put into another one.
            "--loose-column-statistics=0",
            "--loose-set-gtid-purged=OFF",
        ];
        let mut child = self
            .target
            .start(&self.programs, &args, Stdio::null, Stdio::piped)?;
        let complaints = first_words(&mut child);
        let read = self.compress(&mut child, file);
        if read.is_err() {
            let _ = child.kill();
        }
        let status = child
            .wait()
            .map_err(while_doing("wait for the dump program".into()))?;
        read?;
        if status.success() {
            return Ok(());
        }
        Err(failed(format!(
            "the dump program failed ({status}): {}",
            complaints.join().unwrap_or_default()
        )))
    }

    fn compress(&self, child: &mut Child, file: File) -> Result<()> {
        let cannot_write = || while_doing("write the copy".into());
        let mut output = child
            .stdout
            .take()
            .ok_or_else(|| failed("the dump program has no output"))?;
        // Read by another thread, so that a stuck program is noticed.
        let (chunks, arriving) = sync_channel(4);
        thread::spawn(move || {
            loop {
                let mut chunk = vec![0; CHUNK];
                let read = match output.read(&mut chunk) {
                    Ok(0) => break,
                    Ok(n) => {
                        chunk.truncate(n);
                        Ok(chunk)
                    }
                    Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                    Err(e) => Err(e),
                };
                let is_last = read.is_err();
                if chunks.send(read).is_err() || is_last {
                    break;
                }
            }
        });
        // Fast rather than small: the game needs the processor too.
        let mut packed = GzEncoder::new(BufWriter::new(file), Compression::fast());
        loop {
            match arriving.recv_timeout(self.patience) {
                Ok(chunk) => {
                    let chunk = chunk.map_err(while_doing("read from the dump program".into()))?;
                    packed.write_all(&chunk).map_err(cannot_write())?;
                }
                Err(RecvTimeoutError::Disconnected) => break,
                Err(RecvTimeoutError::Timeout) => {
                    return Err(failed(format!(
                        "the dump program was stuck for {} seconds",
                        self.patience.as_secs()
                    )));
                }
            }
        }
        let file = packed.finish().map_err(cannot_write())?;
        let file = file
            .into_inner()
            .map_err(|e| cannot_write()(e.into_error()))?;
        file.sync_all().map_err(cannot_write())
    }

    /// The copies of this database in the folder.
    fn copies(&self) -> Vec<(NaiveDateTime, PathBuf)> {
        self.files(ENDING)
    }

    fn files(&self, ending: &str) -> Vec<(NaiveDateTime, PathBuf)> {
        let Ok(entries) = fs::read_dir(&self.settings.folder) else {
            return Vec::new();
        };
        entries
            .flatten()
            .filter_map(|entry| {
                let name = entry.file_name();
                let stamp = stamp_of(name.to_str()?, &self.target.database, ending)?;
                Some((stamp, entry.path()))
            })
            .collect()
    }

    /// How long until the next copy. A copy from the future does not count.
    fn due_in(&self, every: Duration, now: NaiveDateTime) -> Duration {
        let instant = |stamp: &NaiveDateTime| Local.from_local_datetime(stamp).earliest();
        let newest = self.copies().into_iter().map(|(stamp, _)| stamp).max();
        let age = newest
            .and_then(|newest| Some(instant(&now)? - instant(&newest)?))
            .and_then(|age| age.to_std().ok());
        age.map_or(Duration::ZERO, |age| every.saturating_sub(age))
    }

    fn drop_old(&self) {
        let copies = self.copies();
        let stamps: Vec<_> = copies.iter().map(|(stamp, _)| *stamp).collect();
        let kept = kept(&stamps, self.settings.keep_recent, self.settings.keep_days);
        for (stamp, path) in copies {
            if !kept.contains(&stamp)
                && let Err(e) = fs::remove_file(&path)
            {
                warn!(file = %path.display(), error = %e, "an old copy stays");
            }
        }
    }

    /// Clears away what a server that ended in the middle of a copy left behind.
    fn drop_abandoned(&self) {
        let now = SystemTime::now();
        for (_, path) in self.files(&format!("{ENDING}{UNFINISHED}")) {
            let age = fs::metadata(&path)
                .and_then(|m| m.modified())
                .ok()
                .and_then(|at| now.duration_since(at).ok());
            if age.is_some_and(|age| age > ABANDONED) {
                let _ = fs::remove_file(&path);
            }
        }
    }
}

/// The copies that stay: the newest `recent`, and the last one of each of the newest `days`
/// days that have any. Days without a copy do not count, so a server that was off for months
/// keeps its old ones.
fn kept(stamps: &[NaiveDateTime], recent: usize, days: usize) -> Vec<NaiveDateTime> {
    let mut newest_first = stamps.to_vec();
    newest_first.sort_unstable_by(|a, b| b.cmp(a));
    let mut last_of_day = newest_first.clone();
    last_of_day.dedup_by_key(|stamp| stamp.date());
    newest_first.truncate(recent.max(1));
    newest_first.extend(last_of_day.into_iter().take(days));
    newest_first
}

/// `forgottenserver_2026-12-28_04-30-00.sql.gz`
fn file_name(database: &str, at: NaiveDateTime) -> String {
    format!("{}{}{ENDING}", prefix(database), at.format(STAMP))
}

/// The name of the database, with what a file name may not hold written as numbers.
fn prefix(database: &str) -> String {
    let mut out = String::new();
    for c in database.chars() {
        if c.is_alphanumeric() || matches!(c, '_' | '-') {
            out.push(c);
        } else {
            out.push_str(&format!("%{:x}", u32::from(c)));
        }
    }
    out.push('_');
    out
}

/// When a file of this database was made. `None` for every other file.
fn stamp_of(name: &str, database: &str, ending: &str) -> Option<NaiveDateTime> {
    let stamp = name.strip_prefix(&prefix(database))?.strip_suffix(ending)?;
    let at = NaiveDateTime::parse_from_str(stamp, STAMP).ok()?;
    // Only as this program writes it.
    (at.format(STAMP).to_string() == stamp).then_some(at)
}

fn create_private_folder(folder: &Path) -> std::io::Result<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    builder.create(folder)
}

/// A new file that only this user can read: a copy has the password hashes of all accounts.
fn create_private_file(path: &Path) -> std::io::Result<File> {
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    options.open(path)
}

/// What a program complains about, without its remarks on "loose" options.
fn first_words(child: &mut Child) -> thread::JoinHandle<String> {
    let stderr = child.stderr.take();
    thread::spawn(move || {
        let Some(mut stderr) = stderr else {
            return String::new();
        };
        let mut said = Vec::new();
        let _ = Read::by_ref(&mut stderr).take(8192).read_to_end(&mut said);
        // Whatever comes after that, so that the program does not wait to be heard.
        let _ = std::io::copy(&mut stderr, &mut std::io::sink());
        let said = String::from_utf8_lossy(&said);
        let lines: Vec<_> = said
            .lines()
            .map(str::trim)
            .filter(|line| !line.is_empty() && !line.contains("loose-"))
            .collect();
        lines.join(" ")
    })
}

fn unpacked(path: &Path) -> Result<impl Read + use<>> {
    let file = File::open(path).map_err(while_doing(format!("open {}", path.display())))?;
    Ok(GzDecoder::new(BufReader::new(file)))
}

/// Read a copy to the end. An error if it is damaged or a part is missing.
fn check(path: &Path) -> Result<()> {
    let mut copy = unpacked(path)?;
    let mut chunk = vec![0; CHUNK];
    let mut tail: Vec<u8> = Vec::new();
    loop {
        let n = copy.read(&mut chunk).map_err(while_doing(format!(
            "{} is damaged or not a copy",
            path.display()
        )))?;
        if n == 0 {
            break;
        }
        tail.extend_from_slice(&chunk[..n]);
        // The last line has a date and nothing after it.
        let surplus = tail.len().saturating_sub(128);
        tail.drain(..surplus);
    }
    if tail.windows(END.len()).any(|part| part == END) {
        return Ok(());
    }
    Err(failed(format!(
        "{} is not complete: its last line is missing",
        path.display()
    )))
}

/// Put a copy into the database of `target` and `pool`, which has to be empty.
pub async fn restore(target: &BackupTarget, pool: &DbPool, file: &Path) -> Result<()> {
    info!(file = %file.display(), "reading the copy to the end first");
    check(file)?;
    // No server starts on it meanwhile.
    let _lock = DatabaseLock::acquire(pool, Duration::ZERO).await?;
    let tables = count_tables(pool).await?;
    if tables > 0 {
        return Err(failed(format!(
            "the database {:?} is not empty (it has {tables} tables), and nothing was changed. \
             Create a new, empty database, name it in config.lua (mysqlDatabase) or in \
             DATABASE_URL, and try again",
            target.database
        )));
    }
    let (to, from) = (target.clone(), file.to_owned());
    tokio::task::spawn_blocking(move || feed(&to, &from))
        .await
        .map_err(|e| failed(format!("restore task: {e}")))?
        .map_err(|e| {
            let what = match e {
                DbError::Invalid(what) => what,
                other => other.to_string(),
            };
            failed(format!(
                "{what}. The database {:?} may have a part of the copy now: drop it and create \
                 it again before the next try",
                target.database
            ))
        })?;
    let tables = count_tables(pool).await?;
    info!(database = target.database, tables, "the copy was put back");
    Ok(())
}

async fn count_tables(pool: &DbPool) -> Result<i64> {
    let count = "SELECT COUNT(*) FROM information_schema.tables WHERE table_schema = DATABASE()";
    Ok(sqlx::query_scalar(count).fetch_one(pool.inner()).await?)
}

fn hand_over(copy: impl Read, mut to: impl Write) -> std::io::Result<()> {
    let mut copy = BufReader::new(copy);
    let mut line = Vec::new();
    while copy.read_until(b'\n', &mut line)? > 0 {
        drop_definer(&mut line);
        to.write_all(&line)?;
        line.clear();
    }
    to.flush()
}

/// Takes "DEFINER=`root`@`localhost`" out of the line that creates a trigger or a view, so that
/// it belongs to who puts it back. Only an administrator may create one for somebody else, and
/// a database that was imported as root has one of root's.
fn drop_definer(line: &mut Vec<u8>) {
    const BEGIN: &[u8] = b"DEFINER=`";
    const MIDDLE: &[u8] = b"`@`";
    // Older programs begin with "/*!50003 CREATE*/", MariaDB 13 with "CREATE". Never a row: those
    // begin with INSERT, and a line break in a text is written as \n.
    if !line.starts_with(b"/*!") && !line.starts_with(b"CREATE ") {
        return;
    }
    let find = |from: usize, what: &[u8]| {
        let at = line
            .get(from..)?
            .windows(what.len())
            .position(|w| w == what)?;
        Some((from + at, from + at + what.len()))
    };
    let definer = find(0, BEGIN).and_then(|(begin, user)| {
        let (_, host) = find(user, MIDDLE)?;
        let (_, end) = find(host, b"`")?;
        Some(begin..end)
    });
    if let Some(definer) = definer {
        line.drain(definer);
    }
}

fn feed(target: &BackupTarget, file: &Path) -> Result<()> {
    let copy = unpacked(file)?;
    let programs = ["mariadb".into(), "mysql".into()];
    let mut child = target.start(&programs, &["--binary-mode"], Stdio::piped, Stdio::null)?;
    let complaints = first_words(&mut child);
    let fed = match child.stdin.take() {
        // Dropped at the end, which tells the program that there is no more.
        Some(input) => hand_over(copy, BufWriter::new(input)),
        None => Ok(()),
    };
    let status = child
        .wait()
        .map_err(while_doing("wait for the database program".into()))?;
    // If it ended early, its own words say why.
    if !status.success() {
        return Err(failed(format!(
            "the database program failed ({status}): {}",
            complaints.join().unwrap_or_default()
        )));
    }
    fed.map_err(while_doing("hand over the copy".into()))
}

#[cfg(test)]
#[path = "backup_tests.rs"]
mod tests;
