# Playing over a network

Several people at different machines can play one match. All need the same build of the game. Whoever has left cannot come
back.

On the first screen, "Multiplayer" leads to a page (`src/game/party.rs`) where one

- becomes the host of the match that is set up. The other pages stay as they are, but a seat can also be "open for a
  person". Whoever comes takes the first open seat. The match can begin once all guests are ready, and a computer plays
  where nobody has come;
- finds the hosts in the same network, or types the address of one. A guest sees the map, the players and the rules, but
  only the host changes them.

## The world of the 64 states

Up to 8 people can share it. Whoever becomes the host while the world is on the screen shares the world, and while others
can come he cannot go to another kind of match. Whoever comes gets one of the strongest states that nobody has, and then
everybody, the guests too, clicks the one he wants on the map or in the list. A state that a person has cannot be taken.
Machines play all others. If somebody leaves the match, a machine goes on with his state as with any other.

It asks far more of the machines than other matches, and the slowest one sets the pace for all.

## Through the internet

Only the host has to do something:

1. Forward port 24024, TCP, in the router to the address of his machine in the network, which the page shows.
2. Let the game through the firewall of Windows, which asks the first time.
3. Press "Show my internet address", and tell it to the others.

It does not work if the provider shares one address among several homes: then the router shows another internet address than
the game does. A VPN between the players helps there; the game also shows the addresses this machine has in it.

The internet address comes from a public STUN server, of Cloudflare or else of Google (`src/net/search.rs`). It is only
asked when somebody presses the button, and hears nothing but the question.

Nobody has to show who he is, and nothing is encrypted. Only play with people whom you trust, and close the port again
afterwards.

## Without the page

```text
lso_bevy host plains 4 1 3          waits for one more person; the third player is a machine
lso_bevy join 192.168.1.20          plays with the host at this address
```

`lso_bevy host states France` shares the world, where the host is France. Guests who come without the page get one of the
strongest states. `here` behind `host` lets only programs on the same machine in. Both can also meet somebody who uses the page.

## Before the match

The host has a room (`src/net/lobby.rs`): the match as it is set up, and everybody who has come. He sends it to all guests
whenever anything in it changes; they only say whether they are ready, and in the world which state they want. Whoever has another build of the game, or finds no
open seat, is told so and sent away. `Begin` carries the room for the last time, and the match goes on over the same
connections.

Guests find hosts by a call to everybody in the network, UDP to port 24024, each second while the page is open. A host
answers with his name, his map and how many people there are, but only to addresses of private networks.

## How it works

Each machine works out the whole match by itself (`src/net/mod.rs`), and only orders go over the line. This works because
the same orders give the same match, bit by bit, on every machine; see [record.md](record.md).

1. Whatever a person orders goes to the host.
2. The host puts the orders of all into turns, one for each tick, and sends each turn to everybody.
3. Nobody plays a tick before he has its turn. A turn is 2 ticks ahead, so an order waits 0.1 s, and that of a guest also
   for the way to the host and back.
4. After each tick the guests send the sums over their state, and the host compares them with his own. If they differ, the
   match stops everywhere and says since which tick, and in which parts.

The host never gets more than 20 ticks ahead of the slowest guest, so the slowest machine sets the pace. Everybody can
stop the match or change its speed, between half and three times the usual. The menu does not stop it.

If nothing is heard of a guest for 10 s, if he does not get on for a minute, or if he leaves, a machine plays on for him.
Without the host it is over.

## Who may order what

Every machine looks at each order just before its tick (`src/sim/claims.rs`): units that do not belong to whoever ordered
are taken out, and an order in the name of somebody else, or for his building, is dropped. All machines do so with the
same state, so they agree.

This does not help against somebody who looks at the memory of his own game: every machine knows the whole map.

## Without a window

```text
lso_bevy bench host plains 4 4 5            on 127.0.0.1, with orders at random
lso_bevy bench host states 128 64 5         the same in the world of the 64 states
lso_bevy bench join 127.0.0.1               in another console
```

Behind both, `nudge:500` moves one unit by the smallest step there is after tick 500, which must be noticed, and `lag:80`
makes each tick 80 ms longer, as on a slow machine. `leave:500` behind `join` leaves after tick 500. The host ends with 0
if all have played the same, with 1 if not, and with 3 if somebody was gone before the end.

The tests in `src/net/tests.rs` play over a line that is late, uneven and sometimes stuck, and those in
`src/game/party.rs` press the buttons of the first screen on several machines at once.

```text
lso_bevy shot menu:host:plains host.png 30 meet:x              starts as soon as a guest is ready
lso_bevy shot menu:people:plains guest.png 27 meet:127.0.0.1   in another console, is that guest
```

Both go through the first screen into the match and paint it after so many seconds.
