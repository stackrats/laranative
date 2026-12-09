package phone

import (
	"bufio"
	"bytes"
	"context"
	"fmt"
	"net/http"
	"sync"
)

// The streams running, by the id the shell gave each, so the shell can cancel them.
var streams sync.Map

const (
	streamHead = 0
	streamPart = 1
	streamEnd  = 2
)

// handleStream answers one HTTP/1.1 request, as handle does, sending the response as it comes to
// emit: its head, as soon as the handler flushes or finishes, then each part of the body the
// handler flushes, then the end. For responses that stream, such as server-sent events, which
// the shell sends on to the webview as they come. It returns when the handler does, or once the
// shell cancels the stream.
func handleStream(raw []byte, id uint64, emit func(kind int, data []byte)) {
	request, err := http.ReadRequest(bufio.NewReader(bytes.NewReader(raw)))
	if err != nil {
		emit(streamHead, respond(http.StatusBadRequest, "The request couldn't be read: "+err.Error()))
		emit(streamEnd, nil)
		return
	}
	select {
	case <-running:
	default:
		emit(streamHead, respond(http.StatusServiceUnavailable, "The application is still starting."))
		emit(streamEnd, nil)
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	streams.Store(id, cancel)
	defer streams.Delete(id)
	defer cancel()

	request = request.WithContext(ctx)
	request.RemoteAddr = "127.0.0.1:0"
	writer := &streamWriter{header: http.Header{}, emit: emit}
	app.ServeHTTP(writer, request)
	writer.Flush()
	emit(streamEnd, nil)
}

// cancelStream ends the stream id: the webview stopped reading it.
func cancelStream(id uint64) {
	if cancel, ok := streams.Load(id); ok {
		cancel.(context.CancelFunc)()
	}
}

// streamWriter is an http.ResponseWriter that sends what's written when it's flushed.
type streamWriter struct {
	header http.Header
	status int
	sent   bool
	body   bytes.Buffer
	emit   func(kind int, data []byte)
}

func (w *streamWriter) Header() http.Header { return w.header }

func (w *streamWriter) WriteHeader(status int) {
	if w.status == 0 {
		w.status = status
	}
}

func (w *streamWriter) Write(data []byte) (int, error) {
	w.WriteHeader(http.StatusOK)
	return w.body.Write(data)
}

// Flush sends the head, the first time, and what's been written since the last flush.
func (w *streamWriter) Flush() {
	if !w.sent {
		w.sent = true
		w.WriteHeader(http.StatusOK)
		var head bytes.Buffer
		fmt.Fprintf(&head, "HTTP/1.1 %d %s\r\n", w.status, http.StatusText(w.status))
		header := w.header.Clone()
		header.Del("Content-Length")
		header.Del("Transfer-Encoding")
		_ = header.Write(&head)
		head.WriteString("\r\n")
		w.emit(streamHead, head.Bytes())
	}
	if w.body.Len() > 0 {
		w.emit(streamPart, bytes.Clone(w.body.Bytes()))
		w.body.Reset()
	}
}
