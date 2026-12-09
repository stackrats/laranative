package phone

/*
#include <stdlib.h>
#include "phone.h"
*/
import "C"

import (
	"encoding/json"
	"unsafe"
)

// LaraNative's application interface (laranative.h, docs/abi.md in the repository), which the
// phone app's shell runs the application through. Strings are UTF-8 and NUL-terminated; what these
// return, the shell frees with laranative_free.

// laranative_abi_version is the version of the interface this library implements.
//
//export laranative_abi_version
func laranative_abi_version() C.uint32_t {
	return C.LARANATIVE_ABI_VERSION
}

// laranative_start starts the application, as setup (JSON) says. It returns NULL, or why it
// couldn't start.
//
//export laranative_start
func laranative_start(setup *C.char) *C.char {
	if err := start(C.GoString(setup)); err != nil {
		return C.CString(err.Error())
	}
	return nil
}

// laranative_handle answers request, an HTTP/1.1 request with its body, with an HTTP/1.1 response
// with its body, which is responseLength bytes long.
//
//export laranative_handle
func laranative_handle(request *C.char, length C.size_t, responseLength *C.size_t) *C.char {
	response := handle(C.GoBytes(unsafe.Pointer(request), C.int(length)))
	*responseLength = C.size_t(len(response))
	return (*C.char)(C.CBytes(response))
}

// laranative_event runs the application's listeners for a native event named name, with payload
// (JSON). It returns NULL, or a listener's error.
//
//export laranative_event
func laranative_event(name, payload *C.char) *C.char {
	if err := dispatch(C.GoString(name), json.RawMessage(C.GoString(payload))); err != nil {
		return C.CString(err.Error())
	}
	return nil
}

// laranative_connect sends the application's native calls to call, with context.
//
//export laranative_connect
func laranative_connect(call C.laranative_call_fn, context unsafe.Pointer) {
	connect(bridge{call: call, context: context})
}

// laranative_answer answers the native call id: with its result (JSON) when outcome is 0; with
// {"code", "message"} when the function failed (1); or as unavailable (2).
//
//export laranative_answer
func laranative_answer(id C.uint64_t, result *C.char, outcome C.int) {
	answer(uint64(id), json.RawMessage(C.GoString(result)), int(outcome))
}

// laranative_handle_stream answers request as laranative_handle does, sending the response to
// stream as it comes, under id: its head (kind 0), each part of its body (1), then the end (2). It
// returns when the response has ended, or once laranative_stream_cancel cancels it.
//
//export laranative_handle_stream
func laranative_handle_stream(request *C.char, length C.size_t, id C.uint64_t, stream C.laranative_stream_fn) {
	handleStream(C.GoBytes(unsafe.Pointer(request), C.int(length)), uint64(id), func(kind int, data []byte) {
		var pointer *C.char
		if len(data) > 0 {
			pointer = (*C.char)(C.CBytes(data))
			defer C.free(unsafe.Pointer(pointer))
		}
		C.laranative_stream_invoke(stream, id, C.int(kind), pointer, C.size_t(len(data)))
	})
}

// laranative_stream_cancel ends the stream id: the webview stopped reading it.
//
//export laranative_stream_cancel
func laranative_stream_cancel(id C.uint64_t) {
	cancelStream(uint64(id))
}

// laranative_work_queue runs the jobs waiting in the application's queue, and returns once none is
// waiting or running: the app's time in the background may end soon after.
//
//export laranative_work_queue
func laranative_work_queue() {
	workQueue()
}

// laranative_free frees what the functions above return.
//
//export laranative_free
func laranative_free(pointer unsafe.Pointer) {
	C.free(pointer)
}

// bridge sends native calls to the shell's function, with the context it gave.
type bridge struct {
	call    C.laranative_call_fn
	context unsafe.Pointer
}

func (b bridge) invoke(id uint64, function string, parameters json.RawMessage) {
	cFunction, cParameters := C.CString(function), C.CString(string(parameters))
	defer C.free(unsafe.Pointer(cFunction))
	defer C.free(unsafe.Pointer(cParameters))
	C.laranative_invoke(b.call, b.context, C.uint64_t(id), cFunction, cParameters)
}
