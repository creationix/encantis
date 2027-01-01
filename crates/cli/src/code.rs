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

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether the first functions of two modules are the same.
    fn alike(a: &str, b: &str) -> bool {
        let [a, b] = [a, b].map(|text| wat::parse_str(format!("(module {text})")).unwrap());
        same((&a, &functions(&a).unwrap()[0]), (&b, &functions(&b).unwrap()[0]))
    }

    // The two that are compared for a map are always the same. Were they
    // not, the places of the one would be wrong in the other without a word.
    #[test]
    fn functions_are_the_same_by_what_their_instructions_are() {
        let add = "(func (param i32 i32) (result i32) (local i32) local.get 0 local.get 1 i32.add)";
        assert!(alike(add, add));
        // Of the same length: another instruction, another number in one,
        // and another local
        for (one, other) in [("i32.add", "i32.sub"), ("get 1", "get 2"), ("(local i32)", "(local f32)")] {
            assert!(!alike(add, &add.replace(one, other)), "{other}");
        }
        assert!(!alike(add, &add.replace("i32.add", "i32.add nop")));
        // A type has another number in another module
        let call = |types: &str, n: u32| format!("{types} (type $t (func)) (table 1 funcref) (func i32.const {n} call_indirect (type $t))");
        assert!(alike(&call("", 0), &call("(type (func (param i64)))", 0)));
        assert!(!alike(&call("", 0), &call("", 1)));
    }
}
