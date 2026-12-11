package phone

import (
	"bufio"
	"bytes"
	"context"
	"fmt"
	"log/slog"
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

// emitStreamError sends a plain-text HTTP/1.1 error response using the streaming protocol:
// status and headers as streamHead (without Content-Length), body chunk as streamPart, then streamEnd.
func emitStreamError(emit func(kind int, data []byte), status int, message string) {
	var head bytes.Buffer
	fmt.Fprintf(&head, "HTTP/1.1 %d %s\r\nContent-Type: text/plain; charset=utf-8\r\n\r\n", status, http.StatusText(status))
	emit(streamHead, head.Bytes())
	if len(message) > 0 {
		emit(streamPart, []byte(message))
	}
	emit(streamEnd, nil)
}

// handleStream answers one HTTP/1.1 request, as handle does, sending the response as it comes to
// emit: its head, as soon as the handler flushes or finishes, then each part of the body the
// handler flushes, then the end. For responses that stream, such as server-sent events, which
// the shell sends on to the webview as they come. It returns when the handler does, or once the
// shell cancels the stream.
func handleStream(raw []byte, id uint64, emit func(kind int, data []byte)) {
	var headSent, ended bool
	send := func(kind int, data []byte) {
		if ended {
			return
		}
		if kind == streamHead {
			headSent = true
		} else if kind == streamEnd {
			ended = true
		}
		emit(kind, data)
	}
	defer func() {
		if r := recover(); r != nil {
			slog.Error("panic in handleStream", "panic", r)
			if !headSent {
				emitStreamError(send, http.StatusInternalServerError, fmt.Sprintf("panic: %v", r))
			} else if !ended {
				send(streamEnd, nil)
			}
		}
	}()

	request, err := http.ReadRequest(bufio.NewReader(bytes.NewReader(raw)))
	if err != nil {
		emitStreamError(send, http.StatusBadRequest, "The request couldn't be read: "+err.Error())
		return
	}
	select {
	case <-running:
	default:
		emitStreamError(send, http.StatusServiceUnavailable, "The application is still starting.")
		return
	}
	if app == nil {
		msg := "The application failed to start."
		if startErr != nil {
			msg = "The application failed to start: " + startErr.Error()
		}
		emitStreamError(send, http.StatusInternalServerError, msg)
		return
	}
	ctx, cancel := context.WithCancel(context.Background())
	streams.Store(id, cancel)
	defer streams.Delete(id)
	defer cancel()

	request = request.WithContext(ctx)
	request.RemoteAddr = "127.0.0.1:0"
	writer := &streamWriter{header: http.Header{}, emit: send}
	app.ServeHTTP(writer, request)
	writer.Flush()
	send(streamEnd, nil)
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
