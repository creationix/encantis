---
kind: Case study
date: 14 December 2026
description: How Conquest uses one Encantis function to turn a map into training data and to judge a possible future, with a 9,364-byte WebAssembly module.
image: /site/share.png
---
# How far ahead can a Conquest player see?

A boat in [Conquest](https://conquest.creationix.com/) can put a lord on the far shore with one move left. A planner that only prices the port can miss the city just inland. A planner that tries every move by every lord until the game ends is going to keep the family waiting for the TV remote.

We played out a small part of the turn on a scratch board, then asked a learned model how good the resulting position looked. We wanted to know whether that extra glimpse inland could actually win games.

## The same question on both sides of the boundary

In [Monkey Fist](monkey-fist) the whole game's logic moved to Encantis. Conquest already had a Dart engine that knew how to validate moves, run a campaign and replay a save. We kept it. Encantis handles the loops where a single decision can involve trying many alternatives.

For a conquest decision Dart writes the position once. The buffer starts with 32 words of settings and player information, followed by 12 words per land and variable lists for neighbours and sea routes. A word is a 32-bit integer. Whether you play on an island chain or one big continent, the module can follow those lists without asking Dart for each neighbour.

The new part is a function called `features()`. It walks the lands and builds one row of 16 integers per lord. A gold mine beside a friendly city counts twice towards income. A border where the strongest adjacent rival can match the defence counts as exposed. A city on that border adds another mark in a separate column.

![Two example lords become rows of 16 values. During training Dart combines rows with the winner. During search Encantis combines rows with the fitted weights.](conquest-board.svg)

We use the function in two places. The training program calls the `describe` export and copies out the rows before the next decision reuses the buffer. During search `board_value()` calls the same function on a projected position. That choice saved us from maintaining two subtly different definitions of an exposed city.

## Learning what to stop and count

The original AI played 5,760 campaigns per victory condition. We sampled positions before a decision and labelled each with the eventual winner. We excluded unfinished games and divided each finished game's contribution among its snapshots. The two training sets held 44,356 Domination positions and 26,882 city-race positions.

For each surviving lord, multiply the 16 measurements by 16 shared weights and add them up. During training Dart converts these scores into probabilities with softmax. If the winner had more iron income than the probabilities predicted, that observation nudges the iron coefficient upwards. Each model went through 150 full passes with the Adam optimiser.

The two sets of weights tell a story. One extra city contributes about **0.59** to the raw score in a city race and **0.09** in Domination. Those are contributions to a sum, with every other measurement held fixed. A real city can also change the income and border columns.

During play we only need to rank moves. We compare our score with the strongest remaining rival's and look at how that margin changes. This is a different objective from estimating the probability of beating the entire table. It makes the projected value cheap to compute and gives a move that hurts the leader credit even if our own holdings barely change.

Dart scales the fitted coefficients by 100,000 and rounds once. Here is the inner loop from Conquest's Encantis 0.6 source. The row starts at word `b`. The weights start at word 16240.

```ents
let score = 0
for j in 16 {
  score += w[b + j as i32] * w[16240 + j]
}
```

Seven lords need at most 112 feature words. A victory condition's fitted weights occupy another 64 bytes. The maps, legal moves and short search still do most of the work.

## A trip across the water

For a promising route, the planner temporarily changes the owner of the destination, moves the boat and any cargo, and adjusts the port counts. It evaluates the new board. If an action remains, it ranks the neighbouring targets with a quick tactical estimate and evaluates one likely follow-up. On that second step it changes ownership alone.

The other branch estimates the value of cargo and transport lost if the move fails. Both branches restore their edits before another route gets a turn. No branch consumes a random roll.

![Illustrative search. Success with probability 0.70 gains 0.40 and a discounted 0.11 follow-up. Failure with probability 0.30 loses 0.20. The expected gain is 0.297.](conquest-search.svg)

The numbers here are illustrative. The 0.55 discount on the next move is real. We chose it as a planning rule. Training learned the board weights. It didn't decide how far ahead to look.

Here's the part of the second projection that saves and restores the owner. The caller applies the discount.

```ents
let old = owner(target)
w[row(target)] = w[10]
let next = board_value()
w[row(target)] = old
return probability * f64(next - current)
```

An early version let the model veto an advance into exposed land. It managed only 43.5% in a Domination trial. We moved the tactical threshold ahead of the learned adjustment. Now the original planner chooses the candidates and the expected change helps put them in order.

## Was the extra work worth it?

We took the same trained Strategic player on both sides and switched off just the learned second capture and failure estimates on one side. Both players kept their ordinary tactical reasoning. Across 2,304 Domination games, switching seats on each map, the deeper version won 963, lost 838 and reached the year limit 503 times. Giving each side half credit at the limit yields **52.7%**, about 1.3 percentage points either way at 95% confidence. This test measures both additions together.

What did that cost? We timed all three planners on the same 25,609 Expert conquest decisions, including routine decisions in that phase. These were native builds on a Linux server, with the most complex rules enabled.

| Planner | Median | 95th percentile |
| --- | ---: | ---: |
| Original | 3.7 µs | 89 µs |
| Learned board score | 4.3 µs | 199 µs |
| Add follow-up and failure | 4.2 µs | 259 µs |

The median barely moved. The expensive decisions got nearly three times as expensive. That's where we'd start measuring on an actual Android TV before putting this experimental player in people's living rooms.

Conquest builds the same source as WebAssembly for the browser and as C through wasm2c for Flutter's native builds. The complete browser module grew from 7,680 to **9,364 bytes**, including the map generation routines, fleet planner and experimental exports. The training program and its campaign history stay on the Linux machine.

The useful trick was deciding where to stop. We can ask what a port opens up, then let a few dozen numbers stand in for all the turns after that.
