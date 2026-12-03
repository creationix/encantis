/* Calls demo-ffi.h as an FFI would: a trap stays with the instance, whose
 * later calls return 0 without running. Its output is expected.txt. */
#include <stdio.h>
#include <string.h>
#include "demo-ffi.h"

int main(void) {
  demo_ffi* p = demo_ffi_new();
  if (!p) { puts("no instance"); return 1; }
  /* one call a statement: C does not say in which order arguments are evaluated */
  uint32_t sum = demo_sum(p);
  uint32_t at4 = demo_at(p, 4);
  uint32_t at99 = demo_at(p, 99);
  double half = demo_half(p, 0.1);
  demo_bump(p);
  uint32_t at = demo_counter_at(p);
  printf("sum %u at4 %u at99 %u half %.17g trap %d\n", sum, at4, at99, half, demo_ffi_trap(p));
  uint32_t v = demo_peek(p, 0xFFFFFFF0u);
  int32_t trap = demo_ffi_trap(p);
  printf("peek %u trapped %d\n", v, trap != 0);
  at4 = demo_at(p, 4);
  demo_bump(p);
  uint32_t counter;
  memcpy(&counter, demo_ffi_memory(p) + at, sizeof counter);
  printf("after at4 %u trap kept %d counter %u memory %llu\n", at4, trap != 0 && demo_ffi_trap(p) == trap, counter,
         (unsigned long long)demo_ffi_memory_size(p));
  demo_ffi_delete(p);
  p = demo_ffi_new();
  if (!p) { puts("no instance"); return 1; }
  at4 = demo_at(p, 4);
  printf("new at4 %u trap %d\n", at4, demo_ffi_trap(p));
  demo_ffi_delete(p);
  return 0;
}
