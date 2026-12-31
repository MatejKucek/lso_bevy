//! Recordings of matches: how one begins, every order from outside with its tick, and the sums over its state after each
//! tick (`sums`). Playing one again, on this machine or another, shows whether it goes the same way, bit by bit.
//!
//! What the computer players do is not in it, because they do the same again. A recording is text, line by line. Each
//! is handed over at once, so that only the last one can be lost if the game ends in the middle:
//!
//! ```text
//! lso_bevy recording 1
//! (made_by: ..., scenario: ..., ...)
//! c <tick> <order>       given after this tick
//! s <tick> <sum> ...     one for each part, "-" for those whose turn it is not
//! ```

use super::sums::{self, OFTEN, PARTS, Sums};
use super::{Command, Pos, Scenario, Settings, Sim};
use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use std::fs::{self, File};
use std::io::{self, BufWriter, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

const TITLE: &str = "lso_bevy recording 1";

/// What a recording begins with.
#[derive(Serialize, Deserialize, Clone, PartialEq, Debug)]
pub struct Head {
    pub scenario: Scenario,
    pub unit_limit: u32,
    /// Sum of the program that has made it. Another one may play another match.
    pub made_by: u64,
    /// The processor, and how many threads there were for a tick and for finding ways.
    pub machine: String,
    pub threads: (usize, usize),
    pub parts: Vec<String>,
}

impl Head {
    fn new(scenario: Scenario, settings: &Settings) -> Self {
        Self {
            scenario,
            unit_limit: settings.unit_limit,
            made_by: program(),
            machine: machine(),
            threads: (settings.threads, settings.nav_threads),
            parts: PARTS.map(String::from).to_vec(),
        }
    }
}

/// Sum over this program itself, or 0 if it cannot be read.
pub fn program() -> u64 {
    static SUM: OnceLock<u64> = OnceLock::new();
    let read = || std::env::current_exe().and_then(fs::read);
    *SUM.get_or_init(|| read().map_or(0, |bytes| sums::of_bytes(&bytes)))
}

pub fn machine() -> String {
    std::env::var("PROCESSOR_IDENTIFIER").unwrap_or_else(|_| std::env::consts::ARCH.into())
}

/// Writes down what happens in a match.
pub struct Recorder {
    out: BufWriter<File>,
    /// Nothing can be written any more, which has been said once.
    broken: bool,
}

impl Recorder {
    /// Never writes over a file that is there.
    fn new(file: &Path, head: &Head) -> io::Result<Self> {
        let mut out = BufWriter::new(File::create_new(file)?);
        let head = ron::to_string(head).map_err(io::Error::other)?;
        writeln!(out, "{TITLE}\n{head}")?;
        Ok(Self { out, broken: false })
    }

    fn line(&mut self, line: std::fmt::Arguments) {
        if self.broken {
            return;
        }
        // At once, or what led to a crash would be what is missing.
        if let Err(error) = writeln!(self.out, "{line}").and_then(|()| self.out.flush()) {
            self.broken = true;
            eprintln!("the recording ends here: {error}");
        }
    }

    pub(super) fn command(&mut self, tick: u32, command: &Command) {
        match ron::to_string(command) {
            Ok(command) => self.line(format_args!("c {tick} {command}")),
            Err(error) => {
                self.broken = true;
                eprintln!("the recording ends here: {error}");
            }
        }
    }

    pub(super) fn state(&mut self, sim: &mut Sim) {
        let tick = sim.tick;
        self.line(format_args!("s {tick} {}", Sums::due(sim)));
    }
}

/// Starts a match that is written to this file.
pub fn start_to(file: &Path, scenario: Scenario, settings: Settings) -> io::Result<Sim> {
    let settings = Settings {
        repeatable: true,
        ..settings
    };
    let recorder = Recorder::new(file, &Head::new(scenario, &settings))?;
    let mut sim = scenario.start(settings);
    sim.record(recorder);
    Ok(sim)
}

/// Where matches that somebody plays are recorded, if they are.
static TO: OnceLock<PathBuf> = OnceLock::new();

/// From now on `start` records what it starts.
pub fn record_to(file: &Path) {
    TO.set(file.to_owned()).ok();
}

/// Starts a match for somebody to play. Whoever plays several gets a file for each.
pub fn start(scenario: Scenario, settings: Settings) -> Sim {
    // The showcase gets units that are not among its orders, and there is nothing to be decided in it.
    let file = TO.get().filter(|_| scenario != Scenario::Showcase);
    let Some(file) = file.map(|file| unused(file)) else {
        return scenario.start(settings);
    };
    match start_to(&file, scenario, settings) {
        Ok(sim) => {
            println!("recording to {}", file.display());
            sim
        }
        Err(error) => {
            eprintln!("no recording in {}: {error}", file.display());
            scenario.start(settings)
        }
    }
}

/// This file, or the first one with a number behind its name that is not there yet.
fn unused(file: &Path) -> PathBuf {
    let name = |n: u32| {
        let stem = file.file_stem().unwrap_or_default().to_string_lossy();
        let ending = file
            .extension()
            .map(|e| format!(".{}", e.to_string_lossy()));
        file.with_file_name(format!("{stem}-{n}{}", ending.unwrap_or_default()))
    };
    let mut all = std::iter::once(file.to_owned()).chain((2..).map(name));
    all.find(|file| !file.exists()).expect("numbers never end")
}

pub struct Recording {
    pub head: Head,
    /// By the tick after which they were given.
    commands: Vec<(u32, Command)>,
    sums: Vec<(u32, Sums)>,
}

/// Where a match has gone another way than the recording.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Apart {
    pub tick: u32,
    pub parts: Vec<&'static str>,
}

impl Recording {
    pub fn read(file: &Path) -> Result<Self, String> {
        Self::parse(&fs::read_to_string(file).map_err(|e| e.to_string())?)
    }

    fn parse(text: &str) -> Result<Self, String> {
        // The last line may be only half there.
        let whole = text.rfind('\n').map_or("", |end| &text[..end]);
        let mut lines = whole.lines();
        if lines.next() != Some(TITLE) {
            return Err(format!("does not begin with \"{TITLE}\""));
        }
        let head: Head =
            ron::from_str(lines.next().unwrap_or_default()).map_err(|e| format!("line 2: {e}"))?;
        if head.parts != PARTS {
            return Err("is from a version that looks at other parts".into());
        }
        let (mut commands, mut sums) = (Vec::new(), Vec::new());
        for (i, line) in lines.enumerate() {
            let wrong = |what: String| format!("line {}: {what}", i + 3);
            let mut words = line.splitn(3, ' ');
            let (kind, tick, rest) = (words.next(), words.next(), words.next());
            let tick = tick.and_then(|t| t.parse().ok());
            let (Some(kind), Some(tick), Some(rest)) = (kind, tick, rest) else {
                return Err(wrong("neither an order nor sums".into()));
            };
            match kind {
                "c" => {
                    commands.push((tick, ron::from_str(rest).map_err(|e| wrong(e.to_string()))?))
                }
                "s" => sums.push((tick, rest.parse().map_err(wrong)?)),
                _ => return Err(wrong("neither an order nor sums".into())),
            }
        }
        // One after each tick, from the start on, or a gap would hide where they part.
        if sums.is_empty() || sums.iter().enumerate().any(|(i, s)| s.0 != i as u32) {
            return Err("sums are missing".into());
        }
        Ok(Self {
            head,
            commands,
            sums,
        })
    }

    /// How many ticks it lasts.
    pub fn ticks(&self) -> u32 {
        self.sums.len() as u32 - 1
    }

    pub fn orders(&self) -> usize {
        self.commands.len()
    }

    /// The large parts, and the last tick before this one after which each has been looked at.
    pub fn looked_at(&self, before: u32) -> Vec<(&'static str, Option<u32>)> {
        let large = (0..PARTS.len()).filter(|i| !OFTEN[*i]);
        let last = |i: usize| {
            let mut all = self.sums.iter().rev();
            all.find(|s| s.0 < before && s.1.0[i].is_some())
                .map(|s| s.0)
        };
        large.map(|i| (PARTS[i], last(i))).collect()
    }

    /// Plays it again until it goes another way or ends, or until after tick `stop`. `before` may look at the match, or
    /// change it, before each comparison.
    pub fn play(
        &self,
        settings: Settings,
        stop: Option<u32>,
        mut before: impl FnMut(&mut Sim),
    ) -> (Sim, Option<Apart>) {
        let mut sim = self.head.scenario.start(Settings {
            repeatable: true,
            unit_limit: self.head.unit_limit,
            ..settings
        });
        let mut commands = self.commands.iter().peekable();
        for (tick, theirs) in &self.sums {
            if *tick > 0 {
                while let Some((_, command)) = commands.next_if(|c| c.0 < *tick) {
                    sim.send(command.clone());
                }
                sim.step();
            }
            before(&mut sim);
            let parts = Sums::due(&mut sim).apart(theirs);
            if !parts.is_empty() {
                let tick = *tick;
                return (sim, Some(Apart { tick, parts }));
            }
            if stop == Some(*tick) {
                break;
            }
        }
        (sim, None)
    }
}

/// Moves one unit by the smallest step there is, to see whether anybody notices.
pub fn nudge(sim: &mut Sim) -> bool {
    let mut units = sim.world.query::<&mut Pos>();
    let first = units.iter_mut(&mut sim.world).next();
    first.map(|mut at| at.0.x = at.0.x.next_up()).is_some()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::replay::{Monkey, match_of};
    use crate::sim::designs::{Design, weapons};
    use crate::sim::maps::Choice;
    use crate::sim::units::{Chassis, UnitKind};

    fn with(threads: usize) -> Settings {
        Settings {
            threads,
            nav_threads: threads,
            ..Settings::default()
        }
    }

    /// A match of so many ticks with orders at random, as text.
    fn recorded(name: &str, ticks: u32) -> String {
        let file = std::env::temp_dir().join(format!("lso_bevy_{}_{name}", std::process::id()));
        let map = Choice::named("plains", Some(2)).unwrap();
        let scenario = Scenario::Match(match_of(map, 2, 7));
        let mut sim = start_to(&file, scenario, with(4)).unwrap();
        assert!(start_to(&file, scenario, with(4)).is_err(), "written over");
        let mut monkey = Monkey::new(7);
        for _ in 0..ticks {
            monkey.play(&mut sim);
            sim.step();
        }
        drop(sim);
        let text = fs::read_to_string(&file).unwrap();
        fs::remove_file(&file).unwrap();
        text
    }

    #[test]
    fn a_recording_goes_the_same_way_with_other_threads() {
        let text = recorded("threads", 1200);
        // Another program has seen other designs before, so the same ones have other numbers there.
        let mut design = Design::bare(Chassis::Tank);
        design.arm(weapons(Chassis::Tank)[0]);
        design.arm(weapons(Chassis::Tank)[1]);
        UnitKind::own(&design);
        let recording = Recording::parse(&text).unwrap();
        assert_eq!(recording.ticks(), 1200);
        assert!(recording.orders() > 200, "{}", recording.orders());
        for threads in [1, 7] {
            let (sim, apart) = recording.play(with(threads), None, |_| ());
            assert_eq!((sim.tick, apart), (1200, None));
        }
    }

    #[test]
    fn orders_are_read_as_they_were_written() {
        let text = recorded("orders", 600);
        let recording = Recording::parse(&text).unwrap();
        let written = text.lines().filter(|l| l.starts_with("c "));
        let read = recording.commands.iter();
        let read = read.map(|(tick, c)| format!("c {tick} {}", ron::to_string(c).unwrap()));
        assert!(written.eq(read));
        // The only one the monkey never gives.
        let last = Command::Surrender { owner: 3 };
        let text = ron::to_string(&last).unwrap();
        let read: Command = ron::from_str(&text).unwrap();
        assert!(matches!(read, Command::Surrender { owner: 3 }));
    }

    #[test]
    fn what_was_not_looked_at_lately_is_known() {
        let recording = Recording::parse(&recorded("looked", 120)).unwrap();
        let of = |before| {
            recording
                .looked_at(before)
                .iter()
                .map(|p| p.1)
                .collect::<Vec<_>>()
        };
        assert_eq!(of(0), [None; 3]);
        assert_eq!(of(20), [Some(0); 3]);
        assert_eq!(of(120), [Some(100), Some(33), Some(66)]);
    }

    #[test]
    fn a_difference_is_found_in_the_tick_in_which_it_comes() {
        let recording = Recording::parse(&recorded("nudge", 150)).unwrap();
        let (_, apart) = recording.play(with(3), None, |sim| {
            if sim.tick == 90 {
                assert!(nudge(sim));
            }
        });
        let there = Apart {
            tick: 90,
            parts: vec!["movement"],
        };
        assert_eq!(apart, Some(there));
    }

    #[test]
    fn an_order_that_got_lost_is_noticed() {
        let mut recording = Recording::parse(&recorded("lost", 300)).unwrap();
        let making = |c: &(u32, Command)| matches!(c.1, Command::Make { .. });
        let lost = recording.commands.iter().position(making).unwrap();
        let (tick, _) = recording.commands.remove(lost);
        let (_, apart) = recording.play(with(3), None, |_| ());
        assert_eq!(apart.expect("nobody has noticed").tick, tick + 1);
    }

    #[test]
    fn half_a_last_line_does_no_harm_but_a_gap_does() {
        let text = recorded("half", 30);
        let half = Recording::parse(&text[..text.len() - 20]).unwrap();
        assert_eq!(half.ticks(), 29);
        let gap: Vec<&str> = text.lines().filter(|l| !l.starts_with("s 12 ")).collect();
        assert!(Recording::parse(&(gap.join("\n") + "\n")).is_err());
        assert!(Recording::parse("something else\n").is_err());
    }
}
