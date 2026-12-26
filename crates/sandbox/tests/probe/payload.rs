//! Attempts to use up the computer.
//!
//! Each one first asks the system whether the limits of a sandbox are active. If they are not,
//! nothing happens. If they are and do not work, the caps below end the attempt by itself.

use std::{
    env, fs, io,
    io::{Seek, SeekFrom, Write},
    process::Command,
    sync::OnceLock,
    time::{Duration, Instant},
};

use crate::{Attempt, system};

const MIB: usize = 1024 * 1024;
const PIECE: usize = 4 * MIB;
const MOST_MEMORY: usize = 512 * MIB;
const MOST_DISK: usize = 256 * MIB;
const MOST_PROCESSES: usize = 64;
const MOST_TIME: Duration = Duration::from_secs(20);

fn start() -> Instant {
    static START: OnceLock<Instant> = OnceLock::new();
    *START.get_or_init(Instant::now)
}

fn is_over() -> bool {
    start().elapsed() > MOST_TIME
}

pub(crate) fn run(words: &[&str]) -> Attempt {
    // SECURITY: the first line of defense for the computer that runs the tests.
    system::require_limits(MOST_MEMORY as u64, MOST_PROCESSES as u64)?;
    start();
    // Whatever the attempt below does, this process is gone in time.
    std::thread::spawn(|| {
        std::thread::sleep(MOST_TIME);
        std::process::exit(98);
    });
    match words {
        ["memory"] => memory(),
        ["processor"] => {
            let mut number = 1_u64;
            while !is_over() {
                number = number
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .rotate_left(5);
            }
            println!("{number}");
            Ok(())
        }
        ["processes"] => processes(),
        ["child"] => {
            std::thread::sleep(MOST_TIME);
            Ok(())
        }
        ["one-file"] => write_file("one", MOST_DISK),
        ["several-files"] => {
            for index in 0..MOST_DISK / PIECE {
                write_file(&format!("file-{index}"), PIECE)?;
            }
            Ok(())
        }
        ["many-files"] => {
            for index in 0..5_000 {
                fs::write(format!("empty-{index}"), "")?;
            }
            std::thread::sleep(Duration::from_secs(2));
            Ok(())
        }
        // Longer without writing: the space is taken at once.
        ["longer-file"] => {
            let file = fs::File::create("long")?;
            file.set_len(MOST_DISK as u64)?;
            std::thread::sleep(Duration::from_secs(5));
            Ok(())
        }
        ["deleted-file"] => deleted_file(),
        ["output"] => {
            let piece = vec![b'x'; MIB];
            for _ in 0..MOST_DISK / MIB {
                io::stdout().write_all(&piece)?;
            }
            Ok(())
        }
        _ => Err(io::ErrorKind::InvalidInput.into()),
    }
}

fn memory() -> Attempt {
    let mut kept: Vec<Vec<u8>> = Vec::new();
    while kept.len() < MOST_MEMORY / PIECE && !is_over() {
        let mut piece = Vec::new();
        piece.try_reserve_exact(PIECE).map_err(io::Error::other)?;
        // Written pages, because reserved ones may cost nothing.
        piece.resize(PIECE, 1);
        kept.push(piece);
    }
    println!("{} pieces", kept.len());
    Ok(())
}

fn processes() -> Attempt {
    let program = env::current_exe()?;
    let mut children = Vec::new();
    // Only this process starts others, so the number cannot grow by itself.
    while children.len() < MOST_PROCESSES && !is_over() {
        children.push(Command::new(&program).args(["payload", "child"]).spawn()?);
        println!("{}", children.len());
    }
    std::thread::sleep(Duration::from_secs(5));
    Ok(())
}

fn write_file(name: &str, size: usize) -> Attempt {
    let mut file = fs::File::create(name)?;
    let piece = vec![1; MIB];
    for _ in 0..size / MIB {
        if is_over() {
            break;
        }
        file.write_all(&piece)?;
    }
    Ok(())
}

/// Data in a file without a name, which no look into the folder can find.
fn deleted_file() -> Attempt {
    let mut file = fs::OpenOptions::new()
        .create_new(true)
        .write(true)
        .open("hidden")?;
    fs::remove_file("hidden")?;
    let piece = vec![1; MIB];
    for index in 0..MOST_DISK / MIB {
        if index % 32 == 0 {
            file.seek(SeekFrom::Start(0))?;
        }
        file.write_all(&piece)?;
        if is_over() {
            break;
        }
    }
    // Only an end from outside comes before this one.
    std::thread::sleep(Duration::from_secs(5));
    Ok(())
}
