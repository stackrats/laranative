/*
 * The smallest application LaraNative's shell runs: C, with no framework, implementing
 * ../laranative.h. The runtime's interface tests (crates/laranative-runtime/tests/library_abi.rs)
 * build it and run it, as a library in any other language would be:
 *
 *   cc -shared -fPIC -I abi -o libminimal.so abi/example/minimal.c
 *
 * Its routes:
 *   /setup             what laranative_start was given
 *   /echo              the request, as the library received it
 *   /call/<function>   a native call to <function>; /answer is its answer, when it comes
 *   /event             the last native event; "Minimal.Fail" fails
 *   /queue             how many times the queue has been worked
 *   /stream            a stream of "one", "two"; /stream/endless ticks until it's cancelled,
 *                      and /cancelled counts the streams cancelled
 *
 * The interface tests build it with MINIMAL_ABI_VERSION, or MINIMAL_WITHOUT_EVENT, to see the
 * shell refuse it.
 */
#define _POSIX_C_SOURCE 200809L

#include <pthread.h>
#include <stdatomic.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#include "laranative.h"

#ifndef MINIMAL_ABI_VERSION
#define MINIMAL_ABI_VERSION LARANATIVE_ABI_VERSION
#endif

static pthread_mutex_t lock = PTHREAD_MUTEX_INITIALIZER;
static char *started_with;
static char *last_event;
static char *last_answer;
static laranative_call_fn call;
static void *call_context;
static atomic_ulong queue_runs;
static atomic_ulong cancelled_streams;
static _Atomic uint64_t cancelled_stream;

/* A copy of text, for the shell to free with laranative_free. */
static char *copy(const char *text) {
    size_t size = strlen(text) + 1;
    char *copied = malloc(size);
    if (copied == NULL) {
        return NULL;
    }
    memcpy(copied, text, size);
    return copied;
}

/* Swap what *slot holds for a copy of text, under the lock. */
static void keep(char **slot, const char *text) {
    char *copied = copy(text);
    if (copied == NULL) {
        return;
    }
    pthread_mutex_lock(&lock);
    free(*slot);
    *slot = copied;
    pthread_mutex_unlock(&lock);
}

/* A response with status and body. */
static char *respond(int status, const char *body, size_t body_length, size_t *length) {
    char head[128];
    int head_length = snprintf(head, sizeof head, "HTTP/1.1 %d X\r\ncontent-type: text/plain\r\ncontent-length: %zu\r\n\r\n",
                               status, body_length);
    if (head_length < 0 || (size_t)head_length >= sizeof head) {
        *length = 0;
        return NULL;
    }
    size_t total = (size_t)head_length + body_length;
    char *response = malloc(total + 1);
    if (response == NULL) {
        *length = 0;
        return NULL;
    }
    memcpy(response, head, (size_t)head_length);
    if (body_length > 0) {
        memcpy(response + head_length, body, body_length);
    }
    response[total] = '\0';
    *length = total;
    return response;
}

/* The path of request's first line, into path. */
static void path_of(const char *request, size_t length, char *path, size_t size) {
    const char *start = memchr(request, ' ', length);
    path[0] = '\0';
    if (start == NULL) {
        return;
    }
    start++;
    const char *end = memchr(start, ' ', length - (start - request));
    size_t path_length = end == NULL ? 0 : (size_t)(end - start);
    if (path_length >= size) {
        path_length = size - 1;
    }
    memcpy(path, start, path_length);
    path[path_length] = '\0';
}

/* Respond with a copy of what *slot holds, or with nothing. */
static char *respond_with(char **slot, size_t *length) {
    pthread_mutex_lock(&lock);
    char *text = copy(*slot == NULL ? "" : *slot);
    pthread_mutex_unlock(&lock);
    if (text == NULL) {
        *length = 0;
        return NULL;
    }
    char *response = respond(200, text, strlen(text), length);
    free(text);
    return response;
}

static char *respond_with_number(unsigned long number, size_t *length) {
    char text[32];
    snprintf(text, sizeof text, "%lu", number);
    return respond(200, text, strlen(text), length);
}

uint32_t laranative_abi_version(void) {
    return MINIMAL_ABI_VERSION;
}

char *laranative_start(const char *setup) {
    if (strstr(setup, "MINIMAL_FAIL") != NULL) {
        return copy("asked to fail");
    }
    keep(&started_with, setup);
    return NULL;
}

char *laranative_handle(const char *request, size_t length, size_t *response_length) {
    char path[256];
    path_of(request, length, path, sizeof path);

    if (strcmp(path, "/setup") == 0) {
        return respond_with(&started_with, response_length);
    }
    if (strncmp(path, "/echo", 5) == 0) {
        return respond(200, request, length, response_length);
    }
    if (strncmp(path, "/call/", 6) == 0) {
        laranative_call_fn to;
        void *context;
        pthread_mutex_lock(&lock);
        to = call;
        context = call_context;
        pthread_mutex_unlock(&lock);
        if (to == NULL) {
            return respond(503, "no phone", 8, response_length);
        }
        to(context, 7, path + 6, "{\"from\":\"C\"}");
        return respond(202, "called", 6, response_length);
    }
    if (strcmp(path, "/answer") == 0) {
        return respond_with(&last_answer, response_length);
    }
    if (strcmp(path, "/event") == 0) {
        return respond_with(&last_event, response_length);
    }
    if (strcmp(path, "/queue") == 0) {
        return respond_with_number(atomic_load(&queue_runs), response_length);
    }
    if (strcmp(path, "/cancelled") == 0) {
        return respond_with_number(atomic_load(&cancelled_streams), response_length);
    }
    return respond(404, "not found", 9, response_length);
}

void laranative_handle_stream(const char *request, size_t length, uint64_t id, laranative_stream_fn stream) {
    char path[256];
    path_of(request, length, path, sizeof path);
    if (strncmp(path, "/stream", 7) != 0) {
        size_t response_length = 0;
        char *response = laranative_handle(request, length, &response_length);
        if (response == NULL) {
            stream(id, LARANATIVE_STREAM_END, NULL, 0);
            return;
        }
        char *sep = strstr(response, "\r\n\r\n");
        if (sep == NULL) {
            stream(id, LARANATIVE_STREAM_END, NULL, 0);
            free(response);
            return;
        }
        char *body = sep + 4;
        stream(id, LARANATIVE_STREAM_HEAD, response, (size_t)(body - response));
        stream(id, LARANATIVE_STREAM_BODY, body, response_length - (size_t)(body - response));
        stream(id, LARANATIVE_STREAM_END, NULL, 0);
        free(response);
        return;
    }

    const char *head = "HTTP/1.1 200 OK\r\ncontent-type: text/event-stream\r\n\r\n";
    stream(id, LARANATIVE_STREAM_HEAD, head, strlen(head));
    if (strcmp(path, "/stream/endless") == 0) {
        struct timespec tick = {0, 10 * 1000 * 1000};
        while (atomic_load(&cancelled_stream) != id) {
            stream(id, LARANATIVE_STREAM_BODY, "tick", 4);
            nanosleep(&tick, NULL);
        }
        atomic_fetch_add(&cancelled_streams, 1);
    } else {
        stream(id, LARANATIVE_STREAM_BODY, "one", 3);
        stream(id, LARANATIVE_STREAM_BODY, "two", 3);
    }
    stream(id, LARANATIVE_STREAM_END, NULL, 0);
}

void laranative_stream_cancel(uint64_t id) {
    atomic_store(&cancelled_stream, id);
}

#ifndef MINIMAL_WITHOUT_EVENT
char *laranative_event(const char *name, const char *payload) {
    if (strcmp(name, "Minimal.Fail") == 0) {
        return copy("the listener failed");
    }
    size_t size = strlen(name) + strlen(payload) + 2;
    char *event = malloc(size);
    if (event == NULL) {
        return copy("out of memory");
    }
    snprintf(event, size, "%s %s", name, payload);
    keep(&last_event, event);
    free(event);
    return NULL;
}
#endif

void laranative_connect(laranative_call_fn to, void *context) {
    pthread_mutex_lock(&lock);
    call = to;
    call_context = context;
    pthread_mutex_unlock(&lock);
}

void laranative_answer(uint64_t id, const char *result, int outcome) {
    size_t size = strlen(result) + 48;
    char *answer = malloc(size);
    if (answer == NULL) {
        return;
    }
    snprintf(answer, size, "%llu %d %s", (unsigned long long)id, outcome, result);
    keep(&last_answer, answer);
    free(answer);
}

void laranative_work_queue(void) {
    atomic_fetch_add(&queue_runs, 1);
}

void laranative_free(void *pointer) {
    free(pointer);
}
