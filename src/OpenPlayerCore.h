#ifndef OPEN_PLAYER_CORE_H
#define OPEN_PLAYER_CORE_H
#ifdef __cplusplus
extern "C" {
#endif
// UTF-8 requests and replies. Free a reply with op_catalog_free exactly once.
char * _Nullable op_catalog_request(const char * _Nonnull request);
void op_catalog_free(char * _Nullable reply);
#ifdef __cplusplus
}
#endif
#endif
