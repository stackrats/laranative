// LaraNative's application interface (laranative.h, a copy of the repository's abi/laranative.h),
// with cgo writing the exported functions' declarations itself; and what Go needs to call the
// shell's functions, which it can't call through a C function pointer itself (invoke.c).
#define LARANATIVE_TYPES_ONLY
#include "laranative.h"

void laranative_invoke(laranative_call_fn call, void *context, uint64_t id, const char *function, const char *parameters);
void laranative_stream_invoke(laranative_stream_fn stream, uint64_t id, int kind, const char *data, size_t length);
