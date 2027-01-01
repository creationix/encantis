//! A wasm module as a tree: what lowering makes of a checked program, and
//! what is written as a binary (`emit`) or as text (`wat`). An instruction
//! holds its operands, as folded WAT does; a label is a name, and its depth is
//! worked out where the binary is written.

pub mod emit;
pub mod wat;

use crate::sema::hir::Blame;
pub use crate::sema::types::ValType;
use crate::sema::whole::Whole;
use crate::span::Span;

#[derive(Debug, Default)]
pub struct Module {
    pub memory: Option<Memory>,
    pub imports: Vec<Import>,
    pub funcs: Vec<Func>,
    pub globals: Vec<Global>,
    pub exports: Vec<Export>,
    /// The data segments, in the order of their addresses
    pub data: Vec<Data>,
    /// Of a test build: what its runner says of it, which is no part of
    /// its bytes
    pub report: Report,
    /// Of a module that is lowered for a source map (`Instr::At`): where
    /// each of its functions is declared, none for one the compiler adds
    pub declared: Vec<Option<u32>>,
}

/// What the runner of a test build needs to say what failed (reference
/// 12.5): the tests by the names they are exported under, with their names
/// as they are written, and what each negative number given to
/// `test.__assert_fail` stands for, the first for -1.
#[derive(Debug, Default)]
pub struct Report {
    pub tests: Vec<(String, String)>,
    pub sites: Vec<Site>,
}

impl Report {
    /// The name of the test of an export, as it is written.
    pub fn title<'a>(&'a self, export: &'a str) -> &'a str {
        self.tests.iter().find(|(name, _)| name == export).map_or(export, |(_, title)| title)
    }
}

/// A place where a test build checks what the program is trusted with.
#[derive(Debug, Clone, PartialEq)]
pub struct Site {
    /// Where it is in the source
    pub offset: u32,
    pub fault: Fault,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Fault {
    /// A plain pointer of a global declared with no value is read before
    /// it is set: the global, or the part of it
    Unset(String),
    /// A cast is not true: its type, and the bound its value is not
    /// below, or none where the value is 0
    Cast { ty: String, below: Option<Whole> },
    /// What the compiler took to be so is not (`claims`): what it was, and
    /// whose word it was
    Claim { said: Said, blame: Blame },
}

impl Fault {
    /// What is wrong, as the runner says it. `with`: the value a claim is
    /// false of, and what it was held to, which `__claim_false` is given.
    pub fn said(&self, with: (i64, i64)) -> String {
        match self {
            Fault::Unset(name) => format!("'{name}' is read before it is set"),
            Fault::Cast { ty, below: None } => format!("the cast to {ty} is not true: the value is 0"),
            Fault::Cast { ty, below: Some(bound) } => format!("the cast to {ty} is not true: the value is {bound} or more"),
            Fault::Claim { said, blame } => {
                let whose = match blame {
                    Blame::Proof => "wrong proof",
                    Blame::Memory => "memory holds what its type does not",
                    Blame::Host => "the host gave what the type does not hold",
                };
                format!("{whose}: {}", said.of(with.0, with.1))
            }
        }
    }
}

/// What was said of a value that turned out not to be so.
#[derive(Debug, Clone, PartialEq)]
pub enum Said {
    /// It is of the type: `held` in such a register, as a number with a
    /// sign or none
    Holds { ty: String, held: ValType, signed: bool },
    /// It is the number
    Is { number: i128, held: ValType, signed: bool },
    /// It is what is written here, or no value of the type: an integer of
    /// several registers, of which the lowest is told
    Wide(String),
    /// The index is below the length
    Index,
    /// The start of a range is at most its end
    Start,
    /// The end of a range is at most the length
    End,
    /// As many elements are copied as the range has
    Count,
    /// So many elements are a number of bytes that 32 bits count
    Bytes,
    /// An optional that is known to be there is not none
    There,
    /// The tag of an enum is of the variant, or of one of so many
    Tag(String),
    /// The view has as many elements of `to` bytes as so many of `from`
    /// bytes hold whole
    Viewed { from: u64, to: u64 },
    /// So many elements are not zero from an address on, and the next is
    Ended,
    /// The data at an address is laid out as it is read, or holds what is
    /// `stored` there
    Laid { ty: String, laid: String, bytes: u64, stored: bool },
}

/// The number that the bits of a register are.
pub fn number(bits: i64, held: ValType, signed: bool) -> i128 {
    match (held, signed) {
        (ValType::I64, true) => bits.into(),
        (ValType::I64, false) => i128::from(bits as u64),
        (_, true) => i128::from(bits as i32),
        (_, false) => i128::from(bits as u32),
    }
}

impl Said {
    /// What is wrong with a value, which was held to `bound`: both are the
    /// registers' bits, in 64.
    pub fn of(&self, value: i64, bound: i64) -> String {
        match self {
            Said::Holds { ty, held, signed } => format!("the value {} is no {ty}", number(value, *held, *signed)),
            Said::Wide(what) => format!("the value whose low 64 bits are {} is {what}", value as u64),
            Said::Is { number: known, held, signed } => format!("the value {} is not {known}", number(value, *held, *signed)),
            Said::Index => format!("the index {value} is not below {bound}"),
            Said::Start => format!("the start {value} of the range is past its end {bound}"),
            Said::End => format!("the end {value} of the range is past the length {bound}"),
            Said::Count => format!("the range has {value} elements, and {bound} are copied into it"),
            Said::There => "what is known to be there is none".to_string(),
            Said::Tag(of) => format!("the tag {value} is not {of}"),
            Said::Viewed { from, to } => {
                format!("the view has {value} elements of {to} bytes, and is of {bound} elements of {from}")
            }
            Said::Ended => format!("the first zero from address {bound} on is not after {value} elements"),
            Said::Laid { ty, laid, bytes, stored } => {
                let plural = if *bytes == 1 { "" } else { "s" };
                let used = if *stored { format!("has no place for the {ty} stored there") } else { format!("is read as a {ty}") };
                format!("data of {bytes} byte{plural} laid out as {laid} {used}")
            }
            Said::Bytes => format!("{value} elements are more bytes than 32 bits count, which {bound} are at most"),
        }
    }
}

/// Bytes that are in memory when the module starts, from `offset` on.
#[derive(Debug)]
pub struct Data {
    pub offset: u32,
    pub bytes: Vec<u8>,
}

#[derive(Debug)]
pub struct Memory {
    pub pages: u32,
    pub export: Option<String>,
}

/// What the host gives under a name (reference 7.1). Imported functions
/// come first in the module's numbering of functions, and imported globals
/// in that of its globals.
#[derive(Debug)]
pub struct Import {
    pub module: String,
    pub name: String,
    pub what: Imported,
}

#[derive(Debug)]
pub enum Imported {
    Func {
        name: String,
        params: Vec<(String, ValType)>,
        results: Vec<ValType>,
    },
    /// The host's, given once: the module only reads it
    Global {
        name: String,
        ty: ValType,
    },
}

#[derive(Debug)]
pub struct Func {
    pub name: String,
    pub params: Vec<(String, ValType)>,
    pub results: Vec<ValType>,
    pub locals: Vec<(String, ValType)>,
    pub body: Vec<Instr>,
}

#[derive(Debug)]
pub struct Global {
    pub name: String,
    pub ty: ValType,
    pub mutable: bool,
    pub init: Instr,
}

#[derive(Debug)]
pub struct Export {
    pub name: String,
    pub kind: ExportKind,
}

#[derive(Clone, Copy, Debug)]
pub enum ExportKind {
    /// By the function's number, imports included
    Func(u32),
    /// By the global's, imports included
    Global(u32),
}

/// A label's name, as the WAT shows it, without the `$`.
pub type Label = String;

#[derive(Clone, Debug, PartialEq)]
pub enum Instr {
    I32Const(i32),
    I64Const(i64),
    F32Const(f32),
    F64Const(f64),
    LocalGet(u32),
    LocalSet(u32, Box<Instr>),
    /// `local.set` of the value the instruction before it left: a result
    /// of a call that gives back several
    LocalTake(u32),
    LocalTee(u32, Box<Instr>),
    GlobalGet(u32),
    GlobalSet(u32, Box<Instr>),
    /// `global.set` of the value the instruction before it left
    GlobalTake(u32),
    /// A numeric instruction with its operands. With none written, its
    /// operands are what the instructions before it left.
    Op(Op, Vec<Instr>),
    Call(u32, Vec<Instr>),
    /// A load or a store, `offset` bytes on from its address, with its
    /// operands: the address, and for a store the value. With none
    /// written, they are what the instructions before it left.
    Mem(MemOp, u32, Vec<Instr>),
    /// `memory.copy` of (to, from, bytes), `memory.fill` of (to, byte, bytes)
    Bulk(BulkOp, Vec<Instr>),
    /// Drops what the instruction before it left
    Drop,
    Block {
        label: Label,
        /// The values it leaves: one for each register of its value
        result: Vec<ValType>,
        body: Vec<Instr>,
    },
    /// Instructions side by side that are one expression: the body of a
    /// call put in, which no branch leaves. No instruction of its own. It
    /// leaves as many values as the function has results.
    Seq(u32, Vec<Instr>),
    /// Instructions side by side that are several expressions: what an
    /// `if let` holds before its `if`, and then the `if`. No instruction
    /// of its own. It leaves one value, and is no one instruction for it:
    /// what it is a part of takes its parts from the stack, and an
    /// operator on it is kept whole.
    Beside(Vec<Instr>),
    Loop {
        label: Label,
        /// What it gives where it is a value: a count computed again
        result: Vec<ValType>,
        body: Vec<Instr>,
    },
    If {
        label: Option<Label>,
        result: Vec<ValType>,
        cond: Box<Instr>,
        then: Vec<Instr>,
        otherwise: Vec<Instr>,
    },
    /// Tests tried in turn, the first that holds giving its `then`: `if`s
    /// each in the `else` of the one before, and `otherwise` in the last
    /// one's. It is one instruction with its tests in a row, so that a
    /// chain of any length is no deeper a tree than a chain of two.
    Chain {
        result: Vec<ValType>,
        arms: Vec<(Instr, Vec<Instr>)>,
        otherwise: Vec<Instr>,
    },
    Br(Label),
    BrIf(Label, Box<Instr>),
    /// How many pages of 64 KiB the memory has now
    MemorySize,
    /// Returns what the instructions before it left
    Return,
    Unreachable,
    /// An instruction, and the place in the source that it is for, and all
    /// that is in it but what has a place of its own. No instruction of its
    /// own, and only in a module that is lowered for a source map, of which
    /// nothing else is made: what looks at the shape of code looks past it
    /// (`bare`).
    At(Mark, Box<Instr>),
}

/// A place in the source, as lowering says it (`places` finds it).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    /// Where a statement starts, or a condition, a deferred call or the
    /// value that a block gives
    Statement(u32),
    /// What an expression is from: its operator, where it is written in the
    /// middle of it, and else where it starts (`places`)
    Expr(Span),
    /// The same of one that a cast or a `??` may have left as it is: of
    /// what is in that
    Within(Span),
    /// The same of a call, which also a name after a dot may have left so:
    /// `f().ptr`
    Call(Span),
    /// What comes after an operand that ends here
    After(u32),
}

macro_rules! ops {
    ($($name:ident $text:literal),* $(,)?) => {
        /// The numeric instructions, under wasm's names.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Op { $($name),* }
        impl Op {
            pub fn text(self) -> &'static str {
                match self { $(Op::$name => $text),* }
            }
            pub(crate) fn instruction(self) -> wasm_encoder::Instruction<'static> {
                match self { $(Op::$name => wasm_encoder::Instruction::$name),* }
            }
        }
    };
}

ops! {
    I32Add "i32.add", I32Sub "i32.sub", I32Mul "i32.mul", I32DivS "i32.div_s", I32DivU "i32.div_u",
    I32RemS "i32.rem_s", I32RemU "i32.rem_u", I32And "i32.and", I32Or "i32.or", I32Xor "i32.xor",
    I32Shl "i32.shl", I32ShrS "i32.shr_s", I32ShrU "i32.shr_u", I32Rotl "i32.rotl", I32Rotr "i32.rotr",
    I32Eq "i32.eq", I32Ne "i32.ne", I32LtS "i32.lt_s", I32LtU "i32.lt_u", I32GtS "i32.gt_s", I32GtU "i32.gt_u",
    I32LeS "i32.le_s", I32LeU "i32.le_u", I32GeS "i32.ge_s", I32GeU "i32.ge_u",
    I32Eqz "i32.eqz", I32Clz "i32.clz", I32Ctz "i32.ctz", I32Popcnt "i32.popcnt",
    I64Add "i64.add", I64Sub "i64.sub", I64Mul "i64.mul", I64DivS "i64.div_s", I64DivU "i64.div_u",
    I64RemS "i64.rem_s", I64RemU "i64.rem_u", I64And "i64.and", I64Or "i64.or", I64Xor "i64.xor",
    I64Shl "i64.shl", I64ShrS "i64.shr_s", I64ShrU "i64.shr_u", I64Rotl "i64.rotl", I64Rotr "i64.rotr",
    I64Eq "i64.eq", I64Ne "i64.ne", I64LtS "i64.lt_s", I64LtU "i64.lt_u", I64GtS "i64.gt_s", I64GtU "i64.gt_u",
    I64LeS "i64.le_s", I64LeU "i64.le_u", I64GeS "i64.ge_s", I64GeU "i64.ge_u",
    I64Eqz "i64.eqz", I64Clz "i64.clz", I64Ctz "i64.ctz", I64Popcnt "i64.popcnt",
    F32Add "f32.add", F32Sub "f32.sub", F32Mul "f32.mul", F32Div "f32.div",
    F32Eq "f32.eq", F32Ne "f32.ne", F32Lt "f32.lt", F32Gt "f32.gt", F32Le "f32.le", F32Ge "f32.ge",
    F32Neg "f32.neg", F32Abs "f32.abs", F32Sqrt "f32.sqrt", F32Ceil "f32.ceil", F32Floor "f32.floor",
    F32Trunc "f32.trunc", F32Nearest "f32.nearest", F32Min "f32.min", F32Max "f32.max", F32Copysign "f32.copysign",
    F64Add "f64.add", F64Sub "f64.sub", F64Mul "f64.mul", F64Div "f64.div",
    F64Eq "f64.eq", F64Ne "f64.ne", F64Lt "f64.lt", F64Gt "f64.gt", F64Le "f64.le", F64Ge "f64.ge",
    F64Neg "f64.neg", F64Abs "f64.abs", F64Sqrt "f64.sqrt", F64Ceil "f64.ceil", F64Floor "f64.floor",
    F64Trunc "f64.trunc", F64Nearest "f64.nearest", F64Min "f64.min", F64Max "f64.max", F64Copysign "f64.copysign",
    I32WrapI64 "i32.wrap_i64", I64ExtendI32S "i64.extend_i32_s", I64ExtendI32U "i64.extend_i32_u",
    I32Extend8S "i32.extend8_s", I32Extend16S "i32.extend16_s",
    I64Extend8S "i64.extend8_s", I64Extend16S "i64.extend16_s", I64Extend32S "i64.extend32_s",
    F32ConvertI32S "f32.convert_i32_s", F32ConvertI32U "f32.convert_i32_u",
    F32ConvertI64S "f32.convert_i64_s", F32ConvertI64U "f32.convert_i64_u",
    F64ConvertI32S "f64.convert_i32_s", F64ConvertI32U "f64.convert_i32_u",
    F64ConvertI64S "f64.convert_i64_s", F64ConvertI64U "f64.convert_i64_u",
    F32DemoteF64 "f32.demote_f64", F64PromoteF32 "f64.promote_f32",
    I32TruncF32S "i32.trunc_f32_s", I32TruncF32U "i32.trunc_f32_u", I32TruncF64S "i32.trunc_f64_s", I32TruncF64U "i32.trunc_f64_u",
    I64TruncF32S "i64.trunc_f32_s", I64TruncF32U "i64.trunc_f32_u", I64TruncF64S "i64.trunc_f64_s", I64TruncF64U "i64.trunc_f64_u",
    I32TruncSatF32S "i32.trunc_sat_f32_s", I32TruncSatF32U "i32.trunc_sat_f32_u",
    I32TruncSatF64S "i32.trunc_sat_f64_s", I32TruncSatF64U "i32.trunc_sat_f64_u",
    I64TruncSatF32S "i64.trunc_sat_f32_s", I64TruncSatF32U "i64.trunc_sat_f32_u",
    I64TruncSatF64S "i64.trunc_sat_f64_s", I64TruncSatF64U "i64.trunc_sat_f64_u",
    Select "select",
    I32ReinterpretF32 "i32.reinterpret_f32", I64ReinterpretF64 "i64.reinterpret_f64",
    F32ReinterpretI32 "f32.reinterpret_i32", F64ReinterpretI64 "f64.reinterpret_i64",
}

/// The loads and stores, under wasm's names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MemOp {
    I32Load,
    I64Load,
    F32Load,
    F64Load,
    I32Load8S,
    I32Load8U,
    I32Load16S,
    I32Load16U,
    I64Load8S,
    I64Load8U,
    I64Load16S,
    I64Load16U,
    I64Load32S,
    I64Load32U,
    I32Store,
    I64Store,
    F32Store,
    F64Store,
    I32Store8,
    I32Store16,
    I64Store8,
    I64Store16,
    I64Store32,
}

impl MemOp {
    pub fn text(self) -> &'static str {
        match self {
            MemOp::I32Load => "i32.load",
            MemOp::I64Load => "i64.load",
            MemOp::F32Load => "f32.load",
            MemOp::F64Load => "f64.load",
            MemOp::I32Load8S => "i32.load8_s",
            MemOp::I32Load8U => "i32.load8_u",
            MemOp::I32Load16S => "i32.load16_s",
            MemOp::I32Load16U => "i32.load16_u",
            MemOp::I64Load8S => "i64.load8_s",
            MemOp::I64Load8U => "i64.load8_u",
            MemOp::I64Load16S => "i64.load16_s",
            MemOp::I64Load16U => "i64.load16_u",
            MemOp::I64Load32S => "i64.load32_s",
            MemOp::I64Load32U => "i64.load32_u",
            MemOp::I32Store => "i32.store",
            MemOp::I64Store => "i64.store",
            MemOp::F32Store => "f32.store",
            MemOp::F64Store => "f64.store",
            MemOp::I32Store8 => "i32.store8",
            MemOp::I32Store16 => "i32.store16",
            MemOp::I64Store8 => "i64.store8",
            MemOp::I64Store16 => "i64.store16",
            MemOp::I64Store32 => "i64.store32",
        }
    }

    /// The bytes it reads or writes, as a power of two: its alignment.
    pub fn log2_bytes(self) -> u32 {
        match self {
            MemOp::I32Load8S | MemOp::I32Load8U | MemOp::I64Load8S | MemOp::I64Load8U | MemOp::I32Store8 | MemOp::I64Store8 => 0,
            MemOp::I32Load16S | MemOp::I32Load16U | MemOp::I64Load16S | MemOp::I64Load16U | MemOp::I32Store16 | MemOp::I64Store16 => 1,
            MemOp::I32Load
            | MemOp::F32Load
            | MemOp::I64Load32S
            | MemOp::I64Load32U
            | MemOp::I32Store
            | MemOp::F32Store
            | MemOp::I64Store32 => 2,
            MemOp::I64Load | MemOp::F64Load | MemOp::I64Store | MemOp::F64Store => 3,
        }
    }

    pub fn is_store(self) -> bool {
        matches!(
            self,
            MemOp::I32Store
                | MemOp::I64Store
                | MemOp::F32Store
                | MemOp::F64Store
                | MemOp::I32Store8
                | MemOp::I32Store16
                | MemOp::I64Store8
                | MemOp::I64Store16
                | MemOp::I64Store32
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BulkOp {
    Copy,
    Fill,
}

impl Instr {
    pub fn load(op: MemOp, offset: u32, address: Instr) -> Instr {
        Instr::Mem(op, offset, vec![address])
    }
    pub fn store(op: MemOp, offset: u32, address: Instr, value: Instr) -> Instr {
        Instr::Mem(op, offset, vec![address, value])
    }
    pub fn op1(op: Op, a: Instr) -> Instr {
        Instr::Op(op, vec![a])
    }
    pub fn op2(op: Op, a: Instr, b: Instr) -> Instr {
        Instr::Op(op, vec![a, b])
    }
    /// `a` where `test` is not 0, `b` where it is. Both are computed.
    pub fn select(a: Instr, b: Instr, test: Instr) -> Instr {
        Instr::Op(Op::Select, vec![a, b, test])
    }
    /// The instruction without the places around it.
    pub fn bare(&self) -> &Instr {
        let mut bare = self;
        while let Instr::At(_, inner) = bare {
            bare = inner;
        }
        bare
    }
    pub fn bare_mut(&mut self) -> &mut Instr {
        match self {
            Instr::At(_, inner) => inner.bare_mut(),
            bare => bare,
        }
    }
    /// The same, and the places, the outermost first: `at` puts them around
    /// what is made of it.
    pub fn open(self) -> (Vec<Mark>, Instr) {
        let (mut marks, mut bare) = (Vec::new(), self);
        while let Instr::At(mark, inner) = bare {
            marks.push(mark);
            bare = *inner;
        }
        (marks, bare)
    }
    pub fn at(self, marks: &[Mark]) -> Instr {
        marks.iter().rev().fold(self, |inner, &mark| Instr::At(mark, Box::new(inner)))
    }
    /// A read of a local, a global or a constant: free to repeat.
    pub fn is_plain_read(&self) -> bool {
        matches!(
            self.bare(),
            Instr::LocalGet(_) | Instr::GlobalGet(_) | Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_)
        )
    }
    /// Calls `visit` on this instruction and every one inside it. (Not on a
    /// place, which is none.)
    pub fn walk(&self, visit: &mut dyn FnMut(&Instr)) {
        if !matches!(self, Instr::At(..)) {
            visit(self);
        }
        let all = |list: &[Instr], visit: &mut dyn FnMut(&Instr)| {
            for i in list {
                i.walk(visit);
            }
        };
        match self {
            Instr::LocalSet(_, a) | Instr::LocalTee(_, a) | Instr::GlobalSet(_, a) | Instr::BrIf(_, a) | Instr::At(_, a) => a.walk(visit),
            Instr::Op(_, args) | Instr::Call(_, args) | Instr::Mem(_, _, args) | Instr::Bulk(_, args) => all(args, visit),
            Instr::Block { body, .. } | Instr::Loop { body, .. } | Instr::Seq(_, body) | Instr::Beside(body) => all(body, visit),
            Instr::If { cond, then, otherwise, .. } => {
                cond.walk(visit);
                all(then, visit);
                all(otherwise, visit);
            }
            Instr::Chain { arms, otherwise, .. } => {
                for (cond, then) in arms {
                    cond.walk(visit);
                    all(then, visit);
                }
                all(otherwise, visit);
            }
            // (these hold no instruction)
            Instr::I32Const(_)
            | Instr::I64Const(_)
            | Instr::F32Const(_)
            | Instr::F64Const(_)
            | Instr::LocalGet(_)
            | Instr::LocalTake(_)
            | Instr::GlobalGet(_)
            | Instr::GlobalTake(_)
            | Instr::MemorySize
            | Instr::Drop
            | Instr::Br(_)
            | Instr::Return
            | Instr::Unreachable => {}
        }
    }
    /// Whether running it may go on elsewhere than after it: with a
    /// `return`, or a branch to a label around it. (A trap goes on nowhere.)
    pub fn leaves(&self) -> bool {
        fn any<'a>(code: &'a [Instr], own: &mut Vec<&'a str>) -> bool {
            code.iter().any(|i| leaves(i, own))
        }
        fn labelled<'a>(label: &'a str, code: &'a [Instr], own: &mut Vec<&'a str>) -> bool {
            own.push(label);
            let found = any(code, own);
            own.pop();
            found
        }
        fn leaves<'a>(i: &'a Instr, own: &mut Vec<&'a str>) -> bool {
            match i {
                Instr::Return => true,
                Instr::Br(label) => !own.contains(&&**label),
                Instr::BrIf(label, cond) => !own.contains(&&**label) || leaves(cond, own),
                Instr::LocalSet(_, a) | Instr::LocalTee(_, a) | Instr::GlobalSet(_, a) | Instr::At(_, a) => leaves(a, own),
                Instr::Op(_, args) | Instr::Call(_, args) | Instr::Mem(_, _, args) | Instr::Bulk(_, args) => any(args, own),
                Instr::Seq(_, body) | Instr::Beside(body) => any(body, own),
                Instr::Block { label, body, .. } | Instr::Loop { label, body, .. } => labelled(label, body, own),
                Instr::If { label, cond, then, otherwise, .. } => {
                    let label = label.as_deref().unwrap_or_default();
                    leaves(cond, own) || labelled(label, then, own) || labelled(label, otherwise, own)
                }
                Instr::Chain { arms, otherwise, .. } => {
                    arms.iter().any(|(cond, then)| leaves(cond, own) || any(then, own)) || any(otherwise, own)
                }
                Instr::I32Const(_) | Instr::I64Const(_) | Instr::F32Const(_) | Instr::F64Const(_) => false,
                Instr::LocalGet(_) | Instr::LocalTake(_) | Instr::GlobalGet(_) | Instr::GlobalTake(_) => false,
                Instr::MemorySize | Instr::Drop | Instr::Unreachable => false,
            }
        }
        leaves(self, &mut Vec::new())
    }

    /// Calls `visit` on this instruction and every one inside it, for it to
    /// put another in its place.
    pub fn walk_mut(&mut self, visit: &mut dyn FnMut(&mut Instr)) {
        if !matches!(self, Instr::At(..)) {
            visit(self);
        }
        self.parts_mut(&mut |part| part.walk_mut(visit));
    }

    /// Whether two pieces of code are the same, wherever in the source each
    /// part of them is from.
    pub fn is_same(&self, other: &Instr) -> bool {
        let all = |a: &[Instr], b: &[Instr]| a.len() == b.len() && a.iter().zip(b).all(|(a, b)| a.is_same(b));
        match (self.bare(), other.bare()) {
            (Instr::LocalSet(i, a), Instr::LocalSet(j, b))
            | (Instr::LocalTee(i, a), Instr::LocalTee(j, b))
            | (Instr::GlobalSet(i, a), Instr::GlobalSet(j, b)) => i == j && a.is_same(b),
            (Instr::BrIf(i, a), Instr::BrIf(j, b)) => i == j && a.is_same(b),
            (Instr::Op(i, a), Instr::Op(j, b)) => i == j && all(a, b),
            (Instr::Call(i, a), Instr::Call(j, b)) | (Instr::Seq(i, a), Instr::Seq(j, b)) => i == j && all(a, b),
            (Instr::Mem(i, at, a), Instr::Mem(j, there, b)) => (i, at) == (j, there) && all(a, b),
            (Instr::Bulk(i, a), Instr::Bulk(j, b)) => i == j && all(a, b),
            (Instr::Beside(a), Instr::Beside(b)) => all(a, b),
            (Instr::Block { label, result, body }, Instr::Block { label: l, result: r, body: b })
            | (Instr::Loop { label, result, body }, Instr::Loop { label: l, result: r, body: b }) => {
                (label, result) == (l, r) && all(body, b)
            }
            (Instr::If { label, result, cond, then, otherwise }, Instr::If { label: l, result: r, cond: c, then: t, otherwise: o }) => {
                (label, result) == (l, r) && cond.is_same(c) && all(then, t) && all(otherwise, o)
            }
            (Instr::Chain { result, arms, otherwise }, Instr::Chain { result: r, arms: others, otherwise: o }) => {
                let alike = arms.len() == others.len() && arms.iter().zip(others).all(|((a, then), (b, t))| a.is_same(b) && all(then, t));
                result == r && alike && all(otherwise, o)
            }
            // (a 0 is not a -0, and a NaN is the one it is)
            (Instr::F32Const(a), Instr::F32Const(b)) => a.to_bits() == b.to_bits(),
            (Instr::F64Const(a), Instr::F64Const(b)) => a.to_bits() == b.to_bits(),
            // (these hold no instruction)
            (a, b) => a == b,
        }
    }

    /// Calls `visit` on each instruction that this one holds.
    fn parts_mut(&mut self, visit: &mut dyn FnMut(&mut Instr)) {
        match self {
            Instr::LocalSet(_, a) | Instr::LocalTee(_, a) | Instr::GlobalSet(_, a) | Instr::BrIf(_, a) | Instr::At(_, a) => visit(a),
            Instr::Op(_, args) | Instr::Call(_, args) | Instr::Mem(_, _, args) | Instr::Bulk(_, args) => args.iter_mut().for_each(visit),
            Instr::Block { body, .. } | Instr::Loop { body, .. } | Instr::Seq(_, body) | Instr::Beside(body) => {
                body.iter_mut().for_each(visit)
            }
            Instr::If { cond, then, otherwise, .. } => {
                visit(cond);
                then.iter_mut().chain(otherwise).for_each(visit);
            }
            Instr::Chain { arms, otherwise, .. } => {
                for (cond, then) in arms {
                    visit(cond);
                    then.iter_mut().for_each(&mut *visit);
                }
                otherwise.iter_mut().for_each(visit);
            }
            // (these hold no instruction)
            Instr::I32Const(_)
            | Instr::I64Const(_)
            | Instr::F32Const(_)
            | Instr::F64Const(_)
            | Instr::LocalGet(_)
            | Instr::LocalTake(_)
            | Instr::GlobalGet(_)
            | Instr::GlobalTake(_)
            | Instr::MemorySize
            | Instr::Drop
            | Instr::Br(_)
            | Instr::Return
            | Instr::Unreachable => {}
        }
    }

    /// Gives each local the number `to` has for it.
    pub fn renumber(&mut self, to: &[u32]) {
        self.walk_mut(&mut |code| {
            if let Instr::LocalGet(n) | Instr::LocalTake(n) | Instr::LocalSet(n, _) | Instr::LocalTee(n, _) = code {
                *n = to[*n as usize];
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn code_is_the_same_wherever_it_is_from() {
        let at = |at: u32, code: Instr| Instr::At(Mark::Statement(at), Box::new(code));
        let choice = |place: u32, n: i32, x: f64| {
            let then = vec![at(place, Instr::I32Const(n)), Instr::Br("out".to_string())];
            let block = Instr::Block {
                label: "out".to_string(),
                result: vec![ValType::I32],
                body: vec![at(place, Instr::F64Const(x)), Instr::Drop],
            };
            let test = Instr::op1(Op::I32Eqz, at(place, Instr::LocalGet(0)));
            at(place, Instr::If { label: None, result: vec![ValType::I32], cond: Box::new(test), then, otherwise: vec![block] })
        };
        assert!(choice(1, 7, 0.0).is_same(&choice(2, 7, 0.0)));
        assert!(choice(1, 7, f64::NAN).is_same(choice(2, 7, f64::NAN).bare()));
        assert!(!choice(1, 7, 0.0).is_same(&choice(1, 8, 0.0)));
        assert!(!choice(1, 7, 0.0).is_same(&choice(1, 7, -0.0)));
        // One with more in it, of another kind, and with another number
        let sum = |parts: &[i32]| Instr::Seq(1, parts.iter().map(|n| Instr::I32Const(*n)).collect());
        assert!(sum(&[1, 2]).is_same(&sum(&[1, 2])) && !sum(&[1, 2]).is_same(&sum(&[1])));
        assert!(!sum(&[1]).is_same(&Instr::Beside(vec![Instr::I32Const(1)])));
        assert!(!Instr::LocalGet(0).is_same(&Instr::GlobalGet(0)) && !Instr::LocalGet(0).is_same(&Instr::LocalGet(1)));
    }
}
