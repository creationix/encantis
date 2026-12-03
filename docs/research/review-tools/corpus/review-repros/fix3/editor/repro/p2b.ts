import { server } from './harness'
const tree = process.argv[2]
const probe = (label: string, src: string, needle: string) => {
  const s = server(src)
  const at = src.lastIndexOf(needle)
  console.log(`${tree} ${label}: hover=${JSON.stringify(s.hover(at))} def=${s.def(at)} refs=${s.refs(at)}`)
}
probe('number cast', "def big = 122 as u32\nexport func f() -> u32 => big\n", 'big\n')
probe('quote cast', "def big = 'z' as u32\nexport func f() -> u32 => big\n", 'big\n')
probe('quote plus', "def nxt = 'a' + 1\nexport func f() -> u8 => nxt\n", 'nxt\n')
probe('neg number', "def m = -3\nexport func f() -> i32 => m\n", 'm\n')
