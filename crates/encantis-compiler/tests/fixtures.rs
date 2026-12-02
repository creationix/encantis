//! The port of types.ts, utils.ts and wide-int.ts against what the
//! TypeScript gives: `tests/fixtures/*.json`, written by
//! `tests/fixtures/gen.ts` from the same inputs this file builds.

use std::collections::HashMap;
use std::panic::{catch_unwind, AssertUnwindSafe};
use std::rc::Rc;

use num_bigint::BigInt;
use serde_json::{json, Value};

use encantis_compiler::types::*;
use encantis_compiler::utils::*;
use encantis_compiler::wide_int::wide_helpers_for;

// What differs, gathered so that one run shows all of it
struct Report {
    what: &'static str,
    checked: usize,
    wrong: Vec<String>,
}

impl Report {
    fn new(what: &'static str) -> Report {
        Report { what, checked: 0, wrong: Vec::new() }
    }
    fn eq(&mut self, at: &str, got: Value, want: &Value) {
        self.checked += 1;
        if got != *want {
            self.wrong.push(format!("{at}\n   rust: {got}\n     ts: {want}"));
        }
    }
    fn done(self) {
        assert!(self.checked > 0, "{}: nothing checked", self.what);
        assert!(self.wrong.is_empty(), "{}: {} of {} differ\n{}", self.what, self.wrong.len(), self.checked, self.wrong.iter().take(25).cloned().collect::<Vec<_>>().join("\n"));
    }
}

thread_local! {
    static QUIET: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

// The message of what a function panics with (TypeScript: throws), as
// tried() of gen.ts writes it. The panic is not printed.
fn tried(f: impl FnOnce() -> Value) -> Value {
    static HOOK: std::sync::Once = std::sync::Once::new();
    HOOK.call_once(|| {
        let shown = std::panic::take_hook();
        std::panic::set_hook(Box::new(move |info| {
            if !QUIET.with(|q| q.get()) {
                shown(info);
            }
        }));
    });
    QUIET.with(|q| q.set(true));
    let result = catch_unwind(AssertUnwindSafe(f));
    QUIET.with(|q| q.set(false));
    match result {
        Ok(value) => value,
        Err(payload) => {
            let message = payload.downcast_ref::<String>().cloned().or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string())).unwrap_or_default();
            json!({ "error": message })
        }
    }
}

fn list(value: &Value) -> &Vec<Value> {
    value.as_array().unwrap_or_else(|| panic!("not a list: {value}"))
}
fn string(value: &Value) -> &str {
    value.as_str().unwrap_or_else(|| panic!("not a string: {value}"))
}
fn flag(value: &Value) -> Option<bool> {
    value.as_bool()
}
fn f64_of_bits(hex: &Value) -> f64 {
    f64::from_bits(u64::from_str_radix(string(hex), 16).unwrap())
}
fn bits_of(x: f64) -> String {
    format!("{:016x}", x.to_bits())
}
fn bits01(flags: &[bool]) -> String {
    flags.iter().map(|f| if *f { '1' } else { '0' }).collect()
}

// === types ===

// build() of gen.ts
struct Builder {
    defined: HashMap<String, Ty>,
    refs: HashMap<String, Vec<Ty>>,
}

impl Builder {
    fn fields(&mut self, fields: &Value) -> Vec<ResolvedField> {
        list(fields).iter().map(|f| field(f[0].as_str(), self.make(&f[1]))).collect()
    }

    fn make(&mut self, d: &Value) -> Ty {
        if let Some(name) = d.as_str() {
            if name == "void" {
                return void();
            }
            return primitive(PrimitiveName::from_name(name).unwrap(), None);
        }
        let o = d.as_object().unwrap();
        let has = |key: &str| o.contains_key(key);
        if has("p") {
            return primitive(PrimitiveName::from_name(string(&o["p"])).unwrap(), d["max"].as_f64());
        }
        if has("ptr") {
            return pointer(self.make(&o["ptr"]), flag(&d["b"]), flag(&d["m"]), flag(&d["o"]));
        }
        if has("sl") {
            return slice(self.make(&o["sl"]), flag(&d["m"]), flag(&d["o"]));
        }
        if has("arr") {
            let sizes = d["sizes"].as_array().map(|sizes| {
                sizes
                    .iter()
                    .map(|s| match s.as_str() {
                        Some("_") => ArraySize::Inferred,
                        Some("!") => ArraySize::Null,
                        Some("?") => ArraySize::Prefix,
                        _ => ArraySize::Fixed(s.as_f64().unwrap()),
                    })
                    .collect()
            });
            return array(self.make(&o["arr"]), sizes);
        }
        if has("tup") {
            return tuple(self.fields(&o["tup"]));
        }
        if has("fn") {
            return func(self.fields(&o["fn"][0]), self.fields(&o["fn"][1]));
        }
        if has("int") {
            return comptime_int(string(&o["int"]).parse().unwrap(), d["bits"].as_bool().unwrap_or(false));
        }
        if has("float") {
            return comptime_float(o["float"].as_f64().unwrap());
        }
        if has("list") {
            return comptime_list(list(&o["list"]).iter().map(|e| self.make(e)).collect());
        }
        if has("lit") {
            return comptime_array_literal(self.make(&o["lit"]), o["count"].as_f64().unwrap());
        }
        if has("named") {
            return named(string(&o["named"]), self.make(&o["ty"]));
        }
        if has("host") {
            return host_ref(string(&o["host"]), flag(&d["o"]));
        }
        if has("enum") {
            let variants = list(&o["enum"]).iter().map(|v| variant(string(&v[0]), if v[1].is_null() { None } else { Some(self.fields(&v[1])) })).collect();
            return enum_type(variants, d["name"].as_str());
        }
        if has("ref") {
            let name = string(&o["ref"]);
            let reference = forward_ref(name);
            match self.defined.get(name) {
                Some(to) => reference.as_forward_ref().unwrap().set_target(to.clone()),
                None => self.refs.entry(name.to_string()).or_default().push(reference.clone()),
            }
            return reference;
        }
        if has("use") {
            return self.defined[string(&o["use"])].clone();
        }
        panic!("no type: {d}");
    }
}

fn build(fixture: &Value) -> (Vec<Ty>, Vec<Ty>) {
    let mut b = Builder { defined: HashMap::new(), refs: HashMap::new() };
    for def in list(&fixture["defs"]) {
        let name = string(&def[0]);
        let ty = named(name, b.make(&def[1]));
        b.defined.insert(name.to_string(), ty.clone());
        for reference in b.refs.remove(name).unwrap_or_default() {
            reference.as_forward_ref().unwrap().set_target(ty.clone());
        }
    }
    let types = list(&fixture["types"]).iter().map(|d| b.make(d)).collect();
    let cuts = list(&fixture["cutTypes"]).iter().map(|d| b.make(d)).collect();
    (types, cuts)
}

fn text(t: Option<Ty>) -> Value {
    t.map_or(Value::Null, |t| json!(type_to_string(&t)))
}
fn num(n: Option<f64>) -> Value {
    n.map_or(Value::Null, |n| json!(js_number(n)))
}
const COMPACT: TypeTextOpts = TypeTextOpts { compact: true };

fn types_fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/types.json")).unwrap()
}

#[test]
fn each_type_is_what_typescript_makes_of_it() {
    let fixture = types_fixture();
    let (built, _) = build(&fixture);
    let mut report = Report::new("types, one by one");
    for (i, (t, want)) in built.iter().zip(list(&fixture["each"])).enumerate() {
        let at = |what: &str| format!("#{i} {} {what}", fixture["types"][i]);
        let mut eq = |what: &str, got: Value| report.eq(&at(what), got, &want[what]);
        let u = unwrap(t);
        eq("kind", json!(t.kind()));
        eq("text", json!(type_to_string(t)));
        eq("compact", json!(type_to_string_with(t, COMPACT)));
        eq("unwrapped", json!(type_to_string_with(&u, COMPACT)));
        eq("cut", json!(type_to_string_with(&unwrap_to_cut(t), COMPACT)));
        eq("key", canonical_key(t).map_or_else(|e| json!({ "error": e }), |k| json!(k)));
        eq("size", num(byte_size(t)));
        eq("registers", num(Some(type_registers(t, None))));
        eq("hosts", num(Some(host_registers(t))));
        eq("parts", num(Some(type_parts(t, None, false))));
        eq("partsByValue", num(Some(type_parts(t, Some(&mut TyMap::new()), true))));
        let many = type_registers(t, None);
        eq("wasm", tried(|| if many > 5000.0 { json!(format!("{} values", js_number(many))) } else { json!(wasm_types(t).join(" ")) }));
        eq(
            "memory",
            tried(|| {
                if many > 5000.0 {
                    return json!(format!("{} values", js_number(many)));
                }
                memory_parts(t).map_or(Value::Null, |parts| json!(parts.iter().map(|p| format!("{}:{}", js_number(p.offset), type_to_string(&p.ty))).collect::<Vec<_>>()))
            }),
        );
        eq("is", json!(bits01(&[is_integer(t), is_signed(t), is_unsigned(t), is_float(t), is_numeric(t), is_bool(t), is_comptime(t), is_optional(t), is_row_array(t)])));
        eq("bits", json!(int_bit_width(t)));
        eq("primitiveSize", json!(primitive_byte_size(t)));
        eq("arrayLength", num(array_length(t)));
        eq("defaultArray", text(default_array_type(t)));
        eq("optionalOf", text(Some(optional_of(t))));
        eq("unwrapOptional", text(Some(unwrap_optional(t))));
        eq("tableRow", text(table_row(t)));
        eq("framedArray", text(framed_array(t)));
        eq("pointeeArray", text(pointee_array(t)));
        eq("hostIn", text(host_in(t)));
        eq("plainHostIn", text(plain_host_in(t)));
        eq("enumIn", enum_in(t).map_or(Value::Null, |e| json!(enum_text(e.as_enum().unwrap(), TypeTextOpts::default()))));
        let keys = [
            FieldKey::Name("ptr"),
            FieldKey::Name("len"),
            FieldKey::Name("x"),
            FieldKey::Name("y"),
            FieldKey::Name("n"),
            FieldKey::Name("value"),
            FieldKey::Name("b"),
            FieldKey::Name("d"),
            FieldKey::Index(0),
            FieldKey::Index(1),
            FieldKey::Index(2),
            FieldKey::Index(3),
        ];
        // (String(null) joined is "null"; num() of nothing is written "" by join)
        eq("offsets", json!(keys.iter().map(|k| field_byte_offset(t, *k).map_or(String::new(), js_number)).collect::<Vec<_>>().join(" ")));
        if let Some(a) = u.as_array() {
            let framing = a.sizes.as_deref().unwrap_or(&[]).iter().map(|s| is_framing(*s)).collect::<Vec<_>>();
            eq("array", json!([is_value_array(a), is_fixed_sizes(&a.sizes), num(total_elements(&a.sizes)), bits01(&framing)]));
        }
        if let Some(e) = u.as_enum() {
            eq(
                "enum",
                tried(|| {
                    let layout = enum_layout(e);
                    json!({
                        "layout": layout.map(|l| json!([type_to_string(&l.tag), l.tag_bytes, js_number(l.size)])),
                        "slots": enum_slots(e).join(" "),
                        "text": enum_text(e, TypeTextOpts::default()),
                        "compact": enum_text(e, COMPACT),
                        "variants": e.variants.iter().take(8).enumerate().map(|(k, v)| json!([
                            variant_to_string(v, TypeTextOpts::default()),
                            variant_to_string(v, COMPACT),
                            variant_signature(v, "E"),
                            variant_values(v).join(" "),
                            type_to_string(&variant_struct(e, k)),
                        ])).collect::<Vec<_>>(),
                    })
                }),
            );
        }
    }
    report.done();
}

#[test]
fn each_pair_of_types_is_equal_and_assigns_as_in_typescript() {
    let fixture = types_fixture();
    let (built, _) = build(&fixture);
    let mut report = Report::new("types, pair by pair");
    let code = |r: AssignResult| match r {
        AssignResult::Incompatible => "--".to_string(),
        AssignResult::Compatible { lossiness, reinterpret } => format!("{}{}", if lossiness == Lossiness::Lossless { 'L' } else { 'Y' }, if reinterpret { 1 } else { 0 }),
    };
    let mut apart: Vec<Value> = Vec::new();
    for (i, a) in built.iter().enumerate() {
        let at = |what: &str, j: usize| format!("{what} #{i} {} and #{j} {}", type_to_string(a), type_to_string(&built[j]));
        let equal = string(&fixture["equal"][i]).as_bytes();
        let assign = string(&fixture["assign"][i]);
        let assignable = string(&fixture["assignable"][i]).as_bytes();
        for (j, b) in built.iter().enumerate() {
            report.eq(&at("equal", j), json!(type_equals(a, b)), &json!(equal[j] == b'1'));
            report.eq(&at("assign to", j), json!(code(type_assign_result(a, b))), &json!(&assign[j * 2..j * 2 + 2]));
            report.eq(&at("assignable to", j), json!(type_assignable(a, b)), &json!(assignable[j] == b'1'));
            let (sa, sb) = shown_apart(a, b);
            if sa != type_to_string(a) || sb != type_to_string(b) {
                apart.push(json!([i, j, sa, sb]));
            }
        }
    }
    report.eq("shown apart", json!(apart), &fixture["apart"]);
    report.done();
}

#[test]
fn counts_share_a_memo_and_cut_a_type_that_holds_itself() {
    let fixture = types_fixture();
    let (built, cuts) = build(&fixture);
    let mut report = Report::new("counts");
    let mut memo = TyMap::new();
    let mut counted = TyMap::new();
    for (i, t) in built.iter().enumerate() {
        let got = json!([js_number(type_registers(t, Some(&mut memo))), js_number(type_parts(t, Some(&mut counted), false)), js_number(type_parts(t, Some(&mut counted), true))]);
        report.eq(&format!("shared #{i} {}", type_to_string(t)), got, &fixture["shared"][i]);
    }
    for (i, t) in cuts.iter().enumerate() {
        let got = json!([
            type_to_string(t),
            canonical_key(t).unwrap(),
            js_number(type_registers(t, None)),
            js_number(host_registers(t)),
            js_number(type_parts(t, None, false)),
            js_number(type_parts(t, None, true)),
            text(host_in(t)),
            text(enum_in(t)),
        ]);
        report.eq(&format!("cut #{i}"), got, &fixture["cuts"][i]);
    }
    report.done();
}

#[test]
fn primitives_convert_and_hold_numbers_as_in_typescript() {
    let fixture = types_fixture();
    let mut report = Report::new("primitives");
    report.eq("names", json!(PRIMITIVE_NAMES), &fixture["names"]);
    report.eq("names of the enum", json!(PRIMITIVES.iter().map(|p| p.as_str()).collect::<Vec<_>>()), &fixture["names"]);
    for (i, from) in PRIMITIVES.iter().enumerate() {
        let row = PRIMITIVES
            .iter()
            .map(|to| {
                let kind = if is_widening_conversion(*from, *to) {
                    'w'
                } else if is_narrowing_conversion(*from, *to) {
                    'n'
                } else {
                    '-'
                };
                format!("{kind}{}", if is_float_int_conversion(*from, *to) { 'f' } else { '-' })
            })
            .collect::<Vec<_>>()
            .join(" ");
        report.eq(&format!("conversions from {from}"), json!(row), &fixture["conversions"][i]);
    }
    let mut targets: Vec<PrimitiveRT> = PRIMITIVES.iter().map(|name| PrimitiveRT { name: *name, max: None }).collect();
    targets.push(PrimitiveRT { name: PrimitiveName::U8, max: Some(16.0) });
    targets.push(PrimitiveRT { name: PrimitiveName::U32, max: Some(0.0) });
    targets.push(PrimitiveRT { name: PrimitiveName::U64, max: Some(256.0) });
    for (i, value) in list(&fixture["ints"]).iter().enumerate() {
        let value: BigInt = string(value).parse().unwrap();
        let row = bits01(&targets.iter().map(|p| comptime_int_fits(&value, p)).collect::<Vec<_>>());
        report.eq(&format!("fits {value}"), json!(row), &fixture["fits"][i]);
    }
    for row in list(&fixture["slots"]) {
        let (from, to) = (string(&row[0]), string(&row[1]));
        let got = tried(|| {
            let c = slot_conversion(from, to);
            json!({ "into": c.into, "out": c.out })
        });
        report.eq(&format!("slot {from} to {to}"), got, &row[2]);
    }
    for row in list(&fixture["watSafe"]) {
        report.eq(&format!("watSafe {}", row[0]), json!(wat_safe(string(&row[0]))), &row[1]);
    }
    let limits = [MAX_TYPE_PARTS, MAX_PARAM_REGISTERS, MAX_RESULT_REGISTERS, MAX_FUNCTION_REGISTERS, MAX_MODULE_GLOBALS, MAX_MODULE_IMPORTS, MAX_MODULE_EXPORTS];
    report.eq("limits", json!(limits.iter().map(|n| *n as u64).collect::<Vec<_>>()), &fixture["limits"]);
    report.done();
}

#[test]
fn a_type_given_back_is_the_one_given() {
    let fixture = types_fixture();
    let (built, _) = build(&fixture);
    for t in &built {
        // unwrap() of what has no name is the type itself, and what is not
        // optional is its own optional_of where it cannot be optional
        if !matches!(t.kind(), "named" | "forward_ref") {
            assert!(Rc::ptr_eq(&unwrap(t), t));
            assert!(Rc::ptr_eq(&unwrap_to_cut(t), t));
        }
        if !is_optional(t) {
            assert!(Rc::ptr_eq(&unwrap_optional(t), t));
        }
        if !matches!(unwrap(t).kind(), "pointer" | "slice" | "host") {
            assert!(Rc::ptr_eq(&optional_of(t), t));
        }
        assert!(type_equals(t, t));
    }
}

// === utils ===

fn utils_fixture() -> Value {
    serde_json::from_str(include_str!("fixtures/utils.json")).unwrap()
}

#[test]
fn numbers_are_written_as_javascript_writes_them() {
    let fixture = utils_fixture();
    let mut report = Report::new("js_number");
    for row in list(&fixture["jsNumber"]) {
        report.eq(string(&row[0]), json!(js_number(f64_of_bits(&row[0]))), &row[1]);
    }
    assert!(report.checked > 5000);
    report.done();
}

#[test]
fn decimals_round_to_the_f32_typescript_finds() {
    let fixture = utils_fixture();
    let mut report = Report::new("decimal_f32");
    let mut found = 0;
    for row in list(&fixture["decimalF32"]) {
        let got = decimal_f32(string(&row[0]));
        found += got.is_some() as usize;
        report.eq(string(&row[0]), got.map_or(Value::Null, |x| json!(bits_of(x))), &row[1]);
    }
    assert!(found > 100);
    report.done();
}

#[test]
fn integers_and_floats_are_serialized_as_in_typescript() {
    let fixture = utils_fixture();
    let mut report = Report::new("serialization");
    let hex = |bytes: Option<Vec<u8>>| bytes.map_or(Value::Null, |b| json!(bytes_to_hex(&b)));
    let types: Vec<&str> = list(&fixture["intTypes"]).iter().map(string).collect();
    for row in list(&fixture["serializeInt"]) {
        let value: BigInt = string(&row[0]).parse().unwrap();
        report.eq(&format!("Number({value})"), json!(bits_of(bigint_to_number(&value))), &row[1]);
        report.eq(&format!("asUintN(64, {value})"), json!(bigint_low_u64(&value).to_string()), &row[2]);
        report.eq(&format!("bigint_text({value})"), json!(bigint_text(&value)), &row[0]);
        let got: Vec<Value> = types.iter().map(|t| hex(serialize_int(&value, t))).collect();
        report.eq(&format!("serialize_int({value})"), json!(got), &row[3]);
    }
    for row in list(&fixture["serializeFloat"]) {
        let x = f64_of_bits(&row[0]);
        let got = json!([
            row[0],
            hex(serialize_float(x, "f32")),
            hex(serialize_float(x, "f64")),
            hex(Some(serialize_f64(x))),
            hex(serialize_float(x, "i32")),
            bits_of(f32_of(x, None)),
            bits_of(f32_of(x, Some(2.5))),
        ]);
        // (A NaN's f32 is a NaN: its bits are JavaScript's one NaN in the fixture.)
        if x.is_nan() {
            assert!(f32_of(x, None).is_nan());
            report.eq(&format!("serialize_float({x})"), json!(got.as_array().unwrap()[..5]), &json!(row.as_array().unwrap()[..5]));
            continue;
        }
        report.eq(&format!("serialize_float({x})"), got, row);
    }
    for row in list(&fixture["toInt32"]) {
        let x = f64_of_bits(&row[0]);
        report.eq(&format!("to_int32({x})"), json!([row[0], to_int32(x), to_uint32(x), bytes_to_hex(&serialize_i32(x))]), row);
    }
    for row in list(&fixture["leb128"]) {
        let n = row[0].as_u64().unwrap() as u32;
        let bytes = encode_leb128(n);
        let back = decode_leb128(&bytes, 0);
        report.eq(&format!("leb128({n})"), json!([n, bytes_to_hex(&bytes), back.value, back.bytes_read]), row);
    }
    for row in list(&fixture["decode"]) {
        let back = decode_leb128(&hex_to_bytes(string(&row[0])), row[1].as_u64().unwrap() as usize);
        report.eq(&format!("decode_leb128({}, {})", row[0], row[1]), json!([row[0], row[1], back.value, back.bytes_read]), row);
    }
    for row in list(&fixture["hexToBytes"]) {
        report.eq(&format!("hex_to_bytes({})", row[0]), json!(bytes_to_hex(&hex_to_bytes(string(&row[0])))), &row[1]);
    }
    report.done();
}

// === wide-int ===

#[test]
fn wide_integer_helpers_are_the_wat_typescript_writes() {
    let fixture: Value = serde_json::from_str(include_str!("fixtures/wide_int.json")).unwrap();
    let mut report = Report::new("wide_helpers_for");
    for row in list(&fixture) {
        let wat = string(&row[0]);
        let got = wide_helpers_for(wat);
        let want = list(&row[1]);
        report.eq(&format!("{} helpers for {:.60}", want.len(), wat), json!(got.len()), &json!(want.len()));
        for (def, want) in got.iter().zip(want) {
            report.eq(&format!("{:.40}", def), json!(def), want);
        }
    }
    report.done();
}
