package phone

import (
	"context"
	"encoding/json"
	"math"
	"os"
	"path/filepath"
	"strings"
	"sync"
	"testing"
	"time"

	laravel "go.laravel.com"
	laranative "laranative.com/go"
)

func resetState() {
	options = nil
	app = nil
	running = make(chan struct{})
	startOnce = sync.Once{}
	startErr = nil
}

func TestAppKeyCreatesStorageDirAndFilePermissions(t *testing.T) {
	base := t.TempDir()
	key, err := appKey(base)
	if err != nil {
		t.Fatalf("appKey failed: %v", err)
	}
	if key == "" {
		t.Fatal("expected non-empty key")
	}

	dirInfo, err := os.Stat(filepath.Join(base, "storage"))
	if err != nil {
		t.Fatalf("storage dir missing: %v", err)
	}
	if mode := dirInfo.Mode().Perm(); mode != 0o700 {
		t.Fatalf("storage dir mode = %o, want 700", mode)
	}

	fileInfo, err := os.Stat(filepath.Join(base, "storage", "app.key"))
	if err != nil {
		t.Fatalf("app.key missing: %v", err)
	}
	if mode := fileInfo.Mode().Perm(); mode != 0o600 {
		t.Fatalf("app.key mode = %o, want 600", mode)
	}

	again, err := appKey(base)
	if err != nil {
		t.Fatalf("second appKey failed: %v", err)
	}
	if again != key {
		t.Fatalf("expected persisted key %q, got %q", key, again)
	}
}

func TestAnswerDuplicateDoesNotDeadlock(t *testing.T) {
	id := calls.Add(1)
	answered := make(chan outcome, 1)
	waiting.Store(id, answered)
	defer waiting.Delete(id)

	answer(id, json.RawMessage(`{"ok":true}`), 0)
	// Duplicate answers must not block even when nobody has read from answered yet.
	done := make(chan struct{})
	go func() {
		answer(id, json.RawMessage(`{"ok":false}`), 0)
		answer(id, json.RawMessage(`{"code":"E","message":"fail"}`), 1)
		answer(id, nil, 2)
		close(done)
	}()

	select {
	case <-done:
	case <-time.After(time.Second):
		t.Fatal("duplicate answer() calls deadlocked")
	}

	got := <-answered
	if got.err != nil || string(got.result) != `{"ok":true}` {
		t.Fatalf("unexpected outcome: %+v", got)
	}
}

func TestStartFailureUnblocksWaitersAndDoubleStartDoesNotPanic(t *testing.T) {
	t.Cleanup(resetState)
	resetState()

	// options is nil, so start fails.
	err1 := start(`{}`)
	if err1 == nil {
		t.Fatal("expected start to fail when options is nil")
	}

	// Double-start must not panic (close of closed channel) and returns the recorded error.
	err2 := start(`{}`)
	if err2 == nil || err2.Error() != err1.Error() {
		t.Fatalf("double start returned %v, want %v", err2, err1)
	}

	// workQueue and dispatch must return immediately rather than hanging on <-running.
	done := make(chan struct{})
	go func() {
		workQueue()
		if err := dispatch("Test.Event", json.RawMessage(`{}`)); err == nil {
			t.Errorf("expected dispatch to return startup error")
		}
		close(done)
	}()

	select {
	case <-done:
	case <-time.After(time.Second):
		t.Fatal("workQueue or dispatch hung after failed start")
	}

	resp := string(handle([]byte("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")))
	if !strings.HasPrefix(resp, "HTTP/1.1 500 ") {
		t.Fatalf("expected 500 after failed start, got %q", resp)
	}
}

func TestStartPanicRecovered(t *testing.T) {
	t.Cleanup(resetState)
	resetState()

	Use(func() laravel.Options {
		panic("boom in options")
	})

	err := start(`{"base_path":"/tmp","origin":"http://localhost"}`)
	if err == nil || !strings.Contains(err.Error(), "boom in options") {
		t.Fatalf("expected recovered panic error, got %v", err)
	}
}

func TestHandleStreamErrorProtocol(t *testing.T) {
	t.Cleanup(resetState)
	resetState()

	type chunk struct {
		kind int
		data string
	}

	check := func(name string, raw []byte, wantStatus string) {
		t.Helper()
		var chunks []chunk
		handleStream(raw, 42, func(kind int, data []byte) {
			chunks = append(chunks, chunk{kind: kind, data: string(data)})
		})
		if len(chunks) != 3 {
			t.Fatalf("%s: expected 3 chunks (head, part, end), got %d: %+v", name, len(chunks), chunks)
		}
		if chunks[0].kind != streamHead {
			t.Fatalf("%s: chunk[0].kind = %d, want %d", name, chunks[0].kind, streamHead)
		}
		if !strings.HasPrefix(chunks[0].data, "HTTP/1.1 "+wantStatus) {
			t.Fatalf("%s: unexpected head: %q", name, chunks[0].data)
		}
		if strings.Contains(strings.ToLower(chunks[0].data), "content-length") {
			t.Fatalf("%s: streamHead must not include Content-Length: %q", name, chunks[0].data)
		}
		if !strings.HasSuffix(chunks[0].data, "\r\n\r\n") {
			t.Fatalf("%s: streamHead must end with header terminator only: %q", name, chunks[0].data)
		}
		if chunks[1].kind != streamPart || chunks[1].data == "" {
			t.Fatalf("%s: expected non-empty streamPart, got %+v", name, chunks[1])
		}
		if chunks[2].kind != streamEnd || chunks[2].data != "" {
			t.Fatalf("%s: expected empty streamEnd, got %+v", name, chunks[2])
		}
	}

	check("bad request", []byte("not-http"), "400 ")
	check("not started", []byte("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"), "503 ")

	_ = start(`{}`)
	check("failed start", []byte("GET / HTTP/1.1\r\nHost: localhost\r\n\r\n"), "500 ")
}

func TestExportsNullAndBoundsSafety(t *testing.T) {
	t.Cleanup(resetState)
	resetState()

	if res := laranative_handle(nil, 0, nil); res != nil {
		t.Fatalf("expected nil when responseLength is nil, got %v", res)
	}
	// stream == nil must not crash.
	laranative_handle_stream(nil, 0, 1, nil)
	laranative_handle_stream(nil, math.MaxInt32+1, 1, nil)
	// call == nil must not crash.
	laranative_connect(nil, nil)
	laranative_answer(999, nil, 0)
	laranative_stream_cancel(999)
	laranative_free(nil)

	// bridge with nil call must return ErrUnavailable rather than crashing.
	s := shell{bridge: bridge{}}
	if _, err := s.Call(context.Background(), "Test.Fn", json.RawMessage(`{}`)); err != laranative.ErrUnavailable {
		t.Fatalf("expected ErrUnavailable for nil bridge call, got %v", err)
	}
}
