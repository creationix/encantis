const mod = (body, sig = '(param $a i32) (result i32)') => `(module (memory 1) (func $f ${sig} ${body}) (export "f" (func $f)))`
const R = (s, n) => s.repeat(n)
export const pats = {
  add: (n) => mod(R('(i32.add ', n) + '(local.get $a)' + R(' (local.get $a))', n)),
  addRight: (n) => mod(R('(i32.add (local.get $a) ', n) + '(local.get $a)' + R(')', n)),
  eqz: (n) => mod(R('(i32.eqz ', n) + '(local.get $a)' + R(')', n)),
  call: (n) => mod(R('(call $f ', n) + '(local.get $a)' + R(')', n)),
  f64add: (n) => mod(R('(f64.add ', n) + '(f64.const 1)' + R(' (f64.const 2))', n), '(param $a i32) (result f64)'),
  select: (n) => mod(R('(select ', n) + '(local.get $a)' + R(' (local.get $a) (local.get $a))', n)),
  tee: (n) => mod(R('(local.tee $a ', n) + '(local.get $a)' + R(')', n)),
  load: (n) => mod(R('(i32.load ', n) + '(local.get $a)' + R(')', n)),
  ifElse: (n) => mod(R('(if (result i32) (local.get $a) (then (i32.const 1)) (else ', n) + '(i32.const 0)' + R('))', n)),
  ifThen: (n) => mod(R('(if (result i32) (local.get $a) (then ', n) + '(i32.const 0)' + R(') (else (i32.const 1)))', n)),
  ifCond: (n) => mod(R('(if (result i32) ', n) + '(local.get $a)' + R(' (then (i32.const 1)) (else (i32.const 0)))', n)),
  ifStmtThen: (n) => mod(R('(if (local.get $a) (then ', n) + '(nop)' + R('))', n) + ' (local.get $a)'),
  block: (n) => mod(R('(block (result i32) ', n) + '(local.get $a)' + R(')', n)),
  blockLabel: (n) => mod(Array.from({length:n},(_, i)=>`(block $b${i} (result i32) `).join('') + '(br $b0 (local.get $a))' + R(')', n)),
  blockLabelSame: (n) => mod(R('(block $b (result i32) ', n) + '(br $b (local.get $a))' + R(')', n)),
  loop: (n) => mod(R('(loop (result i32) ', n) + '(local.get $a)' + R(')', n)),
  whileLike: (n) => mod(Array.from({length:n},(_, i)=>`(block $br${i} (loop $c${i} (br_if $br${i} (i32.eqz (local.get $a))) `).join('') + '(nop)' + Array.from({length:n},(_, i)=>` (br $c${n-1-i})))`).join('') + ' (local.get $a)'),
  storeIn: (n) => mod(R('(block (i32.store (local.get $a) ', n) + '(local.get $a)' + R('))', n) + ' (local.get $a)'),
  brifIn: (n) => mod(R('(block $b (br_if $b ', n) + '(local.get $a)' + R('))', n) + ' (local.get $a)'),
}
const modF = (body) => `(module (memory 1) (func $f (param $a i32) (param $x f64) (param $y f32) (param $l i64) (result ${body[1]}) ${body[0]}) (export "f" (func $f)))`
Object.assign(pats, {
  f64addLocal: (n) => modF([R('(f64.add ', n) + '(local.get $x)' + R(' (local.get $x))', n), 'f64']),
  f64addConstRight: (n) => modF([R('(f64.add ', n) + '(local.get $x)' + R(' (f64.const 2))', n), 'f64']),
  f64addConstLeaf: (n) => modF([R('(f64.add ', n) + '(f64.const 1)' + R(' (local.get $x))', n), 'f64']),
  i32addConst: (n) => modF([R('(i32.add ', n) + '(i32.const 1)' + R(' (i32.const 2))', n), 'i32']),
  i32addConstLeaf: (n) => modF([R('(i32.add ', n) + '(i32.const 1)' + R(' (local.get $a))', n), 'i32']),
  i64add: (n) => modF([R('(i64.add ', n) + '(local.get $l)' + R(' (local.get $l))', n), 'i64']),
  f32add: (n) => modF([R('(f32.add ', n) + '(local.get $y)' + R(' (local.get $y))', n), 'f32']),
  f32addConst: (n) => modF([R('(f32.add ', n) + '(f32.const 1.5)' + R(' (f32.const 2.5))', n), 'f32']),
  f64mulConstRightLong: (n) => modF([R('(f64.mul ', n) + '(local.get $x)' + R(' (f64.const 0.10000000000000001))', n), 'f64']),
  f64constLeafLong: (n) => modF([R('(f64.add ', n) + '(f64.const 0.10000000000000001)' + R(' (local.get $x))', n), 'f64']),
  i64constLeaf: (n) => modF([R('(i64.add ', n) + '(i64.const 123456789012)' + R(' (local.get $l))', n), 'i64']),
  andIf: (n) => modF([R('(if (result i32) ', n) + '(local.get $a)' + R(' (then (local.get $a)) (else (i32.const 0)))', n), 'i32']),
})
Object.assign(pats, {
  addIfThen: (n) => mod(R('(i32.add (local.get $a) (if (result i32) (local.get $a) (then ', n) + '(local.get $a)' + R(') (else (i32.const 0))))', n)),
  blockInIf: (n) => mod(R('(if (result i32) (local.get $a) (then (block (result i32) ', n) + '(local.get $a)' + R(')) (else (i32.const 0)))', n)),
  ifCondEqz: (n) => mod(R('(if (result i32) (i32.eqz ', n) + '(local.get $a)' + R(') (then (i32.const 1)) (else (i32.const 0)))', n)),
  setInBlock: (n) => mod(R('(block (result i32) (local.set $a ', n) + '(local.get $a)' + R(') (local.get $a))', n)),
  orChain: (n) => mod(R('(if (result i32) ', n) + '(i32.eq (local.get $a) (i32.const 1))' + R(' (then (i32.const 1)) (else (i32.eq (local.get $a) (i32.const 2))))', n)),
  ifCondF64: (n) => modF([R('(if (result i32) ', n) + '(f64.eq (local.get $x) (f64.const 1.5))' + R(' (then (f64.eq (local.get $x) (f64.const 2.5))) (else (i32.const 0)))', n), 'i32']),
})
Object.assign(pats, {
  i64ConstRight: (n) => modF([R('(i64.add ', n) + '(local.get $l)' + R(' (i64.const 1234567890123))', n), 'i64']),
  i32ConstRightBig: (n) => modF([R('(i32.add ', n) + '(local.get $a)' + R(' (i32.const -2147483648))', n), 'i32']),
  f64ConstRightInt: (n) => modF([R('(f64.add ', n) + '(local.get $x)' + R(' (f64.const 2))', n), 'f64']),
  globalRight: (n) => `(module (global $g i32 (i32.const 1)) (func $f (param $a i32) (result i32) ${R('(i32.add ', n) + '(local.get $a)' + R(' (global.get $g))', n)}))`,
  callRight: (n) => mod(R('(i32.add ', n) + '(local.get $a)' + R(' (call $f (local.get $a)))', n)),
})
