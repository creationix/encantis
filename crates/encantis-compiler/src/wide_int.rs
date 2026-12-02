//! Runtime helpers for wide integers (i128/u128 up to i512/u512): the port of
//! `packages/compiler/wide-int.ts`.
//!
//! A wide integer is n i64 values on the stack, least significant first. Each
//! operation is a call to a generated helper, `$__w<n>_<op>`, taking the n parts
//! of each operand. Calls take their operands straight off the stack, so this
//! works whatever the operands are (locals, loads, calls), and the helpers do
//! the carries, borrows and cross-limb shifts that per-limb i64 ops can't.
//!
//! An operation is its name, a `&str`, as it is a string in TypeScript:
//!
//! - WideBinaryOp: `add` `sub` `mul` `and` `or` `xor` `shl` `shr_u` `shr_s`
//!   `rotl` `rotr` `eq` `ne` `lt_u` `lt_s` `gt_u` `gt_s` `le_u` `le_s` `ge_u`
//!   `ge_s` `min_u` `min_s` `max_u` `max_s`
//! - WideUnaryOp: `not` `neg` `abs`
//! - WideStoreOp: `store`. Stores a wide value (on the stack after the
//!   address) to memory.
//! - WideSextOp: `sext_<to>`. Sign-extends a value of n parts to `to` parts.
#![allow(dead_code)]

use std::collections::HashSet;

pub fn wide_helper_name(n: usize, op: &str) -> String {
    format!("$__w{n}_{op}")
}

/// A call to the helper for `op`, applied to operands already in WAT form.
pub fn wide_call(n: usize, op: &str, operands: &[&str]) -> String {
    format!("(call {} {})", wide_helper_name(n, op), operands.join(" "))
}

fn range(n: usize) -> std::ops::Range<usize> {
    0..n
}
fn join<I: Iterator<Item = String>>(parts: I, sep: &str) -> String {
    parts.collect::<Vec<_>>().join(sep)
}
fn params(name: &str, n: usize) -> String {
    join(range(n).map(|i| format!("(param ${name}{i} i64)")), " ")
}
fn results(n: usize) -> String {
    format!("(result {})", join(range(n).map(|_| "i64".to_string()), " "))
}
fn get(name: &str, i: usize) -> String {
    format!("(local.get ${name}{i})")
}
fn gets(name: &str, n: usize) -> String {
    join(range(n).map(|i| get(name, i)), " ")
}
fn locals(name: &str, n: usize) -> String {
    join(range(n).map(|i| format!("(local ${name}{i} i64)")), " ")
}

fn binary_helper(n: usize, op: &str) -> String {
    let head = |result: &str| format!("(func {} {} {} {}", wide_helper_name(n, op), params("a", n), params("b", n), result);
    match op {
        "and" | "or" | "xor" => format!(
            "{}\n  {}\n)",
            head(&results(n)),
            join(range(n).map(|i| format!("(i64.{op} {} {})", get("a", i), get("b", i))), " ")
        ),

        // r = a + b + carry, limb by limb.
        "add" => format!(
            "{}\n  (local $t i64) (local $c i64) {}\n  {}\n  {}\n)",
            head(&results(n)),
            locals("r", n),
            join(
                range(n).map(|i| format!(
                    "(local.set $t (i64.add {a} {b}))
  (local.set $r{i} (i64.add (local.get $t) (local.get $c)))
  (local.set $c (i64.extend_i32_u (i32.or (i64.lt_u (local.get $t) {a}) (i64.lt_u (local.get $r{i}) (local.get $t)))))",
                    a = get("a", i),
                    b = get("b", i)
                )),
                "\n  "
            ),
            gets("r", n)
        ),

        // r = a - b - borrow, limb by limb.
        "sub" => format!(
            "{}\n  (local $t i64) (local $c i64) {}\n  {}\n  {}\n)",
            head(&results(n)),
            locals("r", n),
            join(
                range(n).map(|i| format!(
                    "(local.set $t (i64.sub {a} {b}))
  (local.set $r{i} (i64.sub (local.get $t) (local.get $c)))
  (local.set $c (i64.extend_i32_u (i32.or (i64.lt_u {a} {b}) (i64.lt_u (local.get $t) (local.get $c)))))",
                    a = get("a", i),
                    b = get("b", i)
                )),
                "\n  "
            ),
            gets("r", n)
        ),

        "mul" => {
            // Schoolbook, keeping the low n limbs: r[i+j] += a[i]*b[j], with the high
            // half of each product and the carries going into the next limb.
            let mut steps: Vec<String> = Vec::new();
            for i in 0..n {
                steps.push("(local.set $c (i64.const 0))".to_string());
                let mut j = 0;
                while i + j < n {
                    let k = i + j;
                    steps.push(format!(
                        "(local.set $lo (i64.mul {a} {b}))
  (local.set $hi (call $__mul_hi {a} {b}))
  (local.set $t (i64.add (local.get $r{k}) (local.get $lo)))
  (local.set $hi (i64.add (local.get $hi) (i64.extend_i32_u (i64.lt_u (local.get $t) (local.get $lo)))))
  (local.set $r{k} (i64.add (local.get $t) (local.get $c)))
  (local.set $c (i64.add (local.get $hi) (i64.extend_i32_u (i64.lt_u (local.get $r{k}) (local.get $t)))))",
                        a = get("a", i),
                        b = get("b", j)
                    ));
                    j += 1;
                }
            }
            format!(
                "{}\n  (local $t i64) (local $c i64) (local $lo i64) (local $hi i64) {}\n  {}\n  {}\n)",
                head(&results(n)),
                locals("r", n),
                steps.join("\n  "),
                gets("r", n)
            )
        }

        "shl" | "shr_u" | "shr_s" => {
            // Shift by b mod (64n) bits: q whole limbs, then s bits across limbs.
            // In wasm an i64 shift by 64 is a shift by 0, so s = 0 is selected out.
            let bits = 64 * n;
            let fill = if op == "shr_s" { format!("(i64.shr_s {} (i64.const 63))", get("a", n.wrapping_sub(1))) } else { "(i64.const 0)".to_string() };
            // Limb i of a, or the fill value outside 0..n-1. For shr_s the fill is the
            // sign, so bits shifted in from above the top limb are sign bits.
            let limb = |i: i64| if i >= 0 && i < n as i64 { get("a", i as usize) } else { fill.clone() };
            let out = range(n).map(|i| {
                let i = i as i64;
                let mut v = fill.clone();
                for q in (0..n as i64).rev() {
                    let (main, next) = if op == "shl" { (i - q, i - q - 1) } else { (i + q, i + q + 1) };
                    let main_shift = if op == "shl" { "i64.shl" } else { "i64.shr_u" };
                    let next_shift = if op == "shl" { "i64.shr_u" } else { "i64.shl" };
                    let part = format!(
                        "(i64.or ({main_shift} {} (local.get $s)) (select ({next_shift} {} (i64.sub (i64.const 64) (local.get $s))) (i64.const 0) (i64.ne (local.get $s) (i64.const 0))))",
                        limb(main),
                        limb(next)
                    );
                    v = format!("(select {part} {v} (i64.eq (local.get $q) (i64.const {q})))");
                }
                v
            });
            format!(
                "{}
  (local $k i64) (local $q i64) (local $s i64)
  (local.set $k (i64.rem_u {} (i64.const {bits})))
  (local.set $q (i64.shr_u (local.get $k) (i64.const 6)))
  (local.set $s (i64.and (local.get $k) (i64.const 63)))
  {}
)",
                head(&results(n)),
                get("b", 0),
                join(out, "\n  ")
            )
        }

        "rotl" | "rotr" => {
            // rotl: (a << k) | (a >> (64n - k)), with k = b mod 64n. rotr swaps the shifts.
            let bits = 64 * n;
            let zeros = join(range(n.saturating_sub(1)).map(|_| "(i64.const 0)".to_string()), " ");
            let (by, back) = if op == "rotl" { ("shl", "shr_u") } else { ("shr_u", "shl") };
            format!(
                "{}
  (local $k i64)
  (local.set $k (i64.rem_u {} (i64.const {bits})))
  {}
)",
                head(&results(n)),
                get("b", 0),
                wide_call(
                    n,
                    "or",
                    &[
                        &wide_call(n, by, &[&gets("a", n), &format!("(local.get $k) {zeros}")]),
                        &wide_call(n, back, &[&gets("a", n), &format!("(i64.sub (i64.const {bits}) (local.get $k)) {zeros}")]),
                    ]
                )
            )
        }

        "eq" | "ne" => {
            let eq = range(n)
                .map(|i| format!("(i64.eq {} {})", get("a", i), get("b", i)))
                .reduce(|x, y| format!("(i32.and {x} {y})"))
                .expect("Reduce of empty array with no initial value");
            format!("{}\n  {}\n)", head("(result i32)"), if op == "eq" { eq } else { format!("(i32.eqz {eq})") })
        }

        "min_u" | "min_s" | "max_u" | "max_s" => {
            // a when it's the lesser (min) or the greater (max), else b.
            let (which, sign) = op.split_once('_').expect("an operation and its sign");
            let picks_a = wide_call(n, &format!("{}_{sign}", if which == "min" { "lt" } else { "gt" }), &[&gets("a", n), &gets("b", n)]);
            format!("{}\n  (if {} {picks_a} (then {}) (else {}))\n)", head(&results(n)), results(n), gets("a", n), gets("b", n))
        }

        _ => {
            // Ordered comparisons: the first differing limb from the top decides.
            // The top limb compares signed for _s; the rest are always unsigned.
            let mut parts = op.split('_');
            let rel = parts.next().unwrap_or("");
            let sign = parts.next().unwrap_or("undefined");
            let strict = if rel == "lt" || rel == "gt" {
                rel
            } else if rel == "le" {
                "lt"
            } else {
                "gt"
            };
            let checks = range(n).rev().map(|i| {
                let cmp = format!("(i64.{strict}_{} {} {})", if i == n - 1 { sign } else { "u" }, get("a", i), get("b", i));
                format!("(if (i64.ne {} {}) (then (return {cmp})))", get("a", i), get("b", i))
            });
            let equal = if rel == "le" || rel == "ge" { 1 } else { 0 };
            format!("{}\n  {}\n  (i32.const {equal})\n)", head("(result i32)"), join(checks, "\n  "))
        }
    }
}

fn unary_helper(n: usize, op: &str) -> String {
    let head = format!("(func {} {} {}", wide_helper_name(n, op), params("a", n), results(n));
    if op == "not" {
        return format!("{head}\n  {}\n)", join(range(n).map(|i| format!("(i64.xor {} (i64.const -1))", get("a", i))), " "));
    }
    if op == "abs" {
        // The sign is the top limb's.
        let negative = format!("(i64.lt_s {} (i64.const 0))", get("a", n.wrapping_sub(1)));
        return format!("{head}\n  (if {} {negative} (then {}) (else {}))\n)", results(n), wide_call(n, "neg", &[&gets("a", n)]), gets("a", n));
    }
    // neg: 0 - a
    let zeros = join(range(n).map(|_| "(i64.const 0)".to_string()), " ");
    format!("{head}\n  {}\n)", wide_call(n, "sub", &[&zeros, &gets("a", n)]))
}

fn sext_helper(n: usize, to: usize) -> String {
    let sign = format!("(i64.shr_s {} (i64.const 63))", get("a", n.wrapping_sub(1)));
    format!(
        "(func {} {} {}\n  {} {}\n)",
        wide_helper_name(n, &format!("sext_{to}")),
        params("a", n),
        results(to),
        gets("a", n),
        join(range(to.saturating_sub(n)).map(|_| sign.clone()), " ")
    )
}

fn store_helper(n: usize) -> String {
    format!(
        "(func {} (param $p i32) {}\n  {}\n)",
        wide_helper_name(n, "store"),
        params("a", n),
        join(range(n).map(|i| format!("(i64.store offset={} (local.get $p) {})", i * 8, get("a", i))), "\n  ")
    )
}

// What /\$__w(\d+)_([a-z0-9_]+)\b/g finds in a text, in order: the digits
// and the name of each helper referred to.
fn helper_refs(text: &str) -> Vec<(&str, &str)> {
    let b = text.as_bytes();
    let word = |c: u8| c.is_ascii_alphanumeric() || c == b'_';
    let mut found = Vec::new();
    let mut at = 0;
    while let Some(start) = text[at..].find("$__w").map(|i| at + i) {
        let digits = start + 4;
        let mut i = digits;
        while i < b.len() && b[i].is_ascii_digit() {
            i += 1;
        }
        let digits_end = i;
        let mut matched = false;
        if digits_end > digits && b.get(i) == Some(&b'_') {
            let name = i + 1;
            i = name;
            while i < b.len() && (b[i].is_ascii_lowercase() || b[i].is_ascii_digit() || b[i] == b'_') {
                i += 1;
            }
            // The name ends where the word does: followed by a letter that
            // is not part of a name, it is no reference.
            if i > name && !(i < b.len() && word(b[i])) {
                found.push((&text[digits..digits_end], &text[name..i]));
                matched = true;
            }
        }
        at = if matched { i } else { start + 1 };
    }
    found
}

/// The helper functions a module's WAT calls, including the helpers those
/// helpers call, as WAT function definitions.
pub fn wide_helpers_for(wat: &str) -> Vec<String> {
    let mut done: HashSet<String> = HashSet::new();
    let mut out: Vec<String> = Vec::new();
    let mut pending = vec![wat.to_string()];
    while let Some(text) = pending.pop() {
        for (digits, op) in helper_refs(&text) {
            let key = format!("{digits}_{op}");
            if done.contains(&key) {
                continue;
            }
            done.insert(key);
            let n: usize = digits.parse().expect("a count of limbs");
            let def = if op == "store" {
                store_helper(n)
            } else if let Some(to) = op.strip_prefix("sext_") {
                sext_helper(n, to.parse().expect("a count of limbs"))
            } else if op == "not" || op == "neg" || op == "abs" {
                unary_helper(n, op)
            } else {
                binary_helper(n, op)
            };
            out.push(def.clone());
            pending.push(def);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_calls() {
        assert_eq!(wide_helper_name(2, "add"), "$__w2_add");
        assert_eq!(wide_helper_name(2, "sext_4"), "$__w2_sext_4");
        assert_eq!(wide_call(2, "add", &["(local.get $a)", "(local.get $b)"]), "(call $__w2_add (local.get $a) (local.get $b))");
    }

    #[test]
    fn references_are_found_as_the_pattern_finds_them() {
        assert_eq!(helper_refs("(call $__w2_add x) (call $__w4_sext_8 y)$__w16_lt_u"), vec![("2", "add"), ("4", "sext_8"), ("16", "lt_u")]);
        // No digits, no name, or a name that runs into a capital letter
        assert_eq!(helper_refs("$__w_add $__w2_ $__w2_addX $__w2 $__mul_hi"), vec![]);
        assert_eq!(helper_refs("$__w$__w3_neg)"), vec![("3", "neg")]);
    }

    #[test]
    fn helpers_bring_the_helpers_they_call() {
        let defs = wide_helpers_for("(call $__w2_abs (local.get $x0) (local.get $x1))");
        let names: Vec<&str> = defs.iter().map(|d| d.split(' ').nth(1).unwrap()).collect();
        assert_eq!(names, vec!["$__w2_abs", "$__w2_neg", "$__w2_sub"]);
        assert_eq!(
            defs[1],
            "(func $__w2_neg (param $a0 i64) (param $a1 i64) (result i64 i64)\n  (call $__w2_sub (i64.const 0) (i64.const 0) (local.get $a0) (local.get $a1))\n)"
        );
    }
}
