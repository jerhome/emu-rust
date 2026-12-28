/* Core with two floppy drives, its disk control as in px68k (libretro.c, d61c37b): a .m3u fills both drives, the disk
 * control serves the second one unless option fake_drive is "first", image 0 is always said to be the current one, a
 * whole image is written back when it leaves a drive, and removing an image crashes. A single file is not in the list. The
 * game saves on the first drive at each frame: 'S' in its first byte.
 * With option fake_own_copies, it never writes on the disks it is given but, as applewin (uniqueCopyName, 27fb3fb), on
 * a copy named after their path, made in the save folder if it is not there. With "sav", that file is <disk>.sav, as the
 * one of bluemsx (which only holds the changes). */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define PATH_LEN 1024
#define MAX_DISKS 10u
#define IMAGE_LEN 256

struct variable { const char *key, *value; };
struct game_info { const char *path; const void *data; size_t size; const char *meta; };
struct system_info { const char *name, *version, *extensions; bool need_fullpath, block_extract; };
struct geometry { unsigned base_width, base_height, max_width, max_height; float aspect; };
struct av_info { struct geometry geometry; struct { double fps, sample_rate; } timing; };
struct disk_control {
    bool (*set_eject)(bool);
    bool (*get_eject)(void);
    unsigned (*get_index)(void);
    bool (*set_index)(unsigned);
    unsigned (*get_num)(void);
    bool (*replace)(unsigned, const struct game_info *);
    bool (*add)(void);
    bool (*set_initial)(unsigned, const char *);
    bool (*get_path)(unsigned, char *, size_t);
    bool (*get_label)(unsigned, char *, size_t);
};

static bool (*env)(unsigned, void *);
static void (*video)(const void *, unsigned, unsigned, size_t);
static struct { char path[PATH_LEN], data[IMAGE_LEN]; size_t len; } drive[2];
static char disks[MAX_DISKS][PATH_LEN];
static unsigned num, index_, active;
static bool inserted[2];

static void eject(unsigned d) {
    if (drive[d].path[0]) {
        FILE *f = fopen(drive[d].path, "wb");
        if (f) {
            fwrite(drive[d].data, 1, drive[d].len, f);
            fclose(f);
        }
    }
    drive[d].path[0] = 0;
}

static const char *own_copy(const char *path) {
    static char own[PATH_LEN];
    struct variable var = {"fake_own_copies", NULL};
    const char *saves = NULL, *name = strrchr(path, '/') + 1, *dot = strrchr(name, '.'), *p;
    uint64_t hash = 1469598103934665603ull;
    char data[IMAGE_LEN];
    size_t len;
    FILE *f;
    if (!env(15, &var) || !var.value || !strcmp(var.value, "off") || !env(31, &saves) || !saves) return path;
    for (p = path; *p; p++) hash = (hash ^ (unsigned char)*p) * 1099511628211ull;
    snprintf(own, PATH_LEN, "%s/%.*s-%08x%s", saves, (int)(dot - name), name, (unsigned)(hash >> 32), dot);
    if (!strcmp(var.value, "sav")) snprintf(own, PATH_LEN, "%s/%s.sav", saves, name);
    if ((f = fopen(own, "rb"))) {
        fclose(f);
        return own;
    }
    if (!(f = fopen(path, "rb"))) return path;
    len = fread(data, 1, IMAGE_LEN, f);
    fclose(f);
    if (!(f = fopen(own, "wb"))) return path;
    fwrite(data, 1, len, f);
    fclose(f);
    return own;
}

static void insert(unsigned d, const char *path) {
    FILE *f;
    eject(d);
    path = own_copy(path);
    f = fopen(path, "rb");
    if (!f) return;
    drive[d].len = fread(drive[d].data, 1, IMAGE_LEN, f);
    fclose(f);
    snprintf(drive[d].path, PATH_LEN, "%s", path);
}

static void update_active(void) {
    struct variable var = {"fake_drive", NULL};
    if (env(15, &var) && var.value) active = strcmp(var.value, "first") == 0 ? 0 : 1;
}

static bool set_eject(bool ejected) {
    update_active();
    if (index_ == num) return true;
    if (ejected) eject(active);
    else insert(active, disks[index_]);
    inserted[active] = !ejected;
    return true;
}
static bool get_eject(void) { update_active(); return !inserted[active]; }
static unsigned get_index(void) { return index_; }
static bool set_index(unsigned i) { index_ = i; return true; }
static unsigned get_num(void) { return num; }
static bool add(void) { if (num >= MAX_DISKS) return false; num++; return true; }
static bool replace(unsigned i, const struct game_info *info) {
    if (!info) abort();
    snprintf(disks[i], PATH_LEN, "%s", info->path);
    return true;
}
static bool get_path(unsigned i, char *out, size_t len) {
    if (i >= num || !disks[i][0]) return false;
    snprintf(out, len, "%s", disks[i]);
    return true;
}
static bool get_label(unsigned i, char *out, size_t len) { (void)i; (void)out; (void)len; return false; }

void retro_set_environment(bool (*cb)(unsigned, void *)) {
    static const struct variable vars[] = {{"fake_drive", "Drive; second|first"},
                                           {"fake_own_copies", "Own copies; off|on|sav"}, {NULL, NULL}};
    env = cb;
    env(16, (void *)vars);
}
void retro_set_video_refresh(void (*cb)(const void *, unsigned, unsigned, size_t)) { video = cb; }
void retro_set_audio_sample(void (*cb)(int16_t, int16_t)) { (void)cb; }
void retro_set_audio_sample_batch(size_t (*cb)(const int16_t *, size_t)) { (void)cb; }
void retro_set_input_poll(void (*cb)(void)) { (void)cb; }
void retro_set_input_state(int16_t (*cb)(unsigned, unsigned, unsigned, unsigned)) { (void)cb; }
void retro_set_controller_port_device(unsigned port, unsigned device) { (void)port; (void)device; }
unsigned retro_api_version(void) { return 1; }
void retro_init(void) {
    static struct disk_control control = {set_eject, get_eject, get_index, set_index, get_num, replace, add,
                                          NULL, get_path, get_label};
    memset(drive, 0, sizeof drive);
    memset(disks, 0, sizeof disks);
    num = index_ = 0;
    active = 1;
    inserted[0] = inserted[1] = false;
    env(58, &control);
}
void retro_deinit(void) {}
void retro_get_system_info(struct system_info *info) {
    memset(info, 0, sizeof *info);
    info->name = "Two drives";
    info->version = "1";
    info->extensions = "dsk|cmd|m3u";
    info->need_fullpath = true;
}
void retro_get_system_av_info(struct av_info *info) {
    struct geometry g = {16, 16, 16, 16, 1.0f};
    memset(info, 0, sizeof *info);
    info->geometry = g;
    info->timing.fps = 60.0;
    info->timing.sample_rate = 44100.0;
}
bool retro_load_game(const struct game_info *info) {
    const char *ext = strrchr(info->path, '.');
    if (ext && !strcmp(ext, ".m3u")) {
        char line[PATH_LEN];
        int dir = (int)(strrchr(info->path, '/') - info->path);
        FILE *f = fopen(info->path, "r");
        if (!f) return false;
        while (num < MAX_DISKS && fgets(line, sizeof line, f)) {
            line[strcspn(line, "\r\n")] = 0;
            if (line[0] == '/') snprintf(disks[num++], PATH_LEN, "%s", line);
            else if (line[0]) snprintf(disks[num++], PATH_LEN, "%.*s/%.500s", dir, info->path, line);
        }
        fclose(f);
        insert(0, disks[0]);
        inserted[0] = true;
        if (num > 1) {
            insert(1, disks[1]);
            inserted[1] = true;
        }
    } else {
        insert(0, info->path);
    }
    return true;
}
bool retro_load_game_special(unsigned t, const struct game_info *i, size_t n) { (void)t; (void)i; (void)n; return false; }
void retro_unload_game(void) { eject(0); eject(1); }
void retro_run(void) {
    static uint16_t frame[16 * 16];
    if (drive[0].path[0]) drive[0].data[0] = 'S';
    video(frame, 16, 16, 32);
}
void retro_reset(void) {}
size_t retro_serialize_size(void) { return 0; }
bool retro_serialize(void *d, size_t n) { (void)d; (void)n; return false; }
bool retro_unserialize(const void *d, size_t n) { (void)d; (void)n; return false; }
void retro_cheat_reset(void) {}
void retro_cheat_set(unsigned i, bool e, const char *c) { (void)i; (void)e; (void)c; }
unsigned retro_get_region(void) { return 0; }
void *retro_get_memory_data(unsigned id) { (void)id; return NULL; }
size_t retro_get_memory_size(unsigned id) { (void)id; return 0; }
