#include "phone.h"

// (Go can't call a C function pointer itself.)
void laranative_invoke(laranative_call_fn call, void *context, uint64_t id, const char *function, const char *parameters) {
    call(context, id, function, parameters);
}

void laranative_stream_invoke(laranative_stream_fn stream, uint64_t id, int kind, const char *data, size_t length) {
    stream(id, kind, data, length);
}
