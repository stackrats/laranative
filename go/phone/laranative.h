/*
 * LaraNative's application interface: how a phone app's shell runs an application written in a
 * language other than Rust, in the app's own process.
 *
 * The application is a library with the functions below: a shared library (.so) on Android and on
 * a computer, a static archive linked into the app on iOS. Laravel Go's is built with
 * laranative.com/go/phone; any language that exports C functions can be one.
 *
 * The rules, and how this interface changes: docs/abi.md. The shell's side is
 * crates/laranative-runtime/src/library.rs; Laravel Go's is go/phone/exports.go, which builds with
 * a copy of this file (go/phone/laranative.h) the runtime's tests keep the same.
 *
 * In short:
 *   - laranative_abi_version is called first, then laranative_start, once. After that any
 *     function may be called from any thread, at the same time as any other.
 *   - Strings are UTF-8 and NUL-terminated. Requests and responses are HTTP/1.1 bytes, with a
 *     length.
 *   - What a function returns, the shell frees with laranative_free. What the shell passes is the
 *     library's to read during the call: it copies what it keeps.
 *   - The shell's callbacks may be called from any thread, and stay valid while the process runs.
 */
#ifndef LARANATIVE_H
#define LARANATIVE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* The interface's version, which laranative_abi_version returns: the one the library implements. */
#define LARANATIVE_ABI_VERSION 1

/* The parts of a streamed response, in order: its head, once; its body's parts; its end, once. */
enum laranative_stream_kind {
    /* The status line and headers, as HTTP/1.1, with no body. */
    LARANATIVE_STREAM_HEAD = 0,
    /* A part of the body. */
    LARANATIVE_STREAM_BODY = 1,
    /* The end, with no data. */
    LARANATIVE_STREAM_END = 2
};

/* How a native call went, as the shell answers it. */
enum laranative_outcome {
    /* The result is the function's, as JSON. */
    LARANATIVE_OUTCOME_OK = 0,
    /* The function failed: the result is {"function", "code", "message"}. */
    LARANATIVE_OUTCOME_FAILED = 1,
    /* The function isn't on this phone, or there's no phone: the result is null. */
    LARANATIVE_OUTCOME_UNAVAILABLE = 2
};

/*
 * The shell's function the application's native calls go to, as "Dialog.Toast" with its
 * parameters (a JSON object). The library numbers its calls; the shell answers each later, from
 * any thread, with laranative_answer. context is what the shell passed laranative_connect.
 */
typedef void (*laranative_call_fn)(void *context, uint64_t id, const char *function, const char *parameters);

/*
 * The shell's function a streamed response goes to, part by part (enum laranative_stream_kind),
 * under the id the shell gave the stream. data is length bytes, or NULL with no data.
 */
typedef void (*laranative_stream_fn)(uint64_t id, int kind, const char *data, size_t length);

/*
 * A library whose toolchain writes its own declarations of the functions it exports, as cgo's
 * does, defines LARANATIVE_TYPES_ONLY before including this file.
 */
#ifndef LARANATIVE_TYPES_ONLY

/* The version of this interface the library implements: LARANATIVE_ABI_VERSION when it was built. */
uint32_t laranative_abi_version(void);

/*
 * Start the application, as setup says (a JSON object, docs/abi.md): where its files are, the URL
 * its pages load from, its environment. Returns NULL once it's ready for requests, or why it
 * couldn't start.
 */
char *laranative_start(const char *setup);

/*
 * Answer request, length bytes of HTTP/1.1 with its body, with an HTTP/1.1 response with its body,
 * *response_length bytes long. NULL when there's no response to give: the shell answers 502.
 */
char *laranative_handle(const char *request, size_t length, size_t *response_length);

/*
 * Answer request as laranative_handle does, sending the response to stream as it comes, under id:
 * its head, its body's parts, its end. Returns after the end, which it sends when the response is
 * done, or once laranative_stream_cancel cancels it.
 */
void laranative_handle_stream(const char *request, size_t length, uint64_t id, laranative_stream_fn stream);

/* Stop the stream id: the webview stopped reading it. A stream that has ended is ignored. */
void laranative_stream_cancel(uint64_t id);

/*
 * Run the application's listeners for the native event name (as "Dialog.ButtonPressed"), with
 * payload, a JSON value. Returns NULL, or a listener's error.
 */
char *laranative_event(const char *name, const char *payload);

/*
 * Send the application's native calls to call, with context. Called once at most: until then,
 * and without it, the library answers native calls as unavailable itself.
 */
void laranative_connect(laranative_call_fn call, void *context);

/* Answer the native call id: result is JSON, as outcome (enum laranative_outcome) says. */
void laranative_answer(uint64_t id, const char *result, int outcome);

/*
 * Run the jobs waiting in the application's queue, returning once none is waiting or running:
 * the app's time in the background may end soon after.
 */
void laranative_work_queue(void);

/* Free what the functions above return. */
void laranative_free(void *pointer);

#endif /* LARANATIVE_TYPES_ONLY */

#ifdef __cplusplus
}
#endif

#endif /* LARANATIVE_H */
