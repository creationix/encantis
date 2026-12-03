const R = (s, n) => s.repeat(n)
const modF = (body, res) => `(module (memory 1) (func $f (param $a i32) (param $x f64) (param $y f32) (param $l i64) (result ${res}) ${body}) (export "f" (func $f)))`
export function pat(name, n, t = '1.5') {
  switch (name) {
    // a float const at the leaf only
    case 'cLeaf': return modF(R('(f64.add ', n) + `(f64.const ${t})` + R(' (local.get $x))', n), 'f64')
    // a float const at every level
    case 'cAll': return modF(R('(f64.add ', n) + `(f64.const ${t})` + R(` (f64.const ${t}))`, n), 'f64')
    case 'c32Leaf': return modF(R('(f32.add ', n) + `(f32.const ${t})` + R(' (local.get $y))', n), 'f32')
    case 'c32All': return modF(R('(f32.add ', n) + `(f32.const ${t})` + R(` (f32.const ${t}))`, n), 'f32')
    case 'local': return modF(R('(f64.add ', n) + `(local.get $x)` + R(' (local.get $x))', n), 'f64')
    // || chains: ifs in conditions
    case 'orChain': return modF(R('(if (result i32) ', n) + '(i32.eq (local.get $a) (i32.const 1))' + R(' (then (i32.const 1)) (else (i32.eq (local.get $a) (i32.const 2))))', n), 'i32')
    case 'orChainF': return modF(R('(if (result i32) ', n) + `(f64.eq (local.get $x) (f64.const ${t}))` + R(` (then (i32.const 1)) (else (f64.eq (local.get $x) (f64.const ${t}))))`, n), 'i32')
    // elif chain giving f64 constants
    case 'elifF': return modF(R(`(if (result f64) (local.get $a) (then (f64.const ${t})) (else `, n) + `(f64.const ${t})` + R('))', n), 'f64')
    case 'elif': return modF(R(`(if (result i32) (local.get $a) (then (i32.const 1)) (else `, n) + `(i32.const 0)` + R('))', n), 'i32')
    // a block in an if's condition, again and again
    case 'condBlock': return modF(R('(if (result i32) (block (result i32) ', n) + '(local.get $a)' + R(') (then (i32.const 1)) (else (i32.const 0)))', n), 'i32')
    case 'condLoop': return modF(R('(if (result i32) (loop (result i32) ', n) + '(local.get $a)' + R(') (then (i32.const 1)) (else (i32.const 0)))', n), 'i32')
    // an if in a condition whose code goes on in its then
    case 'condThen': return modF(R('(if (result i32) (if (result i32) (local.get $a) (then ', n) + '(local.get $a)' + R(') (else (i32.const 0))) (then (i32.const 1)) (else (i32.const 0)))', n), 'i32')
    // a block in a condition, inside a then
    case 'thenCondBlock': return modF(R('(if (result i32) (local.get $a) (then (if (result i32) (block (result i32) ', n) + '(local.get $a)' + R(') (then (i32.const 1)) (else (i32.const 0)))) (else (i32.const 0)))', n), 'i32')
    case 'tcbLeaf': return `(module (memory 1) (table 1 funcref) (type $t (func (result i32))) (global $g (mut i32) (i32.const 0)) (func $f (param $a i32) (param $x f64) (param $y f32) (param $l i64) (result i32) ${R('(if (result i32) (local.get $a) (then (if (result i32) (block (result i32) ', n) + t + R(') (then (i32.const 1)) (else (i32.const 0)))) (else (i32.const 0)))', n)}) (func $g0 (result i32) (i32.const 0)) (export "f" (func $f)))`
    case 'cbLeaf': return `(module (memory 1) (table 1 funcref) (type $t (func (result i32))) (global $g (mut i32) (i32.const 0)) (func $f (param $a i32) (param $x f64) (param $y f32) (param $l i64) (result i32) ${R('(if (result i32) (block (result i32) ', n) + t + R(') (then (i32.const 1)) (else (i32.const 0)))', n)}) (func $g0 (result i32) (i32.const 0)) (export "f" (func $f)))`
    case 'ifsLeaf': return `(module (memory 1) (table 1 funcref) (type $t (func (result i32))) (global $g (mut i32) (i32.const 0)) (func $f (param $a i32) (param $x f64) (param $y f32) (param $l i64) (result i32) ${R('(if (result i32) (local.get $a) (then ', n) + t + R(') (else (i32.const 0)))', n)}) (func $g0 (result i32) (i32.const 0)) (export "f" (func $f)))`
    case 'blocksLeaf': return `(module (memory 1) (table 1 funcref) (type $t (func (result i32))) (global $g (mut i32) (i32.const 0)) (func $f (param $a i32) (param $x f64) (param $y f32) (param $l i64) (result i32) ${R('(block (result i32) ', n) + t + R(')', n)}) (func $g0 (result i32) (i32.const 0)) (export "f" (func $f)))`
    case 'ifs': return modF(R('(if (result i32) (local.get $a) (then ', n) + '(local.get $a)' + R(') (else (i32.const 0)))', n), 'i32')
    case 'blocks': return modF(R('(block (result i32) ', n) + '(local.get $a)' + R(')', n), 'i32')
    case 'cond2': return modF(R('(if (result i32) ', n) + '(local.get $a)' + R(' (then (i32.const 1)) (else (i32.const 0)))', n), 'i32')
  }
  throw new Error('no pattern ' + name)
}
