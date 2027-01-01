//! People at other machines before a match: the page where one becomes the host or finds one, and the room in which all
//! see what is going to be played. The rest of the first screen (`menu`) is the same for everybody, but only the host
//! can change anything on it.

use super::menu::{Choice, Coming, Page, Plan, Shown, column, heading, row, shade, small};
use super::ui::{FAINT, TEXT, WARM, card, text};
use crate::net::lobby::{Heard, LONGEST_NAME, Lobby, Room, Visit, tidy};
use crate::net::search::{self, Found, Search};
use crate::net::{self, Link};
use crate::sim::Settings;
use crate::sim::outcome::{Seat, Setup};
use crate::sim::record;
use bevy::clipboard::Clipboard;
use bevy::input::keyboard::KeyboardInput;
use bevy::platform::cell::SyncCell;
use bevy::prelude::*;
use std::net::Ipv4Addr;
use std::sync::mpsc::{Receiver, TryRecvError, channel};

/// What one can type on the page.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Name,
    Address,
}

/// What can be copied for a friend.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Where {
    Network(usize),
    Internet,
}

/// What this machine is among the others.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Role {
    /// Nobody else is there.
    #[default]
    Alone,
    /// Has called a host who has not answered yet.
    Calls,
    Host,
    Guest,
}

/// The search for hosts. To prepare it can take a while: names are looked up, and the program itself is read.
#[derive(Default)]
enum Looks {
    #[default]
    No,
    Starts(Receiver<Search>),
    On(Search),
}

#[derive(Default)]
enum Line {
    #[default]
    Cut,
    Calls(Receiver<Result<Visit, String>>),
    Host(Lobby),
    Guest(Visit),
}

/// Everything about the others that the first screen shows, and the line to them.
#[derive(Resource)]
pub struct Party {
    pub role: Role,
    pub name: String,
    /// Of the host one wants to go to.
    pub address: String,
    pub typing: Option<Field>,
    /// What has happened last.
    pub news: String,
    /// Matches in the same network, while one looks for them.
    pub found: Vec<Found>,
    pub room: Option<Room>,
    /// Where whoever plays here sits.
    pub seat: usize,
    /// By which addresses others reach this machine: in its networks, and from the internet once somebody has asked.
    pub addresses: Vec<Ipv4Addr>,
    pub internet: Option<Result<Ipv4Addr, String>>,
    /// Everything is there that a host needs, so that the screen does not stand still.
    pub prepared: bool,
    /// Somebody has been asked for it.
    pub asks: bool,
    pub port: u16,
    /// The match that was set up before, for when one is alone again.
    pub before: Option<Setup>,
    line: SyncCell<Line>,
    search: SyncCell<Looks>,
    answer: SyncCell<Option<Receiver<Result<Ipv4Addr, String>>>>,
}

impl Default for Party {
    fn default() -> Self {
        Self {
            role: default(),
            name: "Player".into(),
            address: String::new(),
            typing: None,
            news: String::new(),
            found: Vec::new(),
            room: None,
            seat: 0,
            addresses: Vec::new(),
            internet: None,
            prepared: false,
            asks: false,
            port: net::PORT,
            before: None,
            line: SyncCell::new(Line::Cut),
            search: SyncCell::new(Looks::No),
            answer: SyncCell::new(None),
        }
    }
}

impl Party {
    /// Whether others see what is set up here, or this is what somebody else sets up.
    pub fn is_shared(&self) -> bool {
        matches!(self.role, Role::Host | Role::Guest)
    }

    /// The name of whoever sits there.
    pub fn who(&self, seat: usize) -> Option<&str> {
        let room = self.room.as_ref()?;
        room.who(seat).map(|p| p.name.as_str())
    }

    fn is_in_world(&self) -> bool {
        self.room.as_ref().is_some_and(|r| r.setup.world)
    }

    /// Everybody who has come wants to begin.
    pub fn all_ready(&self) -> bool {
        let room = self.room.as_ref();
        room.is_none_or(|r| r.people.iter().all(|p| p.ready))
    }

    /// What leads to the page about the others.
    pub fn others(&self) -> String {
        self.room.as_ref().map_or_else(
            || "Multiplayer".into(),
            |room| format!("People:  {} of {}", room.count().0, room.count().1),
        )
    }

    pub fn is_ready(&self) -> bool {
        let room = self.room.as_ref();
        let me = room.and_then(|r| r.who(self.seat));
        me.is_some_and(|p| p.ready)
    }

    fn can_host(&self) -> bool {
        self.role == Role::Alone && self.prepared
    }

    /// Opens the match that is set up to others. `at` is from where they can come.
    pub fn open(&mut self, at: Ipv4Addr, plan: &mut Setup) {
        let old = *plan;
        // There has to be a seat for somebody. In the world everybody finds one.
        if !plan.world && !plan.seats[1..].contains(&Seat::Player) {
            plan.seats[1] = Seat::Player;
        }
        let limit = Settings::default().unit_limit;
        match Lobby::open(at, self.port, *plan, limit, &self.name) {
            Ok(lobby) => {
                self.role = Role::Host;
                self.seat = 0;
                self.news = if lobby.is_found() {
                    String::new()
                } else {
                    "Nobody can find the match by himself; tell your address".into()
                };
                self.port = lobby.port();
                self.name = tidy(&self.name);
                self.room = Some(lobby.room().clone());
                if self.addresses.is_empty() {
                    self.addresses = search::addresses();
                }
                self.before = Some(old);
                *self.search.get() = Looks::No;
                self.found.clear();
                *self.line.get() = Line::Host(lobby);
            }
            Err(error) => {
                *plan = old;
                self.news = match error.kind() {
                    std::io::ErrorKind::AddrInUse => {
                        "There is a host on this machine already".into()
                    }
                    _ => format!("You cannot be the host: {error}"),
                };
            }
        }
    }

    /// Goes to this host, if he lets one in.
    pub fn call(&mut self, address: &str) {
        let address = address.trim();
        if address.is_empty() {
            self.news = "Type the address of the host first".into();
            return;
        }
        let (tell, wait) = channel();
        let (address, name) = (net::with_port(address), self.name.clone());
        self.news = format!("Calling {address} ...");
        std::thread::spawn(move || tell.send(Visit::new(address, &name)).ok());
        self.role = Role::Calls;
        *self.line.get() = Line::Calls(wait);
    }

    /// Alone again. `plan` becomes what it was before.
    fn cut(&mut self, plan: &mut Setup) {
        match std::mem::take(self.line.get()) {
            Line::Host(lobby) => lobby.close(),
            // The host hears that the connection has ended.
            Line::Guest(_) | Line::Calls(_) | Line::Cut => {}
        }
        self.role = Role::Alone;
        self.room = None;
        self.seat = 0;
        if let Some(before) = self.before.take() {
            *plan = before;
        }
    }

    /// The host wants to begin. Returns his part in the match, and how it is to be played.
    fn begin(&mut self, plan: &mut Setup) -> Option<(Link, Settings)> {
        let Line::Host(lobby) = self.line.get() else {
            return None;
        };
        lobby.set(*plan);
        // Whoever has come or gone by now counts, too.
        lobby.tick();
        self.room = Some(lobby.room().clone());
        *plan = lobby.room().setup;
        if !lobby.can_begin() {
            return None;
        }
        let limit = lobby.room().unit_limit;
        let Line::Host(lobby) = std::mem::take(self.line.get()) else {
            return None;
        };
        let (link, setup) = lobby.begin();
        *plan = setup;
        Some((link, shared(limit)))
    }

    /// Carries out what is pressed on these pages.
    pub fn press(
        &mut self,
        press: Choice,
        plan: &mut Setup,
        shown: &mut Shown,
        coming: &mut Coming,
        clipboard: Option<&mut Clipboard>,
    ) {
        match press {
            Choice::Type(field) => self.typing = Some(field),
            Choice::Host if self.can_host() => {
                self.open(Ipv4Addr::UNSPECIFIED, plan);
            }
            Choice::Join if self.role == Role::Alone => {
                let address = self.address.clone();
                self.call(&address);
            }
            Choice::Found(i) if self.role == Role::Alone => {
                if let Some(at) = self.found.get(i).map(|f| f.at.to_string()) {
                    self.call(&at);
                }
            }
            Choice::Depart => {
                self.news.clear();
                self.cut(plan);
                shown.page = Page::People;
            }
            Choice::Ready => {
                let ready = self.is_ready();
                if let Line::Guest(visit) = self.line.get() {
                    visit.ready(!ready);
                }
            }
            Choice::Place(place) => {
                if let Line::Guest(visit) = self.line.get() {
                    visit.pick(place as u8);
                }
            }
            Choice::Away(seat) => {
                if let Line::Host(lobby) = self.line.get() {
                    lobby.dismiss(seat, "The host has sent you away");
                }
            }
            Choice::AskInternet if !self.asks => {
                let (tell, wait) = channel();
                std::thread::spawn(move || tell.send(search::internet_address()).ok());
                self.asks = true;
                *self.answer.get() = Some(wait);
            }
            Choice::Copy(what) => {
                let address = self.address_of(what);
                if let (Some(address), Some(clipboard)) = (address, clipboard) {
                    self.news = match clipboard.set_text(address.clone()) {
                        Ok(()) => format!("{address} is copied"),
                        Err(_) => "It could not be copied".into(),
                    };
                }
            }
            Choice::Begin if self.role == Role::Host => {
                if let Some((link, settings)) = self.begin(plan) {
                    self.go(link, settings, plan, coming);
                }
            }
            _ => {}
        }
    }

    /// An address as a friend has to type it.
    fn address_of(&self, what: Where) -> Option<String> {
        let ip = match what {
            Where::Network(i) => *self.addresses.get(i)?,
            Where::Internet => *self.internet.as_ref()?.as_ref().ok()?,
        };
        Some(match self.port {
            net::PORT => ip.to_string(),
            port => format!("{ip}:{port}"),
        })
    }

    /// The land is made, and then the match begins.
    fn go(&mut self, link: Link, settings: Settings, plan: &Setup, coming: &mut Coming) {
        self.role = Role::Alone;
        self.room = None;
        self.news.clear();
        self.typing = None;
        coming.begin(*plan, settings, Some(link));
    }

    /// Everything that has come over the line since the last frame. Returns whether anything looks different.
    fn hear(
        &mut self,
        plan: &mut ResMut<Plan>,
        shown: &mut Shown,
        coming: &mut ResMut<Coming>,
    ) -> bool {
        match self.line.get() {
            Line::Cut => false,
            Line::Calls(wait) => {
                let visit = match wait.try_recv() {
                    Ok(visit) => visit,
                    Err(TryRecvError::Empty) => return false,
                    Err(TryRecvError::Disconnected) => Err("The call has failed".into()),
                };
                match visit {
                    Ok(visit) => {
                        self.role = Role::Guest;
                        self.news.clear();
                        self.before = Some(plan.0);
                        self.take(visit.room.clone(), visit.seat, plan);
                        *self.line.get() = Line::Guest(visit);
                        shown.moves = None;
                        shown.slots = false;
                    }
                    Err(why) => {
                        self.role = Role::Alone;
                        self.news = why;
                        *self.line.get() = Line::Cut;
                    }
                }
                true
            }
            Line::Host(lobby) => {
                if plan.is_changed() {
                    lobby.set(plan.0);
                }
                let changed = lobby.tick();
                if changed {
                    self.room = Some(lobby.room().clone());
                    // In the world those who come and go choose their states by themselves.
                    plan.set_if_neq(Plan(lobby.room().setup));
                }
                let news = std::mem::take(&mut lobby.news);
                if news.is_empty() {
                    return changed;
                }
                self.news = news;
                true
            }
            Line::Guest(visit) => match visit.tick() {
                Heard::Nothing => false,
                Heard::Change => {
                    let (room, seat) = (visit.room.clone(), visit.seat);
                    self.take(room, seat, plan);
                    true
                }
                Heard::Begin => {
                    let Line::Guest(visit) = std::mem::take(self.line.get()) else {
                        return false;
                    };
                    plan.0 = visit.room.setup;
                    let settings = shared(visit.room.unit_limit);
                    self.go(visit.begin(), settings, &plan.0, coming);
                    true
                }
                Heard::Over(why) => {
                    self.cut(&mut plan.0);
                    self.news = why;
                    shown.page = Page::People;
                    true
                }
            },
        }
    }

    /// Looks for hosts. Returns whether anything looks different.
    fn look(&mut self) -> bool {
        match self.search.get() {
            Looks::No => {
                let (tell, wait) = channel();
                std::thread::spawn(move || {
                    record::program();
                    tell.send(Search::default()).ok();
                });
                *self.search.get() = Looks::Starts(wait);
                false
            }
            Looks::Starts(wait) => {
                let Ok(search) = wait.try_recv() else {
                    return false;
                };
                self.addresses.clone_from(&search.addresses);
                self.prepared = true;
                *self.search.get() = Looks::On(search);
                true
            }
            Looks::On(search) => {
                let changed = search.tick();
                if changed {
                    self.found = search.list();
                }
                changed
            }
        }
    }

    fn take(&mut self, room: Room, seat: u8, plan: &mut ResMut<Plan>) {
        // The land is only painted again if it is another one.
        plan.set_if_neq(Plan(room.setup));
        self.room = Some(room);
        self.seat = seat.into();
    }
}

/// How a match is played that is to be the same on several machines.
fn shared(unit_limit: u32) -> Settings {
    Settings {
        repeatable: true,
        unit_limit,
        ..Settings::default()
    }
}

/// Listens to the others, and looks for hosts while somebody wants to see them.
pub fn listen(
    mut party: ResMut<Party>,
    mut plan: ResMut<Plan>,
    mut shown: ResMut<Shown>,
    mut coming: ResMut<Coming>,
) {
    if coming.is_busy() {
        return;
    }
    let now = party.bypass_change_detection();
    let mut changed = now.hear(&mut plan, shown.bypass_change_detection(), &mut coming);
    if now.role == Role::Alone && shown.page == Page::People && !coming.is_busy() {
        changed |= now.look();
    } else if !matches!(now.search.get(), Looks::No) {
        *now.search.get() = Looks::No;
        now.found.clear();
    }
    if let Some(wait) = now.answer.get()
        && let Ok(answer) = wait.try_recv()
    {
        now.internet = Some(answer);
        now.asks = false;
        *now.answer.get() = None;
        changed = true;
    }
    if changed {
        party.set_changed();
    }
}

/// Letters go into the field that is being written in, and nobody else hears of them.
pub fn keys(
    mut messages: MessageReader<KeyboardInput>,
    mut keyboard: ResMut<ButtonInput<KeyCode>>,
    mut party: ResMut<Party>,
    mut plan: ResMut<Plan>,
    mut shown: ResMut<Shown>,
    mut coming: ResMut<Coming>,
    mut clipboard: Option<ResMut<Clipboard>>,
) {
    let Some(field) = party.typing else {
        messages.clear();
        return;
    };
    let control = keyboard.any_pressed([KeyCode::ControlLeft, KeyCode::ControlRight])
        && !keyboard.pressed(KeyCode::AltRight);
    for key in messages.read().filter(|k| k.state.is_pressed()) {
        let longest = match field {
            Field::Name => LONGEST_NAME,
            Field::Address => 60,
        };
        let party = &mut *party;
        let words = match field {
            Field::Name => &mut party.name,
            Field::Address => &mut party.address,
        };
        let mut add = |letters: &str| {
            for letter in letters.chars().filter(|c| !c.is_control()) {
                if words.chars().count() < longest {
                    words.push(letter);
                }
            }
        };
        match key.key_code {
            KeyCode::Enter | KeyCode::NumpadEnter => {
                party.typing = None;
                if field == Field::Address {
                    let (plan, coming) = (&mut plan.bypass_change_detection().0, &mut coming);
                    party.press(Choice::Join, plan, &mut shown, coming, None);
                }
                break;
            }
            KeyCode::Escape | KeyCode::Tab => party.typing = None,
            KeyCode::Backspace => {
                words.pop();
            }
            KeyCode::KeyV if control => {
                let copied = clipboard
                    .as_mut()
                    .and_then(|c| c.fetch_text().poll_result());
                if let Some(Ok(copied)) = copied {
                    add(copied.trim());
                }
            }
            _ if control => {}
            _ => key.text.iter().for_each(|t| add(t)),
        }
    }
    keyboard.clear();
}

/// The height of a line of words, and how wide the two sheets are.
const LEFT: f32 = 500.0;
const RIGHT: f32 = 554.0;

fn words(sheet: &mut ChildSpawnerCommands, words: impl Into<String>, color: Color) {
    let node = Node {
        max_width: px(RIGHT - 40.0),
        margin: UiRect::axes(px(6), px(3)),
        ..default()
    };
    sheet.spawn((text(words, 14.0, color), node));
}

/// The page about the others.
pub(super) fn page(line: &mut ChildSpawnerCommands, party: &Party) {
    column(line, LEFT, |sheet| match &party.room {
        Some(room) => people(sheet, party, room),
        None => hosts(sheet, party),
    });
    column(line, RIGHT, |sheet| {
        if !party.news.is_empty() {
            words(sheet, party.news.as_str(), WARM);
        }
        match party.role {
            Role::Host => reach(sheet, party),
            Role::Guest => {
                heading(sheet, "What to do");
                words(
                    sheet,
                    if party.is_in_world() {
                        "Choose your state on the page of the world. Nobody can take one that somebody has."
                    } else {
                        "The host chooses the map, the players and the rules. You see them on the other pages."
                    },
                    TEXT,
                );
                words(
                    sheet,
                    "Say that you are ready at the bottom. The match begins when the host starts it.",
                    TEXT,
                );
            }
            Role::Alone | Role::Calls => {
                heading(sheet, "How it goes");
                for hint in [
                    "One of you is the host. The others find him in the list, or type his address.",
                    "All need the same build of the game. Each machine plays the whole match, so the slowest one sets the pace.",
                    "Through the internet only the host has to do something: his router must let the others in. The game tells him how, once he is the host.",
                    "Nothing is encrypted and there is no password. Play with people you trust.",
                ] {
                    words(sheet, hint, FAINT);
                }
            }
        }
    });
}

fn field(line: &mut ChildSpawnerCommands, party: &Party, which: Field, wide: f32) {
    let on = party.typing == Some(which);
    let written = match which {
        Field::Name => &party.name,
        Field::Address => &party.address,
    };
    let shown = match (on, written.is_empty()) {
        (true, _) => format!("{written}_"),
        (false, true) => "click to type".into(),
        (false, false) => written.clone(),
    };
    small(line, Choice::Type(which), shown, on, wide);
}

/// Before one is with anybody.
fn hosts(sheet: &mut ChildSpawnerCommands, party: &Party) {
    heading(sheet, "Your name");
    field(sheet, party, Field::Name, 300.0);
    if party.role == Role::Calls {
        heading(sheet, "Waiting for the host");
        small(sheet, Choice::Depart, "Never mind", false, 200.0);
        return;
    }
    heading(sheet, "Let others come to you");
    if party.can_host() {
        small(sheet, Choice::Host, "Be the host", false, 300.0);
    } else {
        words(sheet, "One moment ...", FAINT);
    }
    heading(sheet, "Matches in your network");
    if party.found.is_empty() {
        words(sheet, "Looking ... none yet", FAINT);
    }
    for (i, found) in party.found.iter().enumerate().take(10) {
        let (there, all) = found.people;
        let how = if found.fits {
            format!("{there} of {all} people")
        } else {
            "another build".into()
        };
        let about = format!("{}:  {},  {how}", found.host, found.map);
        small(sheet, Choice::Found(i), about, false, LEFT - 24.0);
    }
    heading(sheet, "Or by the address of the host");
    sheet.spawn(row()).with_children(|line| {
        field(line, party, Field::Address, 340.0);
        small(line, Choice::Join, "Join", false, 90.0);
    });
    words(sheet, "Such as 192.168.1.20. Ctrl+V pastes.", FAINT);
}

/// Who is there.
fn people(sheet: &mut ChildSpawnerCommands, party: &Party, room: &Room) {
    heading(sheet, "People");
    for person in &room.people {
        let seat = usize::from(person.seat);
        sheet.spawn(row()).with_children(|line| {
            line.spawn((card(20.0, 30.0), BackgroundColor(shade(seat))));
            let mut name = person.name.clone();
            if seat == party.seat {
                name += " (you)";
            }
            let (state, color) = match (seat, person.ready) {
                (0, _) => ("host", TEXT),
                (_, true) => ("ready", TEXT),
                (_, false) => ("not ready yet", FAINT),
            };
            let wide = if room.setup.world { 170.0 } else { 230.0 };
            line.spawn(card(wide, 30.0))
                .with_child(text(name, 15.0, TEXT));
            if let Some(state) = room.setup.state(seat) {
                line.spawn(card(120.0, 30.0))
                    .with_child(text(state.name, 14.0, TEXT));
            }
            let wide = if room.setup.world { 90.0 } else { 110.0 };
            line.spawn(card(wide, 30.0))
                .with_child(text(state, 14.0, color));
            if party.role == Role::Host && seat != 0 {
                let (send, wide) = if room.setup.world {
                    ("Away", 60.0)
                } else {
                    ("Send away", 100.0)
                };
                small(line, Choice::Away(person.seat), send, false, wide);
            }
        });
    }
    let (here, all) = room.count();
    let hint = match (all - here, party.role) {
        (0, _) => String::new(),
        (n, _) if room.setup.world => {
            format!("{n} more can come. Computers play all states that nobody has.")
        }
        (n, Role::Host) => {
            format!("{n} more can come. Seats where nobody has come are played by a computer.")
        }
        (n, _) => format!("{n} more can come."),
    };
    words(sheet, hint, FAINT);
    if room.setup.world {
        words(
            sheet,
            "Everybody chooses his own state on the page of the world.",
            FAINT,
        );
    } else if party.role == Role::Host {
        words(
            sheet,
            "You choose on the page of the players which seats are open.",
            FAINT,
        );
    }
    let out = if party.role == Role::Host {
        "Close the match"
    } else {
        "Leave"
    };
    small(sheet, Choice::Depart, out, false, 200.0);
}

/// How others come to this machine.
fn reach(sheet: &mut ChildSpawnerCommands, party: &Party) {
    let address = |sheet: &mut ChildSpawnerCommands, what: Where| {
        let Some(address) = party.address_of(what) else {
            return;
        };
        sheet.spawn(row()).with_children(|line| {
            line.spawn(card(250.0, 30.0))
                .with_child(text(address, 18.0, TEXT));
            small(line, Choice::Copy(what), "Copy", false, 80.0);
        });
    };
    heading(sheet, "Your address for friends in the same network");
    (0..party.addresses.len().min(4)).for_each(|i| address(sheet, Where::Network(i)));
    match party.addresses.len() {
        0 => words(sheet, "This machine is in no network.", WARM),
        1 => words(
            sheet,
            "They find your match by themselves, or type this.",
            FAINT,
        ),
        _ => words(
            sheet,
            "They find your match by themselves, or type one of these; most likely the first.",
            FAINT,
        ),
    }
    heading(sheet, "Your address for friends in the internet");
    match &party.internet {
        Some(Ok(_)) => address(sheet, Where::Internet),
        Some(Err(why)) => words(sheet, why.as_str(), WARM),
        None => {}
    }
    if party.asks {
        words(sheet, "Asking ...", FAINT);
    } else if !matches!(party.internet, Some(Ok(_))) {
        small(
            sheet,
            Choice::AskInternet,
            "Show my internet address",
            false,
            250.0,
        );
        words(
            sheet,
            "This asks a public server of Cloudflare or Google from where you come. Nothing else is sent.",
            FAINT,
        );
    }
    heading(sheet, "So that they get in from the internet");
    let port = party.port;
    let to = party.addresses.first();
    let to = to.map_or_else(|| "this machine".into(), Ipv4Addr::to_string);
    for hint in [
        format!("1.  In your router, forward port {port}, TCP, to {to}."),
        "2.  If Windows asks, let the game through its firewall.".into(),
        "3.  Tell your friends the internet address above.".into(),
    ] {
        words(sheet, hint, TEXT);
    }
    words(
        sheet,
        "If your router shows another internet address than the one above, your provider shares it among several homes. Then nobody gets in this way, and a VPN between you helps.",
        FAINT,
    );
    words(
        sheet,
        "Take the port away again in the router when you no longer play.",
        FAINT,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::game::menu;
    use crate::game::paint::Paint;
    use crate::game::ui::{Press, Tap, Taps};
    use crate::net::lobby::MOST_IN_WORLD;
    use crate::sim::outcome::Level;
    use crate::sim::{OWNERS, earth};
    use bevy::app::AppExit;
    use bevy::input::ButtonState;
    use bevy::input::keyboard::Key;
    use std::time::{Duration, Instant};

    fn machine() -> App {
        let mut app = App::new();
        app.init_resource::<Taps>()
            .init_resource::<Plan>()
            .init_resource::<Shown>()
            .init_resource::<Paint>()
            .init_resource::<Coming>()
            .init_resource::<Party>()
            .init_resource::<ButtonInput<KeyCode>>()
            .add_message::<AppExit>()
            .add_message::<KeyboardInput>()
            .add_systems(Update, (keys, menu::set_up, listen).chain());
        app
    }

    fn press(app: &mut App, press: Choice) {
        let press = Press::Menu(press);
        app.world_mut().resource_mut::<Taps>().list = vec![Tap {
            press,
            right: false,
        }];
        app.update();
        app.world_mut().resource_mut::<Taps>().list.clear();
    }

    fn write(app: &mut App, key_code: KeyCode, letters: &str) {
        app.world_mut().write_message(KeyboardInput {
            key_code,
            logical_key: Key::Character(letters.into()),
            state: ButtonState::Pressed,
            text: Some(letters.into()),
            repeat: false,
            window: Entity::PLACEHOLDER,
        });
        app.update();
    }

    fn party(app: &App) -> &Party {
        app.world().resource::<Party>()
    }

    fn plan(app: &App) -> Setup {
        app.world().resource::<Plan>().0
    }

    fn busy(app: &App) -> bool {
        app.world().resource::<Coming>().is_busy()
    }

    /// Lets time go on for all of them until it is so.
    fn wait<const N: usize>(mut all: [&mut App; N], so: impl Fn(&[&mut App; N]) -> bool) {
        let start = Instant::now();
        while !so(&all) {
            all.iter_mut().for_each(|app| app.update());
            assert!(start.elapsed() < Duration::from_secs(60));
            std::thread::sleep(Duration::from_millis(3));
        }
    }

    /// A host whom only this machine reaches, at any port that is free.
    fn host() -> App {
        let mut app = machine();
        open(&mut app);
        app
    }

    fn open(app: &mut App) {
        app.world_mut()
            .resource_scope(|world, mut plan: Mut<Plan>| {
                let mut party = world.resource_mut::<Party>();
                party.port = 0;
                party.name = "Anna".into();
                party.open(Ipv4Addr::LOCALHOST, &mut plan.0);
            });
        assert_eq!(party(app).role, Role::Host);
    }

    fn guest(host: &App, name: &str) -> App {
        let mut app = machine();
        let mut party = app.world_mut().resource_mut::<Party>();
        party.name = name.into();
        party.typing = Some(Field::Address);
        let address = format!("127.0.0.1:{}", self::party(host).port);
        write(&mut app, KeyCode::Digit1, &address);
        write(&mut app, KeyCode::Enter, "\r");
        app
    }

    #[test]
    fn people_meet_change_the_match_and_begin() {
        let mut anna = host();
        let old = plan(&anna);
        press(&mut anna, Choice::Seat(2));
        // First "open for a person", then the levels.
        assert_eq!(plan(&anna).seats[2], Seat::Player);
        let mut ben = guest(&anna, "Ben");
        let mut cleo = guest(&anna, "Cleo");
        wait([&mut anna, &mut ben, &mut cleo], |all| {
            let full = |a: &&mut App| party(a).room.as_ref().is_some_and(|r| r.count() == (3, 3));
            all.iter().all(full)
        });
        let mut seats = [party(&ben).seat, party(&cleo).seat];
        assert_eq!(party(&anna).who(seats[0]), Some("Ben"));
        seats.sort_unstable();
        assert_eq!(seats, [1, 2]);

        // What the host changes is the same for all, and nobody else can change anything.
        press(&mut anna, Choice::Money);
        press(&mut anna, Choice::Seat(3));
        press(&mut anna, Choice::Seat(1));
        assert_eq!(plan(&anna).seats[1], Seat::Player, "somebody sits there");
        press(&mut ben, Choice::Forest);
        let all = plan(&anna);
        assert_ne!(all.money, old.money);
        wait([&mut anna, &mut ben, &mut cleo], |[_, b, c]| {
            plan(b) == all && plan(c) == all
        });

        // It waits for everybody.
        press(&mut ben, Choice::Ready);
        wait([&mut anna, &mut ben], |[a, _]| {
            let room = party(a).room.as_ref().unwrap();
            room.people.iter().filter(|p| p.ready).count() == 2
        });
        press(&mut anna, Choice::Begin);
        assert!(!busy(&anna));
        // Somebody else leaves, and his seat is free again.
        press(&mut cleo, Choice::Depart);
        assert_eq!(plan(&cleo), Setup::default());
        wait([&mut anna, &mut ben], |[a, _]| party(a).all_ready());
        press(&mut anna, Choice::Begin);
        assert!(busy(&anna));
        wait([&mut ben], |[b]| busy(b));
        assert_eq!(plan(&anna), plan(&ben));
        let machines = plan(&anna)
            .seats
            .iter()
            .filter(|s| matches!(s, Seat::Machine(_)))
            .count();
        assert_eq!(machines, 2, "nobody has come for two seats");
    }

    #[test]
    fn people_share_the_world_and_choose_their_states() {
        let place = |name: &str| {
            let states = earth::starts(OWNERS);
            states.iter().position(|s| s.name == name).unwrap()
        };
        let state = |app: &App, seat: usize| plan(app).state(seat).map(|s| s.name);
        let mut anna = machine();
        press(&mut anna, Choice::World);
        press(&mut anna, Choice::Place(place("Japan")));
        let alone = plan(&anna);
        open(&mut anna);
        assert!(plan(&anna).world && state(&anna, 0) == Some("Japan"));
        // The host does not go to another match while others can come.
        press(&mut anna, Choice::World);
        assert!(plan(&anna).world);
        let mut ben = guest(&anna, "Ben");
        let mut cleo = guest(&anna, "Cleo");
        wait([&mut anna, &mut ben, &mut cleo], |all| {
            let three = |a: &&mut App| party(a).room.as_ref().is_some_and(|r| r.count().0 == 3);
            all.iter().all(three)
        });
        let [b, c] = [party(&ben).seat, party(&cleo).seat];
        assert!(b != c && b != 0 && c != 0);
        assert_eq!(party(&anna).room.as_ref().unwrap().count().1, MOST_IN_WORLD);
        press(&mut ben, Choice::Ready);
        press(&mut ben, Choice::Place(place("France")));
        wait([&mut anna, &mut ben, &mut cleo], |all| {
            all.iter().all(|a| state(a, b) == Some("France"))
        });
        // He is still ready, for he has changed nothing for anybody else.
        assert!(party(&ben).is_ready());
        // Nobody takes what another person has, and a guest changes nothing else.
        press(&mut cleo, Choice::Place(place("France")));
        press(&mut cleo, Choice::Place(place("Japan")));
        press(&mut cleo, Choice::Size);
        press(&mut cleo, Choice::Place(place("Egypt")));
        press(&mut anna, Choice::Place(place("France")));
        wait([&mut anna, &mut ben, &mut cleo], |all| {
            all.iter().all(|a| state(a, c) == Some("Egypt"))
        });
        assert_eq!(
            [0, b].map(|o| state(&anna, o).unwrap()),
            ["Japan", "France"]
        );
        assert_eq!(plan(&cleo).map.size, alone.map.size);

        // Somebody is sent away, which is no reason for the others to think again.
        let mut dora = guest(&anna, "Dora");
        wait([&mut anna, &mut dora], |[_, d]| {
            party(d).role == Role::Guest
        });
        assert!(party(&ben).is_ready());
        let d = party(&dora).seat;
        press(&mut anna, Choice::Away(d as u8));
        wait([&mut anna, &mut ben, &mut dora], |[a, b, d]| {
            let three = |app: &App| party(app).room.as_ref().is_some_and(|r| r.count().0 == 3);
            party(d).role == Role::Alone && three(a) && three(b)
        });
        assert!(party(&ben).is_ready());

        // Whoever leaves gives his state back.
        press(&mut cleo, Choice::Depart);
        wait([&mut anna, &mut ben], |all| {
            all.iter()
                .all(|a| matches!(plan(a).seats[c], Seat::Machine(_)))
        });
        press(&mut anna, Choice::Place(place("Poland")));
        wait([&mut anna, &mut ben], |[_, b]| {
            state(b, 0) == Some("Poland") && !party(b).is_ready()
        });
        press(&mut ben, Choice::Ready);
        wait([&mut anna, &mut ben], |[a, _]| party(a).all_ready());
        press(&mut anna, Choice::Begin);
        assert!(busy(&anna));
        wait([&mut ben], |[b]| busy(b));
        let all = plan(&anna);
        assert_eq!(all, plan(&ben));
        let people = (0..OWNERS).filter(|o| all.seats[*o] == Seat::Player);
        assert_eq!(people.collect::<Vec<_>>(), [0, b]);
        assert!(all.seats.iter().all(|s| *s != Seat::Empty));
    }

    #[test]
    fn whoever_is_sent_away_has_his_own_match_again() {
        let mut anna = host();
        let mut ben = guest(&anna, "Ben");
        wait([&mut anna, &mut ben], |[_, b]| party(b).role == Role::Guest);
        press(&mut anna, Choice::Away(1));
        wait([&mut anna, &mut ben], |[_, b]| party(b).role == Role::Alone);
        assert_eq!(plan(&ben), Setup::default());
        assert!(party(&ben).news.contains("sent you away"));
        // A seat that is gone takes its person along, and a full match takes nobody.
        let mut ben = guest(&anna, "Ben");
        wait([&mut anna, &mut ben], |[_, b]| party(b).role == Role::Guest);
        let mut cleo = guest(&anna, "Cleo");
        wait([&mut anna, &mut cleo], |[_, c]| {
            party(c).role == Role::Alone
        });
        assert!(party(&cleo).news.contains("All seats"));
        anna.world_mut().resource_mut::<Plan>().0.seats[1] = Seat::Machine(Level::Easy);
        wait([&mut anna, &mut ben], |[_, b]| party(b).role == Role::Alone);
        // And when the host closes, it is over for all.
        press(&mut anna, Choice::Seat(2));
        let mut ben = guest(&anna, "Ben");
        wait([&mut anna, &mut ben], |[_, b]| party(b).role == Role::Guest);
        assert_eq!(party(&ben).seat, 2);
        press(&mut anna, Choice::Depart);
        assert_eq!(plan(&anna), Setup::default());
        wait([&mut ben], |[b]| party(b).role == Role::Alone);
        assert!(party(&ben).news.contains("closed"));
    }

    #[test]
    fn a_field_takes_letters_and_keeps_them_from_others() {
        let mut app = machine();
        press(&mut app, Choice::Type(Field::Name));
        (0..9).for_each(|_| write(&mut app, KeyCode::Backspace, "\u{8}"));
        write(&mut app, KeyCode::KeyA, "Anna with a very long name");
        assert_eq!(party(&app).name.chars().count(), LONGEST_NAME);
        // Enter ends it and does not begin a match.
        let mut keyboard = app.world_mut().resource_mut::<ButtonInput<KeyCode>>();
        keyboard.press(KeyCode::Enter);
        write(&mut app, KeyCode::Enter, "\r");
        assert!(party(&app).typing.is_none() && !busy(&app));
    }
}
