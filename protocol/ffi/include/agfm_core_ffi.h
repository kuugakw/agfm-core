#ifndef AGFM_CORE_FFI_H
#define AGFM_CORE_FFI_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Opaque engine handle; create with agfm_engine_open / agfm_scoped_engine_open. */
typedef struct AgfmEngine AgfmEngine;

/* Protocol version understood by this library (currently 6). */
uint32_t agfm_protocol_version(void);

/*
 * Open a full-privilege engine. `path` is a NUL-terminated UTF-8 workspace path.
 * On success: returns non-NULL and leaves *out_error == NULL (if out_error non-NULL).
 * On failure: returns NULL and, if out_error non-NULL, stores a heap-allocated UTF-8
 * error string that the caller must release with agfm_string_free.
 * out_error may be NULL when the host does not need the error text.
 */
AgfmEngine *agfm_engine_open(const char *path, char **out_error);

/*
 * Open a token-scoped engine. `token` is a NUL-terminated UTF-8 capability token.
 * It is validated here and again for every request. Errors and ownership match
 * agfm_engine_open. The handle hides MemoryHub and rejects host/admin operations.
 */
AgfmEngine *agfm_scoped_engine_open(
    const char *path,
    const char *token,
    char **out_error
);

/*
 * Execute one JSON protocol request (protocol_version 10).
 * `out_len`, when non-NULL, receives the UTF-8 response length excluding its final NUL.
 * Returns a heap-allocated NUL-terminated JSON string; the caller must release it with
 * agfm_string_free. Protocol errors are JSON responses, not NULL.
 * NULL engine/request or invalid UTF-8 request returns {"ok":false,"error":"..."}.
 * Do not call concurrently on the same handle.
 */
char *agfm_engine_execute_json(
    AgfmEngine *engine,
    const char *request,
    size_t *out_len
);

/* Release an engine handle; NULL is a no-op. */
void agfm_engine_free(AgfmEngine *engine);

/* Release a string returned by this library; NULL is a no-op. */
void agfm_string_free(char *text);

#ifdef __cplusplus
}
#endif

#endif
