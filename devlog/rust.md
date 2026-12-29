---
kind: Work in progress
date: 3 December 2026
description: A native compiler, an edit loop under a fifth of a second, and why the first Rust attempt, which worked, isn't the one we're keeping.
image: /site/share.png
---
# Writing Encantis again, in Rust


Encantis's compiler is written in TypeScript. That was the right choice for finding out what the language should be: quick to change, easy to run anywhere, and the same code runs the command and the editor. It's the wrong choice for what comes next. We want a native `encantis` binary, an edit-and-check loop under a fifth of a second however large the program, and a core simple enough to keep correct. So we're writing the compiler again, in Rust.

## What makes a rewrite possible

A rewrite is usually a leap of faith: the old compiler is the only description of what the language does, and the new one is right only as far as anyone checked. Encantis has something better: [the reference](../docs/encantis.md) and the spec files are runnable. 810 examples say what must be accepted, what must be refused and with which errors, what each compiled program computes, and which programs must compile to identical bytes. A new compiler is right when it passes them, and anything they don't settle is a question to answer and write down, not a behaviour to copy.

## The first attempt

The first attempt took the safest road: a function-for-function translation of the TypeScript into Rust, file by file, 67,000 lines. It works. It passes all 810 spec cases and every golden hash, and it was compared with the TypeScript on about 250,000 mutated programs and 142,000 editor positions without a single difference.

And we're not keeping it. It's TypeScript written in Rust: it kept the TypeScript's shapes because that's how its equivalence was proved, and those shapes are what one would never design in Rust. It also kept the TypeScript's history. The language changed a great deal while that compiler grew: values in registers, host references, comptime, methods, enums, nested functions. Each arrived as a layer on what was there. A compiler designed for the language as it is today would have one mechanism where the old one has three.

The first attempt wasn't wasted. It proved the spec is strong enough to carry a rewrite, and it's the oracle the second attempt is checked against.

## The second attempt

The second compiler is designed from first principles. Its rule is that the reference is the specification, and the existing compilers are oracles and nothing more: they answer what a program does where the reference is silent, and they're never a model for how to structure the code. Where the rewrite wants to disagree with the old compiler rather than copy it, the [rules of the rewrite](rewrite-rules.md) say how: every difference is deliberate and ends in the reference, an area's rules are reviewed at the milestone that rebuilds it, and what changes is decided against real programs, not against the old compiler's convenience.

Its first milestone is a walking skeleton: programs of integers, floats and booleans go all the way through parsing, checking, code generation, a validated module and the test runner. Anything it can't do yet fails with a clear "not supported by the new compiler yet", never with a wrong answer. It checks itself three ways:

- **The spec.** 149 of the 810 cases pass so far, and a ratchet makes sure none that passed ever stops.
- **The old compiler.** Every spec module the new compiler handles fully is also given to the TypeScript compiler, and both must agree on whether it's accepted and on every test.
- **Bad input.** Every code block in the spec is fed through the whole compiler cut short, mutated and nested deep, and it must never crash. That already found one stack overflow, now fixed.

Its core also builds for WebAssembly, so the editor in your browser will run the same compiler as the command on your machine.

## When

When the new compiler passes the whole spec, it replaces the TypeScript one, and you'll hear about it here. Until then, every release keeps using the compiler that's been tested longest, and the language itself keeps moving.
