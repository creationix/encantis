//! The functions of a module, in its bytes: where each lies, and where each
//! of its instructions does.

use wasmparser::{Operator, Parser, Payload};

pub struct Function {
    /// Where its locals are declared: after the count of its bytes
    pub start: usize,
    /// All of them, the `end` of the function last
    pub instructions: Vec<Instruction>,
}

#[derive(Clone, Copy)]
pub struct Instruction {
    /// Where its opcode is
    pub at: usize,
    pub end: usize,
    /// `else` and `end`, which have no line in a text
    pub closes: bool,
    /// `block`, `loop`, `if` and `call_indirect`, which may name a type by
    /// its number
    pub typed: bool,
}

impl Function {
    /// Its instructions, but `else` and `end`.
    pub fn named(&self) -> impl Iterator<Item = &Instruction> {
        self.instructions.iter().filter(|instruction| !instruction.closes)
    }
}

pub fn functions(wasm: &[u8]) -> Result<Vec<Function>, String> {
    let read = || -> wasmparser::Result<Vec<Function>> {
        let mut out = Vec::new();
        for payload in Parser::new(0).parse_all(wasm) {
            let Payload::CodeSectionEntry(body) = payload? else { continue };
            let mut operators = body.get_operators_reader()?;
            let mut instructions: Vec<Instruction> = Vec::new();
            while !operators.eof() {
                let at = operators.original_position() as usize;
                let operator = operators.read()?;
                let closes = matches!(operator, Operator::Else | Operator::End);
                let typed = matches!(
                    operator,
                    Operator::Block { .. } | Operator::Loop { .. } | Operator::If { .. } | Operator::CallIndirect { .. }
                );
                instructions.push(Instruction { at, end: operators.original_position() as usize, closes, typed });
            }
            out.push(Function { start: body.range().start as usize, instructions });
        }
        Ok(out)
    };
    read().map_err(|e| e.to_string())
}

/// Whether a function of one module and one of another are the same code,
/// instruction by instruction. Only the numbers of types may differ.
pub fn same((a, in_a): (&[u8], &Function), (b, in_b): (&[u8], &Function)) -> bool {
    let (p, q) = (&in_a.instructions, &in_b.instructions);
    // (what is before the first instruction is the locals)
    let locals = |bytes: &[u8], of: &Function| of.instructions.first().map(|first| bytes[of.start..first.at].to_vec());
    let same_one = |(i, j): (&Instruction, &Instruction)| match i.typed && j.typed {
        true => a[i.at] == b[j.at],
        false => a[i.at..i.end] == b[j.at..j.end],
    };
    p.len() == q.len() && locals(a, in_a) == locals(b, in_b) && p.iter().zip(q).all(same_one)
}
