//! The functions of a module, in its bytes: where each lies, and where each
//! of its instructions does.

use wasmparser::{BlockType, Operator, Parser, Payload};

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
    /// Of one that names a type by its number, as a `call_indirect` does
    /// and a `block`, `loop` or `if` of several values: the table that it
    /// calls through, and 0 where it is no call
    pub typed: Option<u32>,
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
                let typed = match operator {
                    Operator::Block { blockty: BlockType::FuncType(_) }
                    | Operator::Loop { blockty: BlockType::FuncType(_) }
                    | Operator::If { blockty: BlockType::FuncType(_) } => Some(0),
                    Operator::CallIndirect { table_index, .. } => Some(table_index),
                    _ => None,
                };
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
    let same_one = |(i, j): (&Instruction, &Instruction)| match (i.typed, j.typed) {
        (None, None) => a[i.at..i.end] == b[j.at..j.end],
        (one, other) => one == other && a[i.at] == b[j.at],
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
        // The table that is called through has none
        let through = |table: &str| call("(table $other 1 funcref)", 0).replace("indirect", &format!("indirect {table}"));
        assert!(alike(&through("0"), &through("0")) && !alike(&through("0"), &through("1")));
        // Nor has what is written in a block of no value or of one
        for kind in ["block", "loop", "if"] {
            let block = |result: &str| format!("(func unreachable {kind} {result} unreachable end unreachable)");
            let of = ["", "(result i32)", "(result f32)", "(result i32 i32)"].map(block);
            for (i, one) in of.iter().enumerate() {
                for (j, other) in of.iter().enumerate() {
                    assert_eq!(alike(one, other), i == j, "{one} {other}");
                }
            }
            let of_two = block("(result i32 i32)");
            assert!(alike(&of_two, &format!("(type (func (param i64))) {of_two}")));
        }
    }
}
