/* Calls demo-ffi.h as an FFI would: a trap is the call's, and the instance
 * goes on. Its output is expected.txt. */
#include <stdio.h>
#include "demo-ffi.h"

int main(void) {
  demo_ffi* p = demo_ffi_new();
  if (!p) { puts("no instance"); return 1; }
  /* one call a statement: C does not say in which order arguments are evaluated */
  uint32_t sum = demo_sum(p);
  uint32_t at4 = demo_at(p, 4);
  uint32_t at99 = demo_at(p, 99);
  double half = demo_half(p, 0.1);
  printf("sum %u at4 %u at99 %u half %.17g trap %d\n", sum, at4, at99, half, demo_ffi_trap(p));
  uint32_t v = demo_peek(p, 0xFFFFFFF0u);
  printf("peek %u trapped %d\n", v, demo_ffi_trap(p) != 0);
  at4 = demo_at(p, 4);
  printf("after at4 %u trap %d memory %llu\n", at4, demo_ffi_trap(p), (unsigned long long)demo_ffi_memory_size(p));
  demo_ffi_delete(p);
  return 0;
}
