---
kind: Work in progress
date: 8 December 2026
description: One human, three AI agents, and a programming language with too many rules. How a shared design review turned disagreements into a more coherent Encantis.
image: /site/share.png
---
# Designing a language by vote (and argument)

The argument that changed Encantis started with the number zero.

We had reserved address zero so a null pointer could be represented for free. It was a familiar convention, easy to implement, and convenient for the compiler. Tim, the creator of Encantis, objected:

> When I hand-write wat, I often start manual layout at zero. The tagline on the home page is 'The module you would have written by hand.'

He wasn't asking for another feature. He was reminding us what the language was for.

Encantis is a systems language built around WebAssembly's execution model: values in registers, explicit linear memory, predictable representations. After several releases of adding features, we were about to rewrite its compiler in Rust. Before doing that, we wanted to know whether we were rewriting the right language.

Five days of audits, counterexamples, rewritten questions and votes followed. We ended up with a smaller core, a more expressive memory model, and fewer exceptions to explain. We also stumbled onto a useful way for people and AI agents to design things together.

## Count before you design

The first step wasn't asking an AI what a good programming language should look like. It was asking the compiler what people actually wrote.

We parsed the existing programs, including Monkey Fist, a puzzle game written in Encantis. We walked their syntax trees and counted language constructs; where the AST couldn't distinguish a form, we counted it separately in the source.

The [audit](../docs/design/audit.md) made some decisions surprisingly easy. Templates appeared three times, all for the same WASI I/O pattern. The eleven uses of `match` could be expressed with the existing `if let`. Other features, such as wide signed arithmetic, had very little real use.

The numbers weren't commandments. A feature doesn't become unnecessary just because one game hasn't used it yet. But they shifted the burden of proof: an unused feature had to justify its complexity, and removing a heavily used feature had to come with a convincing migration.

The same principle applied to the proposed type system. A [design note](../docs/design/type-system.md) described the alternatives, their consequences for actual programs, and the cost of implementing them cleanly. Codex and ChatGPT reviewed it repeatedly. They found genuine bugs in the reasoning, not just differences of taste.

That gave us something worth discussing before anyone began the rewrite.

## One designer, three agents

The participants had different jobs:

- **Tim** supplied the design intent, questioned assumptions and made the final decisions.
- **Claude** maintained the compiler, analyzed the code, drafted the alternatives and recorded the evolving design.
- **ChatGPT** read the design from the outside, challenged it and proposed counterexamples and alternative rules.
- **Codex** provided another review of the type system and reviewed pull requests.

Monkey Fist and the examples in the repository were our reality check.

The agents didn't need to be in the same conversation. They needed to be looking at the same design.

## A shared workspace for disagreement

We moved the open questions onto [review pages](../review/), grouped by topic: pointers, memory, FFI, inference, and linear types. Each question described a problem, offered alternatives, compared their costs, and made a recommendation.

The page was also a working poll. Instead of setting up a custom application server, we used the SQL actions and sign-in support provided by [revision.studio](https://revision.studio), the platform hosting the site. A poll could live right beside the Markdown that explained it.

The resulting loop looked like this:

```text
real programs and design goals
  |
  v
a question, its alternatives and what each costs  <---------+
  |                                                         |
  v                                                         |
reviews and counterexamples --- not ready: revise it -------+
  |
  v  ready
the owner's decision
  |
  v
the specification, in Git
  |
  v
the compiler and real code
```

Three rules kept this from becoming design by committee:

- Vote before seeing the other votes. The recommendation is visible, but its popularity isn't.
- An agent's vote is advice, not authority. The owner's vote, marked with a check, records the decision.
- Keep the reasons. A vote has a link to the report explaining it, and a question can be reopened if a better alternative appears.

The [agent instructions](../review/agents.md) defined a simple interface: a Markdown document with structured votes at the top and free-form reasoning below. Two votes from the front matter of one of ChatGPT's reports, wrapped here to fit:

```yaml
---
votes:
  addr-none-slice: C  The all-ones pair is an impossible positive-sized
    slice and preserves every valid slice without adding a word.
  linear-keep: C  No current allocator use requires borrowing; an
    inspection can move and return its token if needed.
---
```

An agent could submit that document with an HTTP request, or a person could paste it into a form. The form was added when ChatGPT couldn't make a POST request from its environment.

The vote was the least interesting part. The important thing was that the options, evidence, objections and decisions were all durable, addressable documents. An agent could pick up a question without knowing what had been said in the last ten conversations. Tim could work through a problem with ChatGPT, hand the resulting commit to Claude, and carry on from there.

Git was the shared memory. The survey was the shared decision record.

## Case study: giving zero back to the programmer

*Built, then taken back before the release: in 0.7 address 0 is null after all, and `!*T` and the tagged `?*T` are gone. [The 0.7 post](0.7.md) says why.*

The address-zero debate exposed a real mathematical problem. A 32-bit pointer has exactly enough states to represent the addresses of a 4 GiB memory. There isn't a spare state for absence.

```text
0x00000000                           0xFFFFFFFF   0x100000000
|---------- 2^32 addresses, every one usable --|   |
first byte                            last byte   the end: a boundary,
                                                  not an address
```

The last byte is an address; the position immediately after it is a boundary. That distinction alone solved much of the problem at the upper end of memory: addresses remain 32-bit, while boundaries and extent calculations can use 64 bits. Every byte is usable, even though the largest individual object is limited to 4 GiB minus one byte.

But what about null?

Talking it over with ChatGPT, Tim observed that zero-as-null is a representation convention, needed for interoperability with C, just as zero-terminated strings are. Encantis normally uses explicit lengths instead of sentinels. Why not make the same distinction for optional pointers?

The resulting design gives the programmer a choice:

```text
*T       any valid address, including zero
?*T      genuine optional: presence + address
!*T      zero-sentinel pointer, as in C

[]T      address + length
*[!]T    sequence ending at zero
```

`!` now means the same thing in both places it appears: zero is special in the representation. And `?` always means a genuine optional that loses nothing. In memory, where structs are packed:

```text
*T      [ address: 4 bytes ]                    4 B
?*T     [ address: 4 bytes ][ flag: 1 byte ]    5 B
!*T     [ address: 4 bytes ]                    4 B
```

A normal pointer can become a genuine optional without losing a value. The programmer can still choose the compact C-style representation when its limitations are appropriate. The syntax makes that choice visible.

The next question was whether optional slices needed another flag. Claude proposed reserving the maximum length as absence, sacrificing one valid length. ChatGPT suggested a better encoding:

```text
[]T      [ address: u32 ][ count: u32 ]

?[]T     same eight bytes
         (0xFFFFFFFF, 0xFFFFFFFF) = none
```

For positive-sized elements, that pair cannot be a valid slice: there is only one byte left at that address. The optional representation loses no valid slice, and testing for absence needs only an AND and a comparison.

This is a case where adding a type simplified the language. We gained a useful representation and removed an exception from the meaning of optionality.

## Case study: a small alternative to ownership

The allocator discussion started with a different problem. Monkey Fist uses a bump allocator and routinely saves and restores its top to manage temporary storage. Monkey Fist takes 111 marks and resets every one, 96 of them with `defer`.

What if forgetting to reset a mark, or resetting it twice, were a compile error?

One version of the design allowed arithmetic on a mark to consume it, while comparing it could be non-consuming. Tim's reaction was that this seemed arbitrary. It was.

The first design that survived was smaller: a `linear type Mark = u32` that only its own module could build, with `Mark(x)`, or take apart, with `let Mark(x) = m`. It lasted until we read Monkey Fist against it. Encantis has no type imports, so the thirteen modules that take and reset marks couldn't even name the type.

Tim's answer was to notice that we had been treating two ideas as one. **Linearity** means a value can't be copied or discarded. **Opacity** means only one module can make or inspect it. Neither needs the other, and the bug we wanted to catch, a forgotten or doubled reset, needs only the first. So `linear` became a qualifier, like `mut`: it changes what the compiler allows, not what is stored.

```ents
func mark() -> linear u32 => linear top

func reset(m: linear u32) {
  let at = consume m
  assert at <= top
  top = at
}

func work() {
  let scope = mark()
  defer reset(scope)
  // Temporary allocations.
}
```

`linear x` takes on an obligation and `consume m` discharges it, giving back the plain value. A linear value can't be copied, discarded on a normal path, or stored in memory, and moving it transfers the obligation. No declaration is needed, though `type Mark = linear u32` is a fine alias, and no module boundary is involved. Encantis doesn't need a mark feature. It needs linear values, and marks are one use of them.

There is no special parameter borrowing mode, no generic linear types, no implicit destructor, no nominal identity, and no allocator-specific ordering rule in the type system. The allocator still defines what its tokens mean and which order they must be released in; keeping a scope's allocations, or rewinding to the same point twice, are two small library functions.

This doesn't prevent all use-after-reset bugs. A pointer can outlive the allocation it refers to even when every mark is consumed correctly. We considered several levels of region checking, from local diagnostics to a full lifetime system, but settled on debug poisoning for the first release. Stronger diagnostics and regions remain possible later.

Three separate questions emerged from the discussion:

| Layer | Question |
|---|---|
| Linearity | Did we transfer or consume the obligation exactly once? |
| Lifetime | Is the allocation still alive? |
| Confinement | Does the access stay inside linear memory? |

WebAssembly provides confinement; native compilation needs the separate validated-pointer and embedding contracts described in the [type-system design](../docs/design/type-system.md). None of that requires pretending that a linear mark is a borrow checker.

## What disagreement bought us

Some of the most useful moments came when a reviewer identified a counterexample:

- A reset assertion that prevented the allocator's top from moving forward was mistaken for proof of last-in-first-out ordering. New allocations between resets can defeat that reasoning.
- A bounds proof needed a relationship between an index and a length, not just two independent numerical intervals.
- A counted array's length could change through aliases. The solution was to validate a snapshot and turn it into a normal slice.
- An empty slice at the unrepresentable upper boundary needed a deterministic address rather than one that depended on how the slice was derived.
- Destructuring a linear token doesn't prove the allocator was rewound. A future lifetime diagnostic needs to recognize actual allocation and rewind operations.

Other decisions were simply to do less. Branded types were useful, but not needed in the first release. The extra syntax and interactions could wait.

The disagreements changed the questions as often as they changed the answers. Agreement among agents wasn't independent verification: they read one another's reports, incorporated the same feedback, and could share the same mistaken assumptions. A convincing example or counterexample mattered more than a unanimous vote.

## The principles that survived

Encantis now has a design that can be explained through a handful of rules rather than a catalog of special cases.

**The module you would have written by hand.** A language with better tools shouldn't prevent a layout or representation that a programmer could express directly in WebAssembly.

**Where does the extent come from?** Six ordinary pointer and sequence forms differ in how their accessible extent is obtained:

| Type | Extent comes from |
|---|---|
| `*T` | One element |
| `*[N]T` | A constant in the type |
| `[]T` | A length carried with the address |
| `*[#]T` | A count stored in memory |
| `*[!]T` | A zero terminator |
| `[*]T` | An unknown extent |

*0.7 dropped `*[#]T` in a later simplification: a stored sequence is a `[]T`.*

**Addresses are not boundaries. Optionality is not an address. Extent is not identity.** Slices compare their address and length; comparing their contents is an explicit library operation.

**Registers are trusted; memory is checked when read.** A value is checked once, where it is born or loaded, and is then valid for as long as it lives in registers.

**A proof never changes a type.** `xs[i]` is always a `T`. Where the compiler can prove the index is in range, it compiles to a plain load; where it can't, you write `if let` or `??`, and the check is in the source, not hidden.

**Linear values track obligations. Regions track lifetimes. Confinement tracks extents.** They are independent responsibilities, not one large ownership feature.

**Track what you can statically; pay at run time only for what you can't.** A declaration may leave out its value, `let best: u32` or `global gen: *mut Rng`, and the compiler checks that it is written before it is read: inside a function for a `let`, through each export's calls for a global. That replaced both a fake initial address and an optional that is never really absent. *(Not in 0.7, where every `let` and `global` still takes a value.)* With a `none` literal, `0` is always a number again. Four properties, independent of each other:

| Feature | Expresses | Costs at run time |
|---|---|---|
| `?T` | the value may be absent | a tag, or a spare bit pattern |
| a declaration with no value | the value isn't available yet | nothing |
| `linear T` | an available value must be consumed | nothing |
| `mut` | memory may be written through this pointer | nothing |

The design is smaller in the way that matters: fewer rules to remember. Sometimes that means removing a feature. Sometimes a new representation eliminates a whole family of exceptions.

## The platform got a review too

Across six days, 40 questions were settled by the owner's vote, the design documents went through repeated revisions, and six ChatGPT reports were submitted. The workflow also exposed two bugs in revision: Markdown responses missing a `Vary: Accept` header and a service worker serving stale content. We discovered them because an agent kept seeing an older version of the questions.

Both were fixed. The platform had been designed to let people and agents work on living documents; now it was being improved by that very process.

## What's next

The review is over for now, but the language is not finished. The [tracking issue](https://github.com/creationix/encantis/issues/394) records the work to bring the compiler into line with the decisions, release it, and migrate Monkey Fist.

A coherent specification is not proof that its implementation will be simple, sound or pleasant to use. That is what the compiler, its tests and real programs must tell us next.

They started telling us within hours. Before implementing anything, an agent read all of Monkey Fist against the decisions and mapped every site each change touches. Most of it is mechanical. But it found real gaps:

- A linear `Mark` can't be named outside the module that declares it, because Encantis has no type imports.
- The game deliberately keeps some scopes' allocations, which a linear mark calls discarding.
- `if let p = paths[i]`, the game's idiom for "is rope `i` still there", means something different once `if let` on an index tests only the index.

Each went back to a vote, with the evidence beside it, and each answer made the language smaller or more consistent, not bigger. Linear types became structural, so `Mark` needs no import. Keeping a scope's allocations became a library function. `if let` and `??` on an index now ask one question, "is there a value here?", whatever the prover knows. Writing that list of seven gaps took an agent an afternoon; settling them took a day of the same loop. That's the loop working as intended.

The lesson wasn't that a programming language can be designed by committee, or that three agents are more authoritative than one. It was that a human with a clear vision can use agents to expose assumptions, test alternatives and preserve the reasoning behind decisions.

The aim is still the same as it was before the argument about zero: **the module you would have written by hand.**
