---
title: "Review: addresses and memory (decided)"
description: Encantis uses every address, 0 and the top of a 4 GiB memory included. Decided on 2026-12-08.
---

# Addresses and memory

*Decided by the owner on 2026-12-08, from "I want encantis to be able to use all of the memory address space" and "the module you would have written by hand", with ChatGPT's reviews. The rules are in [type-system.md §5.18](../docs/design/type-system.md#518-addresses-and-memory).*

**Addresses are not boundaries. Optionality is not an address. Extent is not identity.** (ChatGPT)

- **Every address is usable,** 0 to the last byte. Addresses and element counts are `u32`; memory size, end boundaries and the allocator's top are 64-bit, as wasm itself computes them. One object is at most 4 GiB − 1 bytes, so views stay total. Compiled code never forms an end address. An empty slice whose address would be 2³² gets `0xFFFFFFFF`.
- **Optional pointers:** `?*T` is a tagged optional, 5 bytes in memory (the address, then a `u8` flag); `!*T` is one word, with 0 as none, for C, hosts and compact storage. `!` means zero is special, as in `*[!]T`. Converting into `!*T` is written out and traps on 0.
- **Optional slices:** a `?[]T` is none when both words are `0xFFFFFFFF`, a pair no real slice can be. Making one from a `[]T` is free and keeps every slice. Zeroed memory holds a present empty slice, not none.
- **A host may pass 0** for a plain `*T`: it's an address.
- **`data name @ address`** places an entry exactly, checked for overlap and alignment. An all-zero entry emits no data segment.
- **Compiler-placed data starts above 0,** so pointers to it convert to `!*T` for free. The owner: "I don't like it, but this seems a reasonable tradeoff to skip all the trouble with traps and conversions in the common case where people don't look at generated code anyway."
- **A counted array points at its first element,** with its count in the 4 bytes before.
- **Slices compare by identity,** address and length; comparing contents is a library function.
- **Zero-sized elements** aren't allowed in sequences in memory, and in `*[!]*T` a zero element is the end.
