// What crates/ios gives to Swift. The rules of each are there.
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct View CamgroveView;
typedef struct Talking CamgroveTalk;
typedef void (*CamgroveTake)(void *who, int32_t what, const uint8_t *data, size_t len, uint32_t micros, bool key);

void camgrove_free(char *text);
char *camgrove_start(const char *folder, const uint8_t *key);
char *camgrove_ask(const char *request);
char *camgrove_in_qr(const char *said);
char *camgrove_news(void);
char *camgrove_use_hub(const char *link);
char *camgrove_hub(void);
void camgrove_retry(void);

CamgroveView *camgrove_open(const char *camera, const char *times, int32_t quality, void *who, CamgroveTake take);
char *camgrove_state(const CamgroveView *view);
void camgrove_pace(const CamgroveView *view, bool paused, uint32_t speed);
bool camgrove_save(const CamgroveView *view, const char *path);
void camgrove_close(CamgroveView *view);

CamgroveTalk *camgrove_talk(const char *camera);
uint32_t camgrove_talk_rate(const CamgroveTalk *talk);
bool camgrove_say(const CamgroveTalk *talk, const int16_t *samples, size_t count);
void camgrove_hang_up(CamgroveTalk *talk);
