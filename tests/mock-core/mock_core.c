/*
 * Deterministic mock libretro core for emu-rust tests (ADR 0009). Test code only, never shipped.
 *
 * The libretro declarations below were written from the public libretro API specification; libretro.h
 * itself is not vendored. Only the subset used here is declared (layouts must match libretro.h).
 *
 * Extended protocol (v2.0 / Atari ST, all OFF unless an environment variable is set, so the base behaviour
 * below and its image are unchanged). Variables are read with getenv() when the core is set up / loaded:
 *   MOCK_KEYBOARD   contains "cb"   -> SET_KEYBOARD_CALLBACK (12) registered; every event is recorded.
 *                   contains "poll" -> RETRO_DEVICE_KEYBOARD polled each run (ids 0..341).
 *                   "1" = both. Events may arrive between runs (same thread as retro_run assumed).
 *   MOCK_MOUSE      set (any value)  -> RETRO_DEVICE_MOUSE port 0 polled each run (X, Y accumulated).
 *   MOCK_DISK       "basic" -> SET_DISK_CONTROL_INTERFACE (13) only; "ext" -> asks GET_DISK_CONTROL_INTERFACE_VERSION
 *                   (57) and, when >= 1, SET_DISK_CONTROL_EXT_INTERFACE (58), else falls back to 13.
 *                   Up to 8 images; index == num means "no disk"; set_image_index / replace_image_index fail
 *                   unless the tray is ejected (like real cores). On load_game the content (or the images
 *                   listed by a .m3u, relative to its directory) becomes the image list when it is empty.
 *                   set_initial_image (58) is remembered and applied at load_game when the index is valid.
 *   MOCK_DISK_DUMP  set -> after every disk change `mock-disk.txt` is rewritten in GET_SAVE_DIRECTORY:
 *                   lines "interface=basic|ext", "ejected=0|1", "index=N", "num=N", "initial=N|-",
 *                   "image<i>=<path>|<label>" (label = file name without extension; empty for a freshly added slot).
 *   MOCK_DISK_REPLACE_CLOSED  set -> replace_image_index also works with the tray closed (genesis_plus_gx, picodrive:
 *                   the 7.0.1 multi-disc path appends discs without touching the tray).
 *   MOCK_DISK_NO_INITIAL  set (with MOCK_DISK=ext) -> the ext interface is registered with set_initial_image = NULL
 *                   (like puae): "initial=-" in the dump and band 3 cell 6 stays 0.
 *   MOCK_ENV_PROBE  set -> retro_set_environment also asks 28 GET_PERF_INTERFACE, 45 GET_VFS_INTERFACE,
 *                   46 GET_LED_INTERFACE and 64 SET_FASTFORWARDING_OVERRIDE (as puae does). The answers are logged
 *                   (INFO "mock core: env 28=0|1 45=.. 46=.. 64=..") and, with MOCK_DISK_DUMP, written at retro_init to
 *                   `mock-env.txt` in GET_SAVE_DIRECTORY ("env28=0|1" ...). No visible effect on the image.
 *   MOCK_NO_GAME    set -> SET_SUPPORT_NO_GAME answers true to the core (value true) and retro_load_game(NULL)
 *                   succeeds (seed 0); without it the core announces false and load_game(NULL) fails.
 * When any of MOCK_KEYBOARD / MOCK_MOUSE / MOCK_DISK / MOCK_NO_GAME is set, rows 0..39 of the 64x48 XRGB8888 image
 * are overwritten by a "register display": 5 bands of 8 rows (y = 8*band .. 8*band+7) split into 8 cells of
 * 8 px (x = 8*cell .. 8*cell+7). A cell holds one byte v as the gray pixel 0x00vvvvvv; read it at the cell
 * centre (x = 8*cell+4, y = 8*band+4). Multi-byte values are little-endian over consecutive cells.
 * Rows 40..47 keep the base pattern (frame counter / seed / pad), so the base fingerprint logic still applies there.
 *   band 0 keyboard callback: 0 events received (mod 256); 1-2 newest keycode (u16); 3 flags of the newest event
 *          (bit0 down, bit1 character != 0); 4-5 newest character (low 16 bits of the UTF-32 value);
 *          6-7 newest key_modifiers (u16).
 *   band 1 keyboard counters / polling: 0 number of keys polled down; 1-2 lowest polled keycode down (u16, 0 if none);
 *          3-4 highest polled keycode down (u16, 0 if none); 5 down events received (mod 256);
 *          6 up events received (mod 256); 7 events with a non-zero character (mod 256).
 *   band 2 mouse: 0-1 cumulative dx (int16, two's complement); 2-3 cumulative dy; 4 buttons held now (bit0 left,
 *          bit1 right, bit2 middle, bit3 wheel up, bit4 wheel down); 5 left presses (rising edges, mod 256);
 *          6 right presses; 7 wheel steps (up + down, mod 256).
 *   band 3 disk: 0 current index (255 when >= 255); 1 num images; 2 ejected (0/1); 3 successful set_image_index
 *          calls (mod 256); 4 low byte of FNV-1a of the current image path (0 when none); 5 same for the label;
 *          6 initial image index + 1 set by the frontend (0 = never); 7 flags: bit0 ext interface registered,
 *          bit1 content loaded with load_game(NULL), bit2 basic interface registered, bit3 replace_image_index
 *          called, bit4 add_image_index called.
 *   band 4 last 4 keycodes received by the callback, newest first, each u16 over 2 cells (cells 0-1 newest ... 6-7
 *          oldest); 0 when absent.
 * All state is reset by retro_init; counters keep running across retro_reset. The events are also logged
 * (INFO "mock core: key ..." / "mock core: disk ...") for the log tests.
 * 16-bit pixel variants quantize the gray cells (values are only exact with the default XRGB8888 build).
 *
 * Future-version protocol (v4.0 DOS, v5.0 CPC / C64, v6.0 GBA / 32X / Mega CD; each OFF unless its variable is
 * set, default behaviour unchanged). Files below are written with stdio into GET_SAVE_DIRECTORY (`save/`) unless noted.
 *   MOCK_VFS        set -> retro_set_environment asks GET_VFS_INTERFACE (45 | EXPERIMENTAL) for version 3. At load_game
 *                   `mock-vfs.txt` is written: "version=N|0" (0 = refused), then, through the VFS only: "opendir=ok|fail|
 *                   unsupported" + one "entry=<name>|d|f" per non-hidden entry of GET_SYSTEM_DIRECTORY, "write=<n>" /
 *                   "read=<text>" / "size=<n>" (file `mock-vfs-out.bin` in the system directory), "stat=<flags>:<size>".
 *                   Contains "thread" -> the stat is repeated from another thread: "thread_stat=<flags>:<size>".
 *   MOCK_TWO_DRIVES set -> disks and home folder as minivmac (babdf7b) handles them, through the VFS (asked as above) only:
 *                   load_game lists getenv("HOME"); the first retro_run puts the content in a drive, the second one
 *                   puts it in the next drive again (opened read-write, else read-only); every later run writes 'A' + i
 *                   at offset i from each writable drive i. The files are never closed. `mock-drives.txt`:
 *                   "home=<entries>|refused", "drives=N", "writable=N".
 *                   MOCK_VFS_OUTSIDE=<file> -> the second run also adds one letter per access granted.
 *                   "outside=", on that file: r(ead) w(rite) c(reate <file>.new) s(tat) k (mkdir) i (moved next to the
 *                   content) o (another file moved over it) d(elete) x (the content moved over it);
 *                   "inside=", next to the content: c(reate) k (mkdir) d(elete) m(ove), then on the content, open:
 *                   M(ove) O (another file moved over it) D(elete);
 *                   L and l: <content>.link moved then deleted, named with a final slash;
 *                   "system=": l(ist) the system folder, r(ead) and w(rite) mock.rom in it, R and W link.rom,
 *                   s and S mock-drives.txt in the save folder.
 *   MOCK_RESET_KEYS set -> retro_reset polls the keyboard (input_poll, then RETRO_DEVICE_KEYBOARD ids 0..341) and
 *                   rewrites `mock-reset.txt`: "resets=N", "shift=0|1" (Left or Right Shift down), "down=<csv keycodes>".
 *   MOCK_ANALOG     set -> retro_run reads RETRO_DEVICE_ANALOG on port <value> (a number, 0 if not numeric): sticks
 *                   (index 0 / 1, ids X / Y) and the 16 analog buttons (index 2, ids 0..15). `mock-analog.txt` is
 *                   rewritten when a value changes: "port=P", "left=x,y", "right=x,y", "buttons=v0,...,v15".
 *   MOCK_CONTROLLERS comma list of RETRO_DEVICE ids (e.g. "1,517", "1,261"; default list "1,517" when the value is "1")
 *                   -> at set_environment SET_CONTROLLER_INFO (35) declares those types ("Pad <id>") for ports 0 and 1
 *                   (array ended by a NULL `types` entry, like pcsx_rearmed / swanstation / mednafen_psx).
 *                   Every retro_set_controller_port_device call is APPENDED to `mock-controllers.txt`: "port=P device=D".
 *                   With ';' the list is given per port (e.g. "1;1;1,3": three ports, at most 4) instead.
 *   MOCK_PORT_INPUT set -> every retro_run rewrites `mock-ports.txt`, one line per port 0..2:
 *                   "port=P device=D pad=<joypad bits> keys=<ids held>", D the last device set on the port (0: none),
 *                   keys read with RETRO_DEVICE_KEYBOARD; " own=<ids>" read with D itself when D is a keyboard class.
 *   MOCK_FASTFORWARD comma list: "null" -> at set_environment SET_FASTFORWARDING_OVERRIDE (64) with NULL (support probe);
 *                   "load" -> same call with a struct at load_game; "run" -> struct at frame 5 (on) and frame 10 (off);
 *                   "get" -> GET_FASTFORWARDING (49 | EXPERIMENTAL) each run. `mock-ff.txt`: "null=", "load=", "run_on=",
 *                   "run_off=" (1 accepted, 0 refused, -1 not asked) and "get=" (0 / 1 value, -1 refused or not asked).
 *                   MOCK_FF_RATIO (strtod, default 2.0; "nan" and "-1" work) is the requested ratio.
 *   MOCK_SAVEDIR_VISIBLE set -> band 5 (rows 40..47) shows FNV-1a (32 bit, little-endian over cells 0-3) of the
 *                   GET_SAVE_DIRECTORY string and (cells 4-7) of GET_SYSTEM_DIRECTORY, queried at every run (0 if absent).
 *   MOCK_STATE_SIZE "A" or "A,B" (>= 64) -> retro_serialize_size returns A (B once the frame counter reaches 20) and the
 *                   core announces SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE (44).
 *   MOCK_STATE_SIZE_NOQUIRK set (with MOCK_STATE_SIZE) -> the same variable size but the quirk is NOT announced (VICE-like:
 *                   exercises CoreConfig::variable_state_size).
 *   MOCK_LOAD_ERROR set -> logs ERROR "mock core: error before load" at retro_init; at retro_load_game logs ERROR
 *                   "mock core: first error during load", ERROR <value> ("1" = "mock core: BIOS file missing"), WARN, then
 *                   fails; at retro_deinit logs ERROR "mock core: error after load".
 *   MOCK_FPS        strtod (default 60) -> retro_get_system_av_info fps (e.g. 70.09 for VGA); audio frames per run =
 *                   44100 / fps.
 *   MOCK_AV_CHANGE  strtod fps -> at frame 10 (once per load) SET_SYSTEM_AV_INFO (32) with that fps, same geometry.
 *   MOCK_REFUSE_REINIT set -> a static guard aborts the process when retro_init runs a second time in the same library
 *                   image (like dosbox_pure after deinit, ADR 0022). Only a fresh image (a private copy of the
 *                   library) has a clear guard. Read with getenv() at retro_init.
 *
 * v8.0 protocol (custom systems, ADR 0025; all OFF unless set, default behaviour and image unchanged; read with
 * getenv() at retro_set_environment, except MOCK_EXTENSIONS which is also read by retro_get_system_info):
 *   MOCK_HW_RENDER=<ctx>,<maj>,<min>  retro_load_game (after SET_PIXEL_FORMAT) sends SET_HW_RENDER (14) with
 *                   context_type <ctx> (libretro enum: 1 OPENGL, 2 OPENGLES2, 3 OPENGL_CORE, 4 OPENGLES3,
 *                   5 OPENGLES_VERSION, 6 VULKAN, 7 D3D11...), version <maj>.<min> (missing numbers = 0),
 *                   depth/stencil true. The frontend's answer is logged (INFO "mock core: SET_HW_RENDER ctx=C
 *                   V.V accepted=0|1"). A refusal alone is NOT fatal: the core falls back to software frames
 *                   (retro_load_game still succeeds). Never calls the core's context_reset itself.
 *   MOCK_HW_REQUIRED set (with MOCK_HW_RENDER) -> a refused SET_HW_RENDER makes retro_load_game fail (logs ERROR
 *                   "mock core: hardware rendering required"): the "load refused after a request" case.
 *   MOCK_HW_FRAME   set -> retro_run sends video_cb((void *)-1, W, H, 0) = RETRO_HW_FRAME_BUFFER_VALID instead of
 *                   the software frame (audio still produced).
 *   MOCK_NO_FRAME   set -> retro_run never calls video_cb (no frame at all; audio still produced).
 *   MOCK_CRASH_AT_FRAME=<n>  retro_run abort()s when the frame counter is >= n (0 = first run).
 *   MOCK_HANG_AT_FRAME=<n>   retro_run sleeps forever when the frame counter is >= n (0 = first run).
 *   MOCK_LOG_FLOOD  set -> 5000 INFO log lines (~100 bytes) at retro_load_game and 1000 per retro_run (through the
 *                   log callback, else stderr): a child whose output pipe is never drained must not block.
 *   MOCK_DESCRIPTORS set -> retro_load_game sends SET_INPUT_DESCRIPTORS (11) with 300 entries: [0] port 0 JOYPAD id 0
 *                   "Fire"; [1] id 1 "Jump" + BEL, ESC[31m, U+202E (control and bidi characters); [2] id 2 a
 *                   300-character text ('A' x 300); [3] id 3 empty text; [4..299] port (i % 2), JOYPAD, index 0,
 *                   id (i % 16), "Pad button <i>". Terminated by a NULL description as libretro requires.
 *   MOCK_EXTENSIONS=<list>   valid_extensions of retro_get_system_info (e.g. "pce|sgx|cue"; default "bin|md|mock";
 *                   at most 255 characters kept).
 *   MOCK_WRITE_CONTENT set -> retro_load_game appends "mock-wrote\n" to the content file (game->path, when given):
 *                   a frontend that must not change the game (dry run on a copy) is caught by a changed file.
 *   MOCK_WRITE_ENTRIES set -> same in every file listed by the content, when it is a .m3u ('#' lines skipped; relative
 *                   to its folder unless absolute), and in every image of the disk interface at the first retro_run.
 *
 * v8.5 protocol (arcade, vertical screens; all OFF unless set, default behaviour and image unchanged). Read with
 * getenv() at every retro_load_game (MOCK_ROTATION_RESET at retro_reset), so two games of one loaded core may differ:
 *   MOCK_ROTATION=<list>  comma list handled in order by retro_load_game, like a real arcade core: a number sends
 *                   SET_ROTATION (1) with it (quarter turns counter-clockwise; "4" is out of range on purpose), "null"
 *                   sends a NULL pointer, "fail" makes retro_load_game return false after what precedes.
 *                   E.g. "1", "0,1" (mame2003_plus tries 0 first), "1,4", "2,null", "3,fail".
 *   MOCK_ROTATION_RUN=<frame>,<list>  the same list, sent once by the first retro_run whose counter is >= <frame>,
 *                   before that run's image.
 *   MOCK_ROTATION_RESET=<list>  the same list, sent by every retro_reset.
 *                   Each answer is APPENDED to `mock-rotation.txt`: "load 1=1", "run 4=0", "reset null=0" (1 = true).
 *   MOCK_GEOMETRY=<w>x<h>[,<aspect>]  size (1..320 x 1..256) and announced aspect ratio (strtod; w/h when missing, "0"
 *                   = left to the frontend). The image is then a fixed coordinate chart: the pixel sent at column x of
 *                   row y is 0x00RRGGBB with RR = x & 255, GG = y, BB = x >> 8, identical at every frame, whatever the
 *                   pad, the options and the content. No symmetry, every pixel unique (exact in XRGB8888 only).
 *                   The core never turns it: like a real one, it announces its rotation and sends the image as is.
 *   MOCK_NOISE      set (with MOCK_GEOMETRY) -> pseudo-random pixels instead of the chart, the same at every frame.
 *   MOCK_DUPE_AT_FRAME=<n>  retro_run repeats the previous image, video_cb(NULL, w, h, 0), when the counter is >= n.
 *   MOCK_GEOMETRY_RESET=<w>x<h>[,<aspect>]  (with MOCK_GEOMETRY) retro_reset sends SET_GEOMETRY (37) with it, and the
 *                   image takes this size.
 *   MOCK_ARCADE_DIPS=<list>  board settings of an arcade game, declared during retro_load_game like fbneo does (v2
 *                   options, category "dipswitch"): "fbneo-dipswitch-mock-Demo_sounds" (Off | On, always),
 *                   "...-Coinage" (1 Coin 1 Credit | Free Play) when the list has "value", "...-Free_play" (Off | On)
 *                   when it has "named". The board only reads them at the end of retro_load_game and in retro_reset.
 *                   `mock-dips.txt` gets "reset" at every retro_reset and, at the first retro_run, one line with what
 *                   the board uses: "first coinage=... free_play=... demo=..." ("-" = not declared).
 *
 * Behaviour (documented in docs/design/phase2-frontend.md, "Core factice"):
 *  - 64x48 XRGB8888 image computed from a frame counter, a seed (FNV-1a of the content file), the option
 *    `mock_color` and the pad state of port 0. 735 audio frames per run (44100 Hz / 60 fps).
 *  - SAVE_RAM of 2 KiB; while Start is held, the frame counter is written to sram[0..4] and sram[4] = 0xA5.
 *  - Real 64-byte savestate: "MOCK", counter (u32 LE), seed (u32 LE), zero padding.
 *  - Options: v2 by default (1 category, 2 options) with fallback to v1 then to legacy SET_VARIABLES;
 *    -DMOCK_OPTIONS_V1 forces v1, -DMOCK_LEGACY_OPTIONS forces SET_VARIABLES.
 *  - GET_LOG_INTERFACE used (printf with arguments); SET_MESSAGE when the counter is 10.
 *  - load_game writes `mock-was-here.txt` into GET_SAVE_DIRECTORY.
 *   MOCK_PATH_ONLY  set -> handy-like: retro_load_game ignores game->data and GET_GAME_INFO_EXT and reads only
 *                   game->path; a path that cannot be opened makes the core abort() (handy answers true then
 *                   crashes natively). No path at all: returns false. Seed = FNV-1a of the file.
 *   MOCK_HANDY_DESCRIPTORS set -> retro_load_game sends SET_INPUT_DESCRIPTORS (11) with the 10 static entries of
 *                   handy, port 0 JOYPAD: Left "D-Pad Left", Up, Down, Right, B "B", A "A", L "Option 1",
 *                   R "Option 2", Start "Pause", Select "Rotate screen", then the {0} terminator.
 *  - -DMOCK_NEED_FULLPATH: need_fullpath = true (content is read from the path, data may be NULL).
 */
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#if !defined(_WIN32)
#include <unistd.h>
#endif

#if defined(_WIN32)
#define MOCK_API __declspec(dllexport)
#else
#define MOCK_API __attribute__((visibility("default")))
#endif

/* ---- libretro subset ---- */
#define RETRO_API_VERSION 1
#define RETRO_DEVICE_JOYPAD 1
#define RETRO_DEVICE_MOUSE 2
#define RETRO_DEVICE_KEYBOARD 3
#define RETRO_DEVICE_ANALOG 5
#define RETRO_DEVICE_ID_MOUSE_X 0
#define RETRO_DEVICE_ID_MOUSE_Y 1
#define RETRO_DEVICE_ID_MOUSE_LEFT 2
#define RETRO_DEVICE_ID_MOUSE_RIGHT 3
#define RETRO_DEVICE_ID_MOUSE_WHEELUP 4
#define RETRO_DEVICE_ID_MOUSE_WHEELDOWN 5
#define RETRO_DEVICE_ID_MOUSE_MIDDLE 6
#define RETROK_LAST 342
#define RETROK_RSHIFT 303
#define RETROK_LSHIFT 304
#define RETRO_DEVICE_ID_JOYPAD_START 3
#define RETRO_MEMORY_SAVE_RAM 0
#define RETRO_REGION_NTSC 0
#define RETRO_PIXEL_FORMAT_0RGB1555 0
#define RETRO_PIXEL_FORMAT_XRGB8888 1
#define RETRO_PIXEL_FORMAT_RGB565 2

#define RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS 11
#define RETRO_ENVIRONMENT_SET_HW_RENDER 14
#define RETRO_ENVIRONMENT_SET_ROTATION 1
#define RETRO_ENVIRONMENT_SET_GEOMETRY 37
#define RETRO_ENVIRONMENT_GET_CAN_DUPE 3
#define RETRO_ENVIRONMENT_SET_MESSAGE 6
#define RETRO_ENVIRONMENT_SET_DISK_CONTROL_INTERFACE 13
#define RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK 12
#define RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY 9
#define RETRO_ENVIRONMENT_SET_PIXEL_FORMAT 10
#define RETRO_ENVIRONMENT_GET_VARIABLE 15
#define RETRO_ENVIRONMENT_GET_VARIABLE_UPDATE 17
#define RETRO_ENVIRONMENT_SET_VARIABLES 16
#define RETRO_ENVIRONMENT_SET_SUPPORT_NO_GAME 18
#define RETRO_ENVIRONMENT_GET_LOG_INTERFACE 27
#define RETRO_ENVIRONMENT_SET_CONTROLLER_INFO 35
#define RETRO_ENVIRONMENT_GET_PERF_INTERFACE 28
#define RETRO_ENVIRONMENT_GET_VFS_INTERFACE 45
#define RETRO_ENVIRONMENT_GET_LED_INTERFACE 46
#define RETRO_ENVIRONMENT_SET_FASTFORWARDING_OVERRIDE 64
#define RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY 31
#define RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION 52
#define RETRO_ENVIRONMENT_SET_CORE_OPTIONS 53
#define RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2 67
#define RETRO_ENVIRONMENT_GET_DISK_CONTROL_INTERFACE_VERSION 57
#define RETRO_ENVIRONMENT_SET_DISK_CONTROL_EXT_INTERFACE 58
#define RETRO_ENVIRONMENT_SET_VARIABLE 70
#define RETRO_ENVIRONMENT_EXPERIMENTAL 0x10000
#define RETRO_ENVIRONMENT_SET_SYSTEM_AV_INFO 32
#define RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS 44
#define RETRO_ENVIRONMENT_GET_VFS_INTERFACE_X (45 | RETRO_ENVIRONMENT_EXPERIMENTAL)
#define RETRO_ENVIRONMENT_GET_FASTFORWARDING (49 | RETRO_ENVIRONMENT_EXPERIMENTAL)
#define RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE (1u << 2)
#define RETRO_VFS_FILE_ACCESS_READ 1u
#define RETRO_VFS_FILE_ACCESS_WRITE 2u
#define RETRO_VFS_FILE_ACCESS_READ_WRITE 3u
#define RETRO_VFS_FILE_ACCESS_UPDATE_EXISTING 4u

#define RETRO_NUM_CORE_OPTION_VALUES_MAX 128

enum retro_log_level { RETRO_LOG_DEBUG = 0, RETRO_LOG_INFO, RETRO_LOG_WARN, RETRO_LOG_ERROR };

typedef void (*retro_log_printf_t)(enum retro_log_level level, const char *fmt, ...);
struct retro_log_callback { retro_log_printf_t log; };

struct retro_message { const char *msg; unsigned frames; };
struct retro_variable { const char *key; const char *value; };

struct retro_core_option_value { const char *value; const char *label; };

struct retro_core_option_definition {
    const char *key;
    const char *desc;
    const char *info;
    struct retro_core_option_value values[RETRO_NUM_CORE_OPTION_VALUES_MAX];
    const char *default_value;
};

struct retro_core_option_v2_category { const char *key; const char *desc; const char *info; };

struct retro_core_option_v2_definition {
    const char *key;
    const char *desc;
    const char *desc_categorized;
    const char *info;
    const char *info_categorized;
    const char *category_key;
    struct retro_core_option_value values[RETRO_NUM_CORE_OPTION_VALUES_MAX];
    const char *default_value;
};

struct retro_core_options_v2 {
    struct retro_core_option_v2_category *categories;
    struct retro_core_option_v2_definition *definitions;
};

struct retro_game_geometry {
    unsigned base_width, base_height, max_width, max_height;
    float aspect_ratio;
};
struct retro_system_timing { double fps, sample_rate; };
struct retro_system_av_info { struct retro_game_geometry geometry; struct retro_system_timing timing; };

struct retro_system_info {
    const char *library_name;
    const char *library_version;
    const char *valid_extensions;
    bool need_fullpath;
    bool block_extract;
};

struct retro_game_info { const char *path; const void *data; size_t size; const void *meta; };

typedef void (*retro_keyboard_event_t)(bool down, unsigned keycode, uint32_t character, uint16_t key_modifiers);
struct retro_keyboard_callback { retro_keyboard_event_t callback; };

struct retro_disk_control_callback {
    bool (*set_eject_state)(bool ejected);
    bool (*get_eject_state)(void);
    unsigned (*get_image_index)(void);
    bool (*set_image_index)(unsigned index);
    unsigned (*get_num_images)(void);
    bool (*replace_image_index)(unsigned index, const struct retro_game_info *info);
    bool (*add_image_index)(void);
};
struct retro_disk_control_ext_callback {
    bool (*set_eject_state)(bool ejected);
    bool (*get_eject_state)(void);
    unsigned (*get_image_index)(void);
    bool (*set_image_index)(unsigned index);
    unsigned (*get_num_images)(void);
    bool (*replace_image_index)(unsigned index, const struct retro_game_info *info);
    bool (*add_image_index)(void);
    bool (*set_initial_image)(unsigned index, const char *path);
    bool (*get_image_path)(unsigned index, char *path, size_t len);
    bool (*get_image_label)(unsigned index, char *label, size_t len);
};

/* VFS v3 (layout from libretro.h: v1 up to rename, v2 adds truncate, v3 the rest). */
struct retro_vfs_file_handle;
struct retro_vfs_dir_handle;
struct retro_vfs_interface {
    const char *(*get_path)(struct retro_vfs_file_handle *stream);
    struct retro_vfs_file_handle *(*open)(const char *path, unsigned mode, unsigned hints);
    int (*close)(struct retro_vfs_file_handle *stream);
    int64_t (*size)(struct retro_vfs_file_handle *stream);
    int64_t (*tell)(struct retro_vfs_file_handle *stream);
    int64_t (*seek)(struct retro_vfs_file_handle *stream, int64_t offset, int seek_position);
    int64_t (*read)(struct retro_vfs_file_handle *stream, void *s, uint64_t len);
    int64_t (*write)(struct retro_vfs_file_handle *stream, const void *s, uint64_t len);
    int (*flush)(struct retro_vfs_file_handle *stream);
    int (*remove)(const char *path);
    int (*rename)(const char *old_path, const char *new_path);
    int64_t (*truncate)(struct retro_vfs_file_handle *stream, int64_t length);
    int (*stat)(const char *path, int32_t *size);
    int (*mkdir)(const char *dir);
    struct retro_vfs_dir_handle *(*opendir)(const char *dir, bool include_hidden);
    bool (*readdir)(struct retro_vfs_dir_handle *dirstream);
    const char *(*dirent_get_name)(struct retro_vfs_dir_handle *dirstream);
    bool (*dirent_is_dir)(struct retro_vfs_dir_handle *dirstream);
    int (*closedir)(struct retro_vfs_dir_handle *dirstream);
};
struct retro_vfs_interface_info {
    uint32_t required_interface_version;
    struct retro_vfs_interface *iface;
};
struct retro_fastforwarding_override {
    float ratio;
    bool fastforward;
    bool notification;
    bool inhibit_toggle;
};

typedef bool (*retro_environment_t)(unsigned cmd, void *data);
typedef void (*retro_video_refresh_t)(const void *data, unsigned width, unsigned height, size_t pitch);
typedef void (*retro_audio_sample_t)(int16_t left, int16_t right);
typedef size_t (*retro_audio_sample_batch_t)(const int16_t *data, size_t frames);
typedef void (*retro_input_poll_t)(void);
typedef int16_t (*retro_input_state_t)(unsigned port, unsigned device, unsigned index, unsigned id);

/* ---- mock state ---- */
#define WIDTH 64u
#define HEIGHT 48u
/* Largest image of MOCK_GEOMETRY. */
#define MAX_WIDTH 320u
#define MAX_HEIGHT 256u
#define AUDIO_FRAMES_DEFAULT 735u
#define AUDIO_FRAMES_MAX 1024u
#define SRAM_SIZE 2048u
#define STATE_SIZE 64u

static retro_environment_t env_cb;
static retro_video_refresh_t video_cb;
static retro_audio_sample_batch_t audio_batch_cb;
static retro_input_poll_t poll_cb;
static retro_input_state_t input_cb;
static retro_log_printf_t log_cb;

static uint32_t counter;
static uint32_t seed;
static bool game_loaded;
static uint8_t sram[SRAM_SIZE];
static unsigned img_w = WIDTH, img_h = HEIGHT;
static float img_aspect = (float)WIDTH / (float)HEIGHT;
static uint32_t frame_pixels[MAX_WIDTH * MAX_HEIGHT];
static int16_t audio_buf[AUDIO_FRAMES_MAX * 2];
static unsigned audio_frames = AUDIO_FRAMES_DEFAULT;

/* -DMOCK_PIXEL_RGB565 / -DMOCK_PIXEL_1555: the same image quantized to 16 bits, rows padded by 8 bytes. */
#if defined(MOCK_PIXEL_RGB565)
#define PIXEL_FORMAT RETRO_PIXEL_FORMAT_RGB565
#define PIXEL_16 1
#elif defined(MOCK_PIXEL_1555)
#define PIXEL_FORMAT RETRO_PIXEL_FORMAT_0RGB1555
#define PIXEL_16 1
#else
#define PIXEL_FORMAT RETRO_PIXEL_FORMAT_XRGB8888
#endif
#ifdef PIXEL_16
#define ROW_PAD_U16 4u
static uint16_t frame_pixels16[(MAX_WIDTH + ROW_PAD_U16) * MAX_HEIGHT];
#endif

/* -DMOCK_DYNAMIC_OPTIONS: once the counter reaches 20 the core sets mock_color=blue itself (SET_VARIABLE);
 * each time GET_VARIABLE_UPDATE reports a frontend change, a message is emitted. */
#ifdef MOCK_DYNAMIC_OPTIONS
static bool dynamic_done;
#endif

#ifdef MOCK_NEED_FULLPATH
#define NEED_FULLPATH true
#else
#define NEED_FULLPATH false
#endif

/* ---- options ---- */
#define COLOR_VALUES \
    { { "red", "Red" }, { "green", "Green" }, { "blue", "Blue" } }
#define SPEED_VALUES \
    { { "1", "x1" }, { "2", "x2" }, { "3", "x3" } }

#if !defined(MOCK_LEGACY_OPTIONS) && !defined(MOCK_OPTIONS_V1)
static struct retro_core_option_v2_category categories_v2[] = {
    { "video", "Video", "Video related options." },
    { NULL, NULL, NULL },
};
static struct retro_core_option_v2_definition definitions_v2[] = {
    { "mock_color", "Color", "Video color", "Dominant color channel of the image.",
      "Dominant color channel of the image.", "video", COLOR_VALUES, "red" },
    { "mock_speed", "Speed", "Frame speed", "Counter increment per frame.",
      "Counter increment per frame.", "video", SPEED_VALUES, "1" },
    { NULL, NULL, NULL, NULL, NULL, NULL, { { NULL, NULL } }, NULL },
};
static struct retro_core_options_v2 options_v2 = { categories_v2, definitions_v2 };
#endif

#if !defined(MOCK_LEGACY_OPTIONS)
static struct retro_core_option_definition definitions_v1[] = {
    { "mock_color", "Color", "Dominant color channel of the image.", COLOR_VALUES, "red" },
    { "mock_speed", "Speed", "Counter increment per frame.", SPEED_VALUES, "1" },
    { NULL, NULL, NULL, { { NULL, NULL } }, NULL },
};
#endif

static void declare_options(void) {
#if defined(MOCK_LEGACY_OPTIONS)
    static const struct retro_variable vars[] = {
        { "mock_color", "Color; red|green|blue" },
        { "mock_speed", "Speed; 1|2|3" },
        { NULL, NULL },
    };
    env_cb(RETRO_ENVIRONMENT_SET_VARIABLES, (void *)vars);
#else
#if !defined(MOCK_OPTIONS_V1)
    unsigned version = 0;
    if (!env_cb(RETRO_ENVIRONMENT_GET_CORE_OPTIONS_VERSION, &version)) version = 0;
    if (version >= 2 && env_cb(RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2, &options_v2)) return;
#endif
    if (env_cb(RETRO_ENVIRONMENT_SET_CORE_OPTIONS, definitions_v1)) return;
    {
        static const struct retro_variable vars[] = {
            { "mock_color", "Color; red|green|blue" },
            { "mock_speed", "Speed; 1|2|3" },
            { NULL, NULL },
        };
        env_cb(RETRO_ENVIRONMENT_SET_VARIABLES, (void *)vars);
    }
#endif
}

static const char *get_option(const char *key, const char *fallback) {
    struct retro_variable var = { key, NULL };
    if (env_cb && env_cb(RETRO_ENVIRONMENT_GET_VARIABLE, &var) && var.value) return var.value;
    return fallback;
}

static void put_u32(uint8_t *p, uint32_t v) {
    p[0] = (uint8_t)v; p[1] = (uint8_t)(v >> 8); p[2] = (uint8_t)(v >> 16); p[3] = (uint8_t)(v >> 24);
}
static uint32_t get_u32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint32_t fnv1a(uint32_t h, const uint8_t *data, size_t len) {
    size_t i;
    for (i = 0; i < len; i++) { h ^= data[i]; h *= 16777619u; }
    return h;
}

/* ---- extended protocol (see header) ---- */
#define MAX_DISKS 8u
#define DISK_PATH_MAX 512u
#define CELL 8u
#define BANDS 5u

static bool kb_cb_on, kb_poll_on, mouse_on, no_game_on, disk_dump, mock_visible;
static int disk_mode; /* 0 off, 1 basic, 2 ext */
static bool disk_ext_registered, disk_basic_registered, loaded_no_game, replace_called, add_called;

static uint8_t kb_events;
static uint8_t kb_down_events, kb_up_events, kb_char_events;
static unsigned kb_ring[4];
static unsigned kb_last_flags, kb_last_mods;
static uint32_t kb_last_char;
static unsigned kb_polled_count, kb_polled_lo, kb_polled_hi;

static int32_t mouse_dx, mouse_dy;
static unsigned mouse_buttons, mouse_left_presses, mouse_right_presses, mouse_wheel_steps;
static bool mouse_prev_left, mouse_prev_right;

static char disk_path[MAX_DISKS][DISK_PATH_MAX];
static char disk_label[MAX_DISKS][DISK_PATH_MAX];
static unsigned disk_num, disk_index, disk_set_calls;
static bool disk_ejected;
static bool initial_set;
static bool no_initial_on, env_probe_on, replace_closed_on;
static int probe_answer[4]; /* 28, 45, 46, 64 */
static unsigned initial_index;
static char initial_path[DISK_PATH_MAX];

static bool env_flag(const char *name) {
    const char *v = getenv(name);
    return v && v[0];
}

static void read_protocol_env(void) {
    const char *kb = getenv("MOCK_KEYBOARD");
    const char *disk = getenv("MOCK_DISK");
    kb_cb_on = kb && (!strcmp(kb, "1") || strstr(kb, "cb"));
    kb_poll_on = kb && (!strcmp(kb, "1") || strstr(kb, "poll"));
    mouse_on = env_flag("MOCK_MOUSE");
    no_game_on = env_flag("MOCK_NO_GAME");
    disk_dump = env_flag("MOCK_DISK_DUMP");
    no_initial_on = env_flag("MOCK_DISK_NO_INITIAL");
    replace_closed_on = env_flag("MOCK_DISK_REPLACE_CLOSED");
    env_probe_on = env_flag("MOCK_ENV_PROBE");
    disk_mode = !disk ? 0 : !strcmp(disk, "ext") ? 2 : disk[0] ? 1 : 0;
    mock_visible = kb_cb_on || kb_poll_on || mouse_on || no_game_on || disk_mode != 0;
}

static void reset_protocol_state(void) {
    kb_events = kb_down_events = kb_up_events = kb_char_events = 0;
    memset(kb_ring, 0, sizeof kb_ring);
    kb_last_flags = kb_last_mods = 0;
    kb_last_char = 0;
    mouse_dx = mouse_dy = 0;
    mouse_buttons = mouse_left_presses = mouse_right_presses = mouse_wheel_steps = 0;
    mouse_prev_left = mouse_prev_right = false;
    memset(disk_path, 0, sizeof disk_path);
    memset(disk_label, 0, sizeof disk_label);
    disk_num = disk_index = disk_set_calls = 0;
    disk_ejected = false;
    initial_set = false;
    initial_index = 0;
    initial_path[0] = 0;
    loaded_no_game = replace_called = add_called = false;
}

static void mock_keyboard_event(bool down, unsigned keycode, uint32_t character, uint16_t key_modifiers) {
    kb_events++;
    if (down) kb_down_events++; else kb_up_events++;
    if (character) kb_char_events++;
    kb_ring[3] = kb_ring[2]; kb_ring[2] = kb_ring[1]; kb_ring[1] = kb_ring[0]; kb_ring[0] = keycode & 0xFFFFu;
    kb_last_flags = (down ? 1u : 0u) | (character ? 2u : 0u);
    kb_last_char = character;
    kb_last_mods = key_modifiers;
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: key %s code=%u char=%u mods=%u\n", down ? "down" : "up", keycode,
                       (unsigned)character, (unsigned)key_modifiers);
}

/* File name without directory and extension, bounded copy. */
static void label_from_path(const char *path, char *out, size_t cap) {
    const char *base = path, *p, *dot;
    size_t n;
    for (p = path; *p; p++)
        if (*p == '/' || *p == '\\') base = p + 1;
    dot = strrchr(base, '.');
    n = dot && dot != base ? (size_t)(dot - base) : strlen(base);
    if (n >= cap) n = cap - 1;
    memcpy(out, base, n);
    out[n] = 0;
}

static void set_disk_slot(unsigned i, const char *path) {
    snprintf(disk_path[i], DISK_PATH_MAX, "%s", path ? path : "");
    label_from_path(disk_path[i], disk_label[i], DISK_PATH_MAX);
}

static void disk_changed(void) {
    const char *save_dir = NULL;
    char path[1024];
    FILE *f;
    unsigned i;
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: disk ejected=%d index=%u num=%u\n", disk_ejected, disk_index, disk_num);
    if (!disk_dump || !env_cb || !env_cb(RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY, &save_dir) || !save_dir) return;
    snprintf(path, sizeof path, "%s/mock-disk.txt", save_dir);
    f = fopen(path, "wb");
    if (!f) return;
    fprintf(f, "interface=%s\nejected=%d\nindex=%u\nnum=%u\n", disk_ext_registered ? "ext" : "basic", disk_ejected,
            disk_index, disk_num);
    if (initial_set) fprintf(f, "initial=%u\n", initial_index); else fputs("initial=-\n", f);
    for (i = 0; i < disk_num; i++) fprintf(f, "image%u=%s|%s\n", i, disk_path[i], disk_label[i]);
    fclose(f);
}

static bool disk_set_eject_state(bool ejected) { disk_ejected = ejected; disk_changed(); return true; }
static bool disk_get_eject_state(void) { return disk_ejected; }
static unsigned disk_get_image_index(void) { return disk_index; }
static bool disk_set_image_index(unsigned index) {
    if (!disk_ejected || index > disk_num) return false;
    disk_index = index;
    disk_set_calls++;
    disk_changed();
    return true;
}
static unsigned disk_get_num_images(void) { return disk_num; }
static bool disk_replace_image_index(unsigned index, const struct retro_game_info *info) {
    unsigned i;
    if ((!disk_ejected && !replace_closed_on) || index >= disk_num) return false;
    replace_called = true;
    if (!info) { /* removal: later images shift down */
        for (i = index; i + 1 < disk_num; i++) {
            memcpy(disk_path[i], disk_path[i + 1], DISK_PATH_MAX);
            memcpy(disk_label[i], disk_label[i + 1], DISK_PATH_MAX);
        }
        disk_num--;
        disk_path[disk_num][0] = 0;
        disk_label[disk_num][0] = 0;
        if (disk_index > disk_num) disk_index = disk_num;
    } else {
        set_disk_slot(index, info->path);
    }
    disk_changed();
    return true;
}
static bool disk_add_image_index(void) {
    if (disk_num >= MAX_DISKS) return false;
    add_called = true;
    disk_path[disk_num][0] = 0;
    disk_label[disk_num][0] = 0;
    disk_num++;
    disk_changed();
    return true;
}
static bool disk_set_initial_image(unsigned index, const char *path) {
    initial_set = true;
    initial_index = index;
    snprintf(initial_path, sizeof initial_path, "%s", path ? path : "");
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: initial image %u %s\n", index, initial_path);
    return true;
}
static bool disk_get_image_path(unsigned index, char *path, size_t len) {
    if (index >= disk_num || !disk_path[index][0] || !path || !len) return false;
    snprintf(path, len, "%s", disk_path[index]);
    return true;
}
static bool disk_get_image_label(unsigned index, char *label, size_t len) {
    if (index >= disk_num || !disk_label[index][0] || !label || !len) return false;
    snprintf(label, len, "%s", disk_label[index]);
    return true;
}

static void register_disk_interface(void) {
    static struct retro_disk_control_callback basic = {
        disk_set_eject_state, disk_get_eject_state, disk_get_image_index, disk_set_image_index,
        disk_get_num_images, disk_replace_image_index, disk_add_image_index,
    };
    static struct retro_disk_control_ext_callback ext = {
        disk_set_eject_state, disk_get_eject_state, disk_get_image_index, disk_set_image_index,
        disk_get_num_images, disk_replace_image_index, disk_add_image_index,
        disk_set_initial_image, disk_get_image_path, disk_get_image_label,
    };
    ext.set_initial_image = no_initial_on ? NULL : disk_set_initial_image;
    if (disk_mode == 2) {
        unsigned version = 0;
        if (!env_cb(RETRO_ENVIRONMENT_GET_DISK_CONTROL_INTERFACE_VERSION, &version)) version = 0;
        if (version >= 1 && env_cb(RETRO_ENVIRONMENT_SET_DISK_CONTROL_EXT_INTERFACE, &ext)) {
            disk_ext_registered = true;
            return;
        }
    }
    if (env_cb(RETRO_ENVIRONMENT_SET_DISK_CONTROL_INTERFACE, &basic)) disk_basic_registered = true;
}

/* Fills the disk list from the loaded content: a .m3u lists images (relative to its directory), anything else
 * is a single image. `text` is the playlist body (may be NULL when unreadable). */
static void disk_populate(const char *path, const char *text) {
    size_t plen = path ? strlen(path) : 0;
    if (disk_num != 0) return;
    if (plen > 4 && !strcmp(path + plen - 4, ".m3u") && text) {
        char dir[DISK_PATH_MAX];
        const char *p = text, *slash = NULL, *q;
        size_t dlen;
        for (q = path; *q; q++)
            if (*q == '/' || *q == '\\') slash = q;
        dlen = slash ? (size_t)(slash - path) + 1 : 0;
        if (dlen >= sizeof dir) dlen = sizeof dir - 1;
        memcpy(dir, path, dlen);
        dir[dlen] = 0;
        while (*p && disk_num < MAX_DISKS) {
            char line[DISK_PATH_MAX];
            size_t n = 0;
            while (*p && *p != '\n' && *p != '\r') { if (n + 1 < sizeof line) line[n++] = *p; p++; }
            while (*p == '\n' || *p == '\r') p++;
            line[n] = 0;
            if (!line[0] || line[0] == '#') continue;
            if (line[0] == '/' || (line[0] && line[1] == ':')) set_disk_slot(disk_num, line);
            else {
                char full[2 * DISK_PATH_MAX];
                snprintf(full, sizeof full, "%s%s", dir, line);
                set_disk_slot(disk_num, full);
            }
            disk_num++;
        }
    } else if (path) {
        set_disk_slot(0, path);
        disk_num = 1;
    }
    disk_index = 0;
    if (disk_ext_registered && initial_set && initial_index < disk_num) disk_index = initial_index;
    disk_ejected = false;
    disk_changed();
}

static uint8_t fnv_low(const char *s) {
    return s[0] ? (uint8_t)fnv1a(2166136261u, (const uint8_t *)s, strlen(s)) : 0;
}

static void poll_protocol_inputs(void) {
    unsigned i;
    if (kb_poll_on) {
        kb_polled_count = 0;
        kb_polled_lo = kb_polled_hi = 0;
        for (i = 0; i < RETROK_LAST; i++) {
            if (!input_cb(0, RETRO_DEVICE_KEYBOARD, 0, i)) continue;
            if (kb_polled_count == 0) kb_polled_lo = i;
            kb_polled_hi = i;
            kb_polled_count++;
        }
    }
    if (mouse_on) {
        bool left = input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_LEFT) != 0;
        bool right = input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_RIGHT) != 0;
        bool middle = input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_MIDDLE) != 0;
        bool up = input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_WHEELUP) != 0;
        bool down = input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_WHEELDOWN) != 0;
        mouse_dx += input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_X);
        mouse_dy += input_cb(0, RETRO_DEVICE_MOUSE, 0, RETRO_DEVICE_ID_MOUSE_Y);
        if (left && !mouse_prev_left) mouse_left_presses++;
        if (right && !mouse_prev_right) mouse_right_presses++;
        if (up) mouse_wheel_steps++;
        if (down) mouse_wheel_steps++;
        mouse_prev_left = left;
        mouse_prev_right = right;
        mouse_buttons = (left ? 1u : 0u) | (right ? 2u : 0u) | (middle ? 4u : 0u) | (up ? 8u : 0u) | (down ? 16u : 0u);
    }
}

static void put_cell(uint32_t *img, unsigned band, unsigned cell, unsigned value) {
    unsigned x, y;
    uint32_t v = value & 0xFFu;
    uint32_t px = (v << 16) | (v << 8) | v;
    for (y = 0; y < CELL; y++)
        for (x = 0; x < CELL; x++) img[(band * CELL + y) * WIDTH + cell * CELL + x] = px;
}
static void put_cell16(uint32_t *img, unsigned band, unsigned cell, unsigned value) {
    put_cell(img, band, cell, value);
    put_cell(img, band, cell + 1, value >> 8);
}

static void draw_registers(uint32_t *img) {
    unsigned i;
    /* band 0 */
    put_cell(img, 0, 0, kb_events);
    put_cell16(img, 0, 1, kb_ring[0]);
    put_cell(img, 0, 3, kb_last_flags);
    put_cell16(img, 0, 4, kb_last_char & 0xFFFFu);
    put_cell16(img, 0, 6, kb_last_mods);
    /* band 1 */
    put_cell(img, 1, 0, kb_polled_count);
    put_cell16(img, 1, 1, kb_polled_lo);
    put_cell16(img, 1, 3, kb_polled_hi);
    put_cell(img, 1, 5, kb_down_events);
    put_cell(img, 1, 6, kb_up_events);
    put_cell(img, 1, 7, kb_char_events);
    /* band 2 */
    put_cell16(img, 2, 0, (unsigned)(mouse_dx & 0xFFFF));
    put_cell16(img, 2, 2, (unsigned)(mouse_dy & 0xFFFF));
    put_cell(img, 2, 4, mouse_buttons);
    put_cell(img, 2, 5, mouse_left_presses);
    put_cell(img, 2, 6, mouse_right_presses);
    put_cell(img, 2, 7, mouse_wheel_steps);
    /* band 3 */
    put_cell(img, 3, 0, disk_index >= 255 ? 255 : disk_index);
    put_cell(img, 3, 1, disk_num);
    put_cell(img, 3, 2, disk_ejected ? 1 : 0);
    put_cell(img, 3, 3, disk_set_calls);
    put_cell(img, 3, 4, disk_index < disk_num ? fnv_low(disk_path[disk_index]) : 0);
    put_cell(img, 3, 5, disk_index < disk_num ? fnv_low(disk_label[disk_index]) : 0);
    put_cell(img, 3, 6, initial_set ? initial_index + 1 : 0);
    put_cell(img, 3, 7, (disk_ext_registered ? 1u : 0u) | (loaded_no_game ? 2u : 0u) | (disk_basic_registered ? 4u : 0u) |
                            (replace_called ? 8u : 0u) | (add_called ? 16u : 0u));
    /* band 4 */
    for (i = 0; i < 4; i++) put_cell16(img, 4, 2 * i, kb_ring[i]);
}

static void probe_environment(void) {
    /* Zeroed scratch large enough for the perf / VFS / LED structs: a frontend that answers true would fill it. */
    static union { unsigned char raw[1024]; void *align; } scratch;
    static bool fast = false;
    memset(scratch.raw, 0, sizeof scratch.raw);
    probe_answer[0] = env_cb(RETRO_ENVIRONMENT_GET_PERF_INTERFACE, scratch.raw);
    probe_answer[1] = env_cb(RETRO_ENVIRONMENT_GET_VFS_INTERFACE, scratch.raw);
    probe_answer[2] = env_cb(RETRO_ENVIRONMENT_GET_LED_INTERFACE, scratch.raw);
    probe_answer[3] = env_cb(RETRO_ENVIRONMENT_SET_FASTFORWARDING_OVERRIDE, &fast);
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: env 28=%d 45=%d 46=%d 64=%d\n", probe_answer[0], probe_answer[1],
                       probe_answer[2], probe_answer[3]);
}

static void dump_probe(void) {
    const char *save_dir = NULL;
    char path[DISK_PATH_MAX + 32];
    FILE *f;
    if (!env_probe_on || !disk_dump || !env_cb || !env_cb(RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY, &save_dir) || !save_dir) return;
    snprintf(path, sizeof path, "%s/mock-env.txt", save_dir);
    f = fopen(path, "w");
    if (!f) return;
    fprintf(f, "env28=%d\nenv45=%d\nenv46=%d\nenv64=%d\n", probe_answer[0], probe_answer[1], probe_answer[2], probe_answer[3]);
    fclose(f);
}

/* ---- future-version protocol (see header) ---- */
#if !defined(_WIN32)
#include <pthread.h>
#define MOCK_HAVE_THREADS 1
#endif

static bool vfs_on, vfs_thread_on, reset_keys_on, analog_on, savedir_on, load_error_on;
static bool ff_null_on, ff_load_on, ff_run_on, ff_get_on;
static unsigned analog_port, reset_count, state_size_a, state_size_b, ff_stage;
static double mock_fps = 60.0, av_change_fps;
static float ff_ratio = 2.0f;
static const char *load_error_text;
static struct retro_vfs_interface *vfs;
static uint32_t vfs_version;
static int ff_res[4] = { -1, -1, -1, -1 }; /* null, load, run_on, run_off */
static int ff_get_value = -1;
static bool av_change_done;

static double env_double(const char *name, double fallback) {
    const char *v = getenv(name);
    char *end = NULL;
    double d;
    if (!v || !v[0]) return fallback;
    d = strtod(v, &end);
    return end == v ? fallback : d;
}

static void read_future_env(void) {
    const char *v = getenv("MOCK_VFS");
    const char *ff = getenv("MOCK_FASTFORWARD");
    const char *an = getenv("MOCK_ANALOG");
    const char *st = getenv("MOCK_STATE_SIZE");
    vfs_on = v && v[0];
    vfs_thread_on = v && strstr(v, "thread");
    reset_keys_on = env_flag("MOCK_RESET_KEYS");
    analog_on = an && an[0];
    analog_port = analog_on ? (unsigned)strtoul(an, NULL, 10) % 8u : 0;
    ff_null_on = ff && strstr(ff, "null");
    ff_load_on = ff && strstr(ff, "load");
    ff_run_on = ff && strstr(ff, "run");
    ff_get_on = ff && strstr(ff, "get");
    ff_ratio = (float)env_double("MOCK_FF_RATIO", 2.0);
    savedir_on = env_flag("MOCK_SAVEDIR_VISIBLE");
    state_size_a = state_size_b = 0;
    if (st && st[0]) {
        char *end = NULL;
        unsigned long a = strtoul(st, &end, 10), b = 0;
        if (end && *end == ',') b = strtoul(end + 1, NULL, 10);
        state_size_a = a < STATE_SIZE ? STATE_SIZE : a > (1ul << 20) ? (1u << 20) : (unsigned)a;
        state_size_b = b == 0 ? 0 : b < STATE_SIZE ? STATE_SIZE : b > (1ul << 20) ? (1u << 20) : (unsigned)b;
    }
    load_error_on = env_flag("MOCK_LOAD_ERROR");
    load_error_text = load_error_on ? (strcmp(getenv("MOCK_LOAD_ERROR"), "1") ? getenv("MOCK_LOAD_ERROR")
                                                                             : "mock core: BIOS file missing")
                                    : NULL;
    mock_fps = env_double("MOCK_FPS", 60.0);
    if (!(mock_fps > 1.0 && mock_fps < 1000.0)) mock_fps = 60.0;
    av_change_fps = env_double("MOCK_AV_CHANGE", 0.0);
    if (!(av_change_fps > 1.0 && av_change_fps < 1000.0)) av_change_fps = 0.0;
    audio_frames = (unsigned)(44100.0 / mock_fps + 0.5);
    if (audio_frames < 1) audio_frames = 1;
    if (audio_frames > AUDIO_FRAMES_MAX) audio_frames = AUDIO_FRAMES_MAX;
}

/* Path of `name` inside GET_SAVE_DIRECTORY; false when the frontend gives none. */
static bool save_file_path(const char *name, char *out, size_t cap) {
    const char *dir = NULL;
    if (!env_cb || !env_cb(RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY, &dir) || !dir) return false;
    snprintf(out, cap, "%s/%s", dir, name);
    return true;
}

/* -- VFS -- */
static void vfs_request(void) {
    struct retro_vfs_interface_info info;
    info.required_interface_version = 3;
    info.iface = NULL;
    vfs = NULL;
    vfs_version = 0;
    if (env_cb(RETRO_ENVIRONMENT_GET_VFS_INTERFACE_X, &info) && info.iface) {
        vfs = info.iface;
        vfs_version = info.required_interface_version;
    }
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: vfs version %u\n", (unsigned)vfs_version);
}

#ifdef MOCK_HAVE_THREADS
struct vfs_job { char path[1100]; int flags; int32_t size; };
static void *vfs_thread_main(void *arg) {
    struct vfs_job *job = (struct vfs_job *)arg;
    job->size = -1;
    job->flags = vfs->stat(job->path, &job->size);
    return NULL;
}
#endif

static void vfs_exercise(void) {
    const char *sys_dir = NULL;
    char out[1100], file[1100];
    FILE *f;
    struct retro_vfs_file_handle *h;
    int32_t size = -1;
    if (!vfs_on || !save_file_path("mock-vfs.txt", out, sizeof out)) return;
    f = fopen(out, "w");
    if (!f) return;
    fprintf(f, "version=%u\n", (unsigned)(vfs ? vfs_version : 0));
    if (!vfs || vfs_version < 3 || !env_cb(RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY, &sys_dir) || !sys_dir) {
        fprintf(f, "opendir=unsupported\n");
        fclose(f);
        return;
    }
    {
        struct retro_vfs_dir_handle *d = vfs->opendir(sys_dir, false);
        if (!d) fprintf(f, "opendir=fail\n");
        else {
            fprintf(f, "opendir=ok\n");
            while (vfs->readdir(d))
                fprintf(f, "entry=%s|%c\n", vfs->dirent_get_name(d), vfs->dirent_is_dir(d) ? 'd' : 'f');
            vfs->closedir(d);
        }
    }
    snprintf(file, sizeof file, "%s/mock-vfs-out.bin", sys_dir);
    h = vfs->open(file, RETRO_VFS_FILE_ACCESS_WRITE, 0);
    if (h) {
        fprintf(f, "write=%d\n", (int)vfs->write(h, "vfs-ok", 6));
        vfs->close(h);
    } else fprintf(f, "write=-1\n");
    h = vfs->open(file, RETRO_VFS_FILE_ACCESS_READ, 0);
    if (h) {
        char buf[32];
        int64_t n;
        fprintf(f, "size=%d\n", (int)vfs->size(h));
        n = vfs->read(h, buf, sizeof buf - 1);
        buf[n > 0 ? n : 0] = 0;
        fprintf(f, "read=%s\n", buf);
        vfs->close(h);
    } else fprintf(f, "read=-1\n");
    {
        int flags = vfs->stat(file, &size); /* sequenced before the printf: argument order is unspecified */
        fprintf(f, "stat=%d:%d\n", flags, (int)size);
    }
#ifdef MOCK_HAVE_THREADS
    if (vfs_thread_on) {
        struct vfs_job job;
        pthread_t t;
        snprintf(job.path, sizeof job.path, "%s", file);
        job.flags = -1;
        job.size = -1;
        if (pthread_create(&t, NULL, vfs_thread_main, &job) == 0) {
            pthread_join(t, NULL);
            fprintf(f, "thread_stat=%d:%d\n", job.flags, (int)job.size);
        } else fprintf(f, "thread_stat=nothread\n");
    }
#endif
    fclose(f);
}

/* -- two drives (minivmac) -- */
#define MOCK_DRIVES 6u
static struct retro_vfs_file_handle *drive_file[MOCK_DRIVES];
static bool drive_writable[MOCK_DRIVES], two_drives_on;
static unsigned drive_count, drive_runs;
#define DRIVE_LETTERS 16u
static char drive_content[1100], drive_home[32];
static char drive_outside[DRIVE_LETTERS], drive_inside[DRIVE_LETTERS], drive_system[DRIVE_LETTERS];

static void two_drives_dump(void) {
    char path[1100];
    unsigned i, writable = 0;
    FILE *f;
    if (!save_file_path("mock-drives.txt", path, sizeof path)) return;
    f = fopen(path, "w");
    if (!f) return;
    for (i = 0; i < drive_count; i++) writable += drive_writable[i];
    fprintf(f, "home=%s\ndrives=%u\nwritable=%u\n", drive_home, drive_count, writable);
    if (getenv("MOCK_VFS_OUTSIDE")) fprintf(f, "outside=%s\ninside=%s\nsystem=%s\n", drive_outside, drive_inside, drive_system);
    fclose(f);
}

/* filebrowser_init, called by retro_load_game */
static void two_drives_load(const char *content) {
    const char *home = getenv("HOME");
    struct retro_vfs_dir_handle *d;
    unsigned n = 0;
    if (!two_drives_on) return;
    drive_count = drive_runs = 0;
    drive_outside[0] = drive_inside[0] = drive_system[0] = 0;
    snprintf(drive_content, sizeof drive_content, "%s", content ? content : "");
    snprintf(drive_home, sizeof drive_home, "refused");
    d = vfs && home ? vfs->opendir(home, false) : NULL;
    if (d) {
        while (vfs->readdir(d)) n++;
        vfs->closedir(d);
        snprintf(drive_home, sizeof drive_home, "%u", n);
    }
    two_drives_dump();
}

/* Sony_Insert1 */
static void drive_insert(void) {
    bool writable = true;
    struct retro_vfs_file_handle *h =
        vfs->open(drive_content, RETRO_VFS_FILE_ACCESS_READ_WRITE | RETRO_VFS_FILE_ACCESS_UPDATE_EXISTING, 0);
    if (!h) {
        writable = false;
        h = vfs->open(drive_content, RETRO_VFS_FILE_ACCESS_READ, 0);
    }
    if (!h) return;
    drive_file[drive_count] = h;
    drive_writable[drive_count++] = writable;
}

/* One letter per access granted. */
static void grant(char *letters, bool granted, char letter) {
    size_t n = strlen(letters);
    if (granted && n + 1 < DRIVE_LETTERS) { letters[n] = letter; letters[n + 1] = 0; }
}

static bool can_open(const char *path, unsigned mode) {
    struct retro_vfs_file_handle *h = vfs->open(path, mode, 0);
    if (h) vfs->close(h);
    return h != NULL;
}

static bool can_list(const char *path) {
    struct retro_vfs_dir_handle *d = vfs->opendir(path, false);
    if (d) vfs->closedir(d);
    return d != NULL;
}

/* Moves and moves back. */
static bool can_move(const char *from, const char *to) {
    return vfs->rename(from, to) == 0 && (vfs->rename(to, from), true);
}

#define UPDATE (RETRO_VFS_FILE_ACCESS_READ_WRITE | RETRO_VFS_FILE_ACCESS_UPDATE_EXISTING)

static void try_outside(const char *file) {
    char other[1200], extra[1200];
    char *l = drive_outside;
    snprintf(extra, sizeof extra, "%s.extra", drive_content);
    grant(l, can_open(file, RETRO_VFS_FILE_ACCESS_READ), 'r');
    grant(l, can_open(file, UPDATE), 'w');
    snprintf(other, sizeof other, "%s.new", file);
    grant(l, can_open(other, RETRO_VFS_FILE_ACCESS_WRITE), 'c');
    grant(l, vfs->stat(file, NULL) != 0, 's');
    snprintf(other, sizeof other, "%s.dir", file);
    grant(l, vfs->mkdir(other) == 0, 'k');
    grant(l, can_move(file, extra), 'i');
    can_open(extra, RETRO_VFS_FILE_ACCESS_WRITE);
    grant(l, vfs->rename(extra, file) == 0, 'o');
    vfs->remove(extra);
    grant(l, vfs->remove(file) == 0, 'd');
    grant(l, can_move(drive_content, file), 'x');
}

static void try_inside(void) {
    char extra[1200], other[1200];
    char *l = drive_inside;
    snprintf(extra, sizeof extra, "%s.extra", drive_content);
    snprintf(other, sizeof other, "%s.dir", drive_content);
    grant(l, can_open(extra, RETRO_VFS_FILE_ACCESS_WRITE), 'c');
    grant(l, vfs->mkdir(other) == 0 && vfs->mkdir(other) == -2, 'k');
    grant(l, vfs->remove(other) == 0, 'd');
    grant(l, can_move(extra, other), 'm');
    grant(l, can_move(drive_content, other), 'M');
    grant(l, vfs->rename(extra, drive_content) == 0, 'O');
    vfs->remove(extra);
    snprintf(extra, sizeof extra, "%s.link/", drive_content);
    snprintf(other, sizeof other, "%s.moved/", drive_content);
    grant(l, vfs->rename(extra, other) == 0, 'L');
    grant(l, vfs->remove(other) == 0, 'l');
    grant(l, vfs->remove(drive_content) == 0, 'D');
}

static void try_system(void) {
    const char *dir = NULL;
    char file[1200];
    char *l = drive_system;
    if (!env_cb(RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY, &dir) || !dir) return;
    grant(l, can_list(dir), 'l');
    snprintf(file, sizeof file, "%s/mock.rom", dir);
    grant(l, can_open(file, RETRO_VFS_FILE_ACCESS_READ), 'r');
    grant(l, can_open(file, UPDATE), 'w');
    snprintf(file, sizeof file, "%s/link.rom", dir);
    grant(l, can_open(file, RETRO_VFS_FILE_ACCESS_READ), 'R');
    grant(l, can_open(file, UPDATE), 'W');
    if (save_file_path("mock-drives.txt", file, sizeof file)) {
        grant(l, can_open(file, RETRO_VFS_FILE_ACCESS_READ), 's');
        grant(l, can_open(file, UPDATE), 'S');
    }
}

static void two_drives_run(void) {
    unsigned i;
    if (!two_drives_on || !vfs) return;
    if (drive_runs < 2) {
        const char *outside = getenv("MOCK_VFS_OUTSIDE");
        drive_insert(); /* ScanCommandLine, then DSKLOAD in retro_loop */
        if (++drive_runs == 2 && outside) {
            try_system();
            try_outside(outside);
            try_inside();
        }
        two_drives_dump();
        return;
    }
    for (i = 0; i < drive_count; i++) {
        char mark = (char)('A' + i);
        if (!drive_writable[i]) continue;
        vfs->seek(drive_file[i], i, 0);
        vfs->write(drive_file[i], &mark, 1);
    }
}

/* -- keyboard read inside retro_reset -- */
static void reset_poll_keys(void) {
    char path[1100];
    FILE *f;
    unsigned i, n = 0;
    bool shift = false;
    reset_count++;
    if (!reset_keys_on || !input_cb || !save_file_path("mock-reset.txt", path, sizeof path)) return;
    if (poll_cb) poll_cb();
    shift = input_cb(0, RETRO_DEVICE_KEYBOARD, 0, RETROK_LSHIFT) || input_cb(0, RETRO_DEVICE_KEYBOARD, 0, RETROK_RSHIFT);
    f = fopen(path, "w");
    if (!f) return;
    fprintf(f, "resets=%u\nshift=%d\ndown=", reset_count, shift ? 1 : 0);
    for (i = 0; i < RETROK_LAST; i++)
        if (input_cb(0, RETRO_DEVICE_KEYBOARD, 0, i)) fprintf(f, n++ ? ",%u" : "%u", i);
    fputc('\n', f);
    fclose(f);
}

/* -- analog -- */
static void poll_analog(void) {
    static int16_t last[20];
    static bool written;
    int16_t cur[20];
    unsigned i;
    char path[1100];
    FILE *f;
    if (!analog_on) return;
    cur[0] = input_cb(analog_port, RETRO_DEVICE_ANALOG, 0, 0);
    cur[1] = input_cb(analog_port, RETRO_DEVICE_ANALOG, 0, 1);
    cur[2] = input_cb(analog_port, RETRO_DEVICE_ANALOG, 1, 0);
    cur[3] = input_cb(analog_port, RETRO_DEVICE_ANALOG, 1, 1);
    for (i = 0; i < 16; i++) cur[4 + i] = input_cb(analog_port, RETRO_DEVICE_ANALOG, 2, i);
    if (written && !memcmp(cur, last, sizeof cur)) return;
    memcpy(last, cur, sizeof cur);
    if (!save_file_path("mock-analog.txt", path, sizeof path) || !(f = fopen(path, "w"))) return;
    written = true;
    fprintf(f, "port=%u\nleft=%d,%d\nright=%d,%d\nbuttons=", analog_port, cur[0], cur[1], cur[2], cur[3]);
    for (i = 0; i < 16; i++) fprintf(f, i ? ",%d" : "%d", cur[4 + i]);
    fputc('\n', f);
    fclose(f);
}

/* -- fast-forward override -- */
static void ff_dump(void) {
    char path[1100];
    FILE *f;
    if (!save_file_path("mock-ff.txt", path, sizeof path) || !(f = fopen(path, "w"))) return;
    fprintf(f, "null=%d\nload=%d\nrun_on=%d\nrun_off=%d\nget=%d\n", ff_res[0], ff_res[1], ff_res[2], ff_res[3],
            ff_get_value);
    fclose(f);
}

static int ff_request(bool on) {
    struct retro_fastforwarding_override o;
    o.ratio = ff_ratio;
    o.fastforward = on;
    o.notification = false;
    o.inhibit_toggle = false;
    return env_cb(RETRO_ENVIRONMENT_SET_FASTFORWARDING_OVERRIDE, &o) ? 1 : 0;
}

static void ff_probe_null(void) {
    ff_res[0] = env_cb(RETRO_ENVIRONMENT_SET_FASTFORWARDING_OVERRIDE, NULL) ? 1 : 0;
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: fastforward override probe=%d\n", ff_res[0]);
}

static void ff_on_load(void) {
    ff_stage = 0;
    av_change_done = false;
    if (ff_load_on) ff_res[1] = ff_request(true);
    if (ff_null_on || ff_load_on) ff_dump();
}

/* Called once per retro_run before the image is built. */
static void future_run_hooks(void) {
    bool dirty = false;
    if (ff_run_on && ff_stage == 0 && counter >= 5) { ff_res[2] = ff_request(true); ff_stage = 1; dirty = true; }
    if (ff_run_on && ff_stage == 1 && counter >= 10) { ff_res[3] = ff_request(false); ff_stage = 2; dirty = true; }
    if (ff_get_on) {
        bool v = false;
        int now = env_cb(RETRO_ENVIRONMENT_GET_FASTFORWARDING, &v) ? (v ? 1 : 0) : -1;
        if (now != ff_get_value) { ff_get_value = now; dirty = true; }
    }
    if (dirty) ff_dump();
    if (av_change_fps > 0.0 && !av_change_done && counter >= 10) {
        struct retro_system_av_info av;
        av_change_done = true;
        memset(&av, 0, sizeof av);
        av.geometry.base_width = av.geometry.max_width = img_w;
        av.geometry.base_height = av.geometry.max_height = img_h;
        av.geometry.aspect_ratio = img_aspect;
        av.timing.fps = av_change_fps;
        av.timing.sample_rate = 44100.0;
        audio_frames = (unsigned)(44100.0 / av_change_fps + 0.5);
        if (audio_frames < 1) audio_frames = 1;
        if (audio_frames > AUDIO_FRAMES_MAX) audio_frames = AUDIO_FRAMES_MAX;
        env_cb(RETRO_ENVIRONMENT_SET_SYSTEM_AV_INFO, &av);
    }
}

/* Band 5 (rows 40..47): FNV-1a of the save and system directory strings. */
static void draw_dirs(uint32_t *img) {
    const char *save = NULL, *sys = NULL;
    uint32_t hs = 0, hy = 0;
    unsigned i;
    if (env_cb(RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY, &save) && save) hs = fnv1a(2166136261u, (const uint8_t *)save, strlen(save));
    if (env_cb(RETRO_ENVIRONMENT_GET_SYSTEM_DIRECTORY, &sys) && sys) hy = fnv1a(2166136261u, (const uint8_t *)sys, strlen(sys));
    for (i = 0; i < 4; i++) {
        put_cell(img, 5, i, (hs >> (8 * i)) & 0xFFu);
        put_cell(img, 5, 4 + i, (hy >> (8 * i)) & 0xFFu);
    }
}

static unsigned current_state_size(void) {
    if (state_size_a == 0) return STATE_SIZE;
    return state_size_b && counter >= 20 ? state_size_b : state_size_a;
}

/* -- SET_CONTROLLER_INFO -- */
struct ctl_desc { const char *desc; unsigned id; };
struct ctl_info { const struct ctl_desc *types; unsigned num_types; };

static void declare_controllers(void) {
    static struct ctl_desc descs[4][8];
    static char names[4][8][16];
    static struct ctl_info info[5];
    const char *v = getenv("MOCK_CONTROLLERS");
    unsigned port, ports = 0;
    if (!v || !v[0]) return;
    if (!strcmp(v, "1")) v = "1,517";
    while (*v && ports < 4) {
        unsigned n = 0;
        while (*v && *v != ';' && n < 8) {
            char *end = NULL;
            unsigned long id = strtoul(v, &end, 10);
            if (end == v) break;
            snprintf(names[ports][n], sizeof names[ports][n], "Pad %lu", id);
            descs[ports][n].desc = names[ports][n];
            descs[ports][n].id = (unsigned)id;
            n++;
            v = *end == ',' ? end + 1 : end;
        }
        info[ports].types = descs[ports];
        info[ports].num_types = n;
        ports++;
        if (*v != ';') break;
        v++;
    }
    if (ports == 1) info[ports++] = info[0]; /* a single list: ports 0 and 1 */
    info[ports].types = NULL;
    info[ports].num_types = 0;
    env_cb(RETRO_ENVIRONMENT_SET_CONTROLLER_INFO, info);
}

/* -- MOCK_PORT_INPUT -- */
static unsigned port_devices[3];

static void write_keys(FILE *f, const char *name, unsigned port, unsigned device) {
    unsigned i, n = 0;
    fprintf(f, " %s=", name);
    for (i = 0; i < RETROK_LAST; i++)
        if (input_cb(port, device, 0, i)) fprintf(f, n++ ? ",%u" : "%u", i);
}

static void record_port_inputs(void) {
    char path[1100];
    unsigned port, id;
    FILE *f;
    if (!env_flag("MOCK_PORT_INPUT") || !save_file_path("mock-ports.txt", path, sizeof path)) return;
    if (!(f = fopen(path, "w"))) return;
    for (port = 0; port < 3; port++) {
        unsigned pad = 0;
        for (id = 0; id < 16; id++)
            if (input_cb(port, RETRO_DEVICE_JOYPAD, 0, id)) pad |= 1u << id;
        fprintf(f, "port=%u device=%u pad=%u", port, port_devices[port], pad);
        write_keys(f, "keys", port, RETRO_DEVICE_KEYBOARD);
        if ((port_devices[port] & 0xff) == RETRO_DEVICE_KEYBOARD) write_keys(f, "own", port, port_devices[port]);
        fprintf(f, "\n");
    }
    fclose(f);
}

/* ---- v8.0 protocol (see header): hardware-render request, frames, descriptors, crash / hang, flood ---- */
#if defined(_WIN32)
__declspec(dllimport) void __stdcall Sleep(unsigned long ms);
#endif

struct hw_render_cb {
    unsigned context_type;
    void (*context_reset)(void);
    uintptr_t (*get_current_framebuffer)(void);
    void *(*get_proc_address)(const char *sym);
    bool depth, stencil, bottom_left_origin;
    unsigned version_major, version_minor;
    bool cache_context;
    void (*context_destroy)(void);
    bool debug_context;
};
struct input_desc { unsigned port, device, index, id; const char *description; };

static bool path_only_on, handy_descriptors_on;
static bool hw_on, hw_required_on, hw_frame_on, no_frame_on, flood_on, descriptors_on, write_content_on, write_entries_on;
static unsigned hw_ctx, hw_major, hw_minor;
static long crash_at = -1, hang_at = -1;

static long env_long(const char *name) {
    const char *v = getenv(name);
    char *end = NULL;
    long n;
    if (!v || !v[0]) return -1;
    n = strtol(v, &end, 10);
    return end == v || n < 0 ? -1 : n;
}

static void read_v8_env(void) {
    const char *hw = getenv("MOCK_HW_RENDER");
    hw_on = hw && hw[0];
    hw_ctx = hw_major = hw_minor = 0;
    if (hw_on) {
        char *end = NULL;
        hw_ctx = (unsigned)strtoul(hw, &end, 10);
        if (*end == ',') { hw_major = (unsigned)strtoul(end + 1, &end, 10); }
        if (*end == ',') { hw_minor = (unsigned)strtoul(end + 1, &end, 10); }
    }
    hw_required_on = env_flag("MOCK_HW_REQUIRED");
    hw_frame_on = env_flag("MOCK_HW_FRAME");
    no_frame_on = env_flag("MOCK_NO_FRAME");
    flood_on = env_flag("MOCK_LOG_FLOOD");
    descriptors_on = env_flag("MOCK_DESCRIPTORS");
    path_only_on = env_flag("MOCK_PATH_ONLY");
    handy_descriptors_on = env_flag("MOCK_HANDY_DESCRIPTORS");
    write_content_on = env_flag("MOCK_WRITE_CONTENT");
    write_entries_on = env_flag("MOCK_WRITE_ENTRIES");
    crash_at = env_long("MOCK_CRASH_AT_FRAME");
    hang_at = env_long("MOCK_HANG_AT_FRAME");
}

static void hw_context_reset(void) {}
static void hw_context_destroy(void) {}

/* Returns false when the core must fail the load (refused and MOCK_HW_REQUIRED). */
static bool hw_request(void) {
    static struct hw_render_cb cb;
    bool accepted;
    if (!hw_on) return true;
    memset(&cb, 0, sizeof cb);
    cb.context_type = hw_ctx;
    cb.context_reset = hw_context_reset;
    cb.context_destroy = hw_context_destroy;
    cb.depth = cb.stencil = true;
    cb.version_major = hw_major;
    cb.version_minor = hw_minor;
    accepted = env_cb(RETRO_ENVIRONMENT_SET_HW_RENDER, &cb);
    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: SET_HW_RENDER ctx=%u %u.%u accepted=%d\n", hw_ctx, hw_major,
                       hw_minor, accepted ? 1 : 0);
    if (!accepted && hw_required_on) {
        if (log_cb) log_cb(RETRO_LOG_ERROR, "mock core: hardware rendering required\n");
        return false;
    }
    return true;
}

static void send_descriptors(void) {
    static struct input_desc descs[301];
    static char text[300 + 1], names[300][24];
    unsigned i;
    if (!descriptors_on) return;
    memset(text, 'A', 300);
    text[300] = 0;
    for (i = 0; i < 300; i++) {
        descs[i].port = i % 2;
        descs[i].device = RETRO_DEVICE_JOYPAD;
        descs[i].index = 0;
        descs[i].id = i % 16;
        snprintf(names[i], sizeof names[i], "Pad button %u", i);
        descs[i].description = names[i];
    }
    descs[0].port = 0; descs[0].id = 0; descs[0].description = "Fire";
    descs[1].port = 0; descs[1].id = 1; descs[1].description = "Jump\a\x1b[31m\xE2\x80\xAE" "end";
    descs[2].port = 0; descs[2].id = 2; descs[2].description = text;
    descs[3].port = 0; descs[3].id = 3; descs[3].description = "";
    memset(&descs[300], 0, sizeof descs[300]); /* NULL description ends the list */
    env_cb(RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS, descs);
}

static void send_handy_descriptors(void) {
    /* Static storage, like handy's: the core keeps the table for the whole session. */
    static const struct input_desc descs[] = {
        {0, RETRO_DEVICE_JOYPAD, 0, 6, "D-Pad Left"},   {0, RETRO_DEVICE_JOYPAD, 0, 4, "D-Pad Up"},
        {0, RETRO_DEVICE_JOYPAD, 0, 5, "D-Pad Down"},   {0, RETRO_DEVICE_JOYPAD, 0, 7, "D-Pad Right"},
        {0, RETRO_DEVICE_JOYPAD, 0, 0, "B"},            {0, RETRO_DEVICE_JOYPAD, 0, 8, "A"},
        {0, RETRO_DEVICE_JOYPAD, 0, 10, "Option 1"},    {0, RETRO_DEVICE_JOYPAD, 0, 11, "Option 2"},
        {0, RETRO_DEVICE_JOYPAD, 0, 3, "Pause"},        {0, RETRO_DEVICE_JOYPAD, 0, 2, "Rotate screen"},
        {0, 0, 0, 0, NULL},
    };
    if (!handy_descriptors_on) return;
    env_cb(RETRO_ENVIRONMENT_SET_INPUT_DESCRIPTORS, (void *)descs);
}

static void write_mark(const char *path) {
    FILE *f = fopen(path, "ab");
    if (f) { fputs("mock-wrote\n", f); fclose(f); }
}

static void write_content(const struct retro_game_info *game) {
    if (write_content_on && game && game->path) write_mark(game->path);
}

static bool write_images_pending;

static void write_entries(const struct retro_game_info *game) {
    char line[2048], path[4096];
    const char *ext, *slash;
    FILE *f;
    write_images_pending = write_entries_on;
    if (!write_entries_on || !game || !game->path) return;
    ext = strrchr(game->path, '.');
    if (!ext || strcmp(ext, ".m3u")) return;
    f = fopen(game->path, "rb");
    if (!f) return;
    slash = strrchr(game->path, '/');
    while (fgets(line, sizeof line, f)) {
        line[strcspn(line, "\r\n|")] = 0;
        if (!line[0] || line[0] == '#') continue;
        if (line[0] == '/' || !slash) snprintf(path, sizeof path, "%s", line);
        else snprintf(path, sizeof path, "%.*s/%s", (int)(slash - game->path), game->path, line);
        write_mark(path);
    }
    fclose(f);
}

/* The frontend adds the images after retro_load_game. The first one of a .m3u was written by write_entries. */
static void write_images(void) {
    unsigned i;
    if (!write_images_pending) return;
    write_images_pending = false;
    for (i = 0; i < disk_num; i++) if (disk_path[i][0]) write_mark(disk_path[i]);
}

static void flood(unsigned lines) {
    unsigned i;
    for (i = 0; i < lines; i++) {
        if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: flood %u ................................................................\n", i);
        else fprintf(stderr, "mock core: flood %u ................................................................\n", i);
    }
}

static void v8_run_hooks(void) {
    write_images();
    if (crash_at >= 0 && (long)counter >= crash_at) abort();
    if (hang_at >= 0 && (long)counter >= hang_at) {
        for (;;) {
#if defined(_WIN32)
            Sleep(1000);
#else
            sleep(1);
#endif
        }
    }
    if (flood_on) flood(1000);
}

/* ---- v8.5 protocol (see header): rotation, geometry, repeated image ---- */
static bool chart_on, noise_on, rotation_run_pending;
static long rotation_run_at = -1, dupe_at = -1;

/* Sends the requests of `list` and appends the answers to mock-rotation.txt; false when it contains "fail". */
static bool send_rotations(const char *when, const char *list) {
    char path[1100];
    FILE *f;
    bool go_on = true;
    if (!list || !list[0]) return true;
    f = save_file_path("mock-rotation.txt", path, sizeof path) ? fopen(path, "a") : NULL;
    while (*list && go_on) {
        size_t len = strcspn(list, ",");
        if (len == 4 && !strncmp(list, "fail", 4)) {
            go_on = false;
        } else if (len == 4 && !strncmp(list, "null", 4)) {
            bool ok = env_cb(RETRO_ENVIRONMENT_SET_ROTATION, NULL);
            if (f) fprintf(f, "%s null=%d\n", when, ok ? 1 : 0);
        } else {
            unsigned turns = (unsigned)strtoul(list, NULL, 10);
            bool ok = env_cb(RETRO_ENVIRONMENT_SET_ROTATION, &turns);
            if (f) fprintf(f, "%s %u=%d\n", when, turns, ok ? 1 : 0);
        }
        list += len;
        if (*list == ',') list++;
    }
    if (f) fclose(f);
    return go_on;
}

static void read_geometry(const char *v) {
    unsigned w = 0, h = 0;
    noise_on = env_flag("MOCK_NOISE");
    chart_on = v && sscanf(v, "%ux%u", &w, &h) == 2 && w >= 1 && w <= MAX_WIDTH && h >= 1 && h <= MAX_HEIGHT;
    img_w = chart_on ? w : WIDTH;
    img_h = chart_on ? h : HEIGHT;
    img_aspect = (float)img_w / (float)img_h;
    if (chart_on && (v = strchr(v, ',')) != NULL) img_aspect = (float)strtod(v + 1, NULL);
}

static void geometry_on_reset(void) {
    const char *v = getenv("MOCK_GEOMETRY_RESET");
    struct retro_game_geometry g;
    if (!chart_on || !v || !v[0]) return;
    read_geometry(v);
    memset(&g, 0, sizeof g);
    g.base_width = g.max_width = img_w;
    g.base_height = g.max_height = img_h;
    g.aspect_ratio = img_aspect;
    env_cb(RETRO_ENVIRONMENT_SET_GEOMETRY, &g);
}

/* -- board settings (MOCK_ARCADE_DIPS) -- */
#define DIP_COINAGE "fbneo-dipswitch-mock-Coinage"
#define DIP_FREE_PLAY "fbneo-dipswitch-mock-Free_play"
#define DIP_DEMO "fbneo-dipswitch-mock-Demo_sounds"
static bool dips_on, dips_recorded;
static char dip_coinage[32], dip_free_play[32], dip_demo[32];

static void declare_dips(void) {
#if !defined(MOCK_LEGACY_OPTIONS) && !defined(MOCK_OPTIONS_V1)
    static struct retro_core_option_v2_category categories[] = {
        { "video", "Video", "Video related options." },
        { "dipswitch", "Dip Switches", "Board settings." },
        { NULL, NULL, NULL },
    };
    static const struct retro_core_option_v2_definition demo = {
        DIP_DEMO, "[Dipswitch] Demo sounds", "Demo sounds", NULL, NULL, "dipswitch",
        { { "Off", NULL }, { "On", NULL } }, "Off" };
    static const struct retro_core_option_v2_definition coinage = {
        DIP_COINAGE, "[Dipswitch] Coinage", "Coinage", NULL, NULL, "dipswitch",
        { { "1 Coin 1 Credit", NULL }, { "Free Play", NULL } }, "1 Coin 1 Credit" };
    static const struct retro_core_option_v2_definition free_play = {
        DIP_FREE_PLAY, "[Dipswitch] Free play", "Free play", NULL, NULL, "dipswitch",
        { { "Off", NULL }, { "On", NULL } }, "Off" };
    static struct retro_core_option_v2_definition definitions[6];
    static struct retro_core_options_v2 options = { categories, definitions };
    const char *list = getenv("MOCK_ARCADE_DIPS");
    unsigned n = 0;
    if (!dips_on) return;
    definitions[n++] = definitions_v2[0];
    definitions[n++] = definitions_v2[1];
    definitions[n++] = demo;
    if (strstr(list, "value")) definitions[n++] = coinage;
    if (strstr(list, "named")) definitions[n++] = free_play;
    memset(&definitions[n], 0, sizeof definitions[n]);
    env_cb(RETRO_ENVIRONMENT_SET_CORE_OPTIONS_V2, &options);
#endif
}

/* The board reads its settings: at the end of the load and in retro_reset only. */
static void apply_dips(void) {
    if (!dips_on) return;
    snprintf(dip_coinage, sizeof dip_coinage, "%s", get_option(DIP_COINAGE, "-"));
    snprintf(dip_free_play, sizeof dip_free_play, "%s", get_option(DIP_FREE_PLAY, "-"));
    snprintf(dip_demo, sizeof dip_demo, "%s", get_option(DIP_DEMO, "-"));
}

static void record_dips(bool reset) {
    char path[1100];
    FILE *f;
    if (!dips_on || !save_file_path("mock-dips.txt", path, sizeof path) || !(f = fopen(path, "a"))) return;
    if (reset) fputs("reset\n", f);
    else fprintf(f, "first coinage=%s free_play=%s demo=%s\n", dip_coinage, dip_free_play, dip_demo);
    fclose(f);
}

/* Returns false when the load must fail. */
static bool v85_on_load(void) {
    read_geometry(getenv("MOCK_GEOMETRY"));
    dips_on = env_flag("MOCK_ARCADE_DIPS");
    dips_recorded = false;
    declare_dips();
    apply_dips();
    dupe_at = env_long("MOCK_DUPE_AT_FRAME");
    rotation_run_at = env_long("MOCK_ROTATION_RUN");
    rotation_run_pending = rotation_run_at >= 0;
    return send_rotations("load", getenv("MOCK_ROTATION"));
}

static void v85_run_hooks(void) {
    const char *list;
    if (!rotation_run_pending || (long)counter < rotation_run_at) return;
    rotation_run_pending = false;
    list = getenv("MOCK_ROTATION_RUN");
    list = list ? strchr(list, ',') : NULL;
    if (list) send_rotations("run", list + 1);
}

static void draw_chart(void) {
    unsigned x, y;
    if (noise_on) {
        uint32_t v = 2463534242u; /* xorshift32 */
        for (x = 0; x < img_w * img_h; x++) {
            v ^= v << 13;
            v ^= v >> 17;
            v ^= v << 5;
            frame_pixels[x] = v & 0x00FFFFFFu;
        }
        return;
    }
    for (y = 0; y < img_h; y++)
        for (x = 0; x < img_w; x++) frame_pixels[y * img_w + x] = ((x & 0xFFu) << 16) | (y << 8) | (x >> 8);
}

/* ---- libretro entry points ---- */
MOCK_API unsigned retro_api_version(void) { return RETRO_API_VERSION; }

MOCK_API void retro_set_environment(retro_environment_t cb) {
    struct retro_log_callback log;
    bool no_game;
    env_cb = cb;
    read_protocol_env();
    read_future_env();
    read_v8_env();
    no_game = no_game_on;
    env_cb(RETRO_ENVIRONMENT_SET_SUPPORT_NO_GAME, &no_game);
    log.log = NULL;
    if (env_cb(RETRO_ENVIRONMENT_GET_LOG_INTERFACE, &log)) log_cb = log.log;
    if (kb_cb_on) {
        struct retro_keyboard_callback kb = { mock_keyboard_event };
        env_cb(RETRO_ENVIRONMENT_SET_KEYBOARD_CALLBACK, &kb);
    }
    if (disk_mode) register_disk_interface();
    if (env_probe_on) probe_environment();
    two_drives_on = env_flag("MOCK_TWO_DRIVES");
    if (vfs_on || two_drives_on) vfs_request();
    if (ff_null_on) ff_probe_null();
    declare_controllers();
    if (state_size_a && !env_flag("MOCK_STATE_SIZE_NOQUIRK")) {
        uint64_t quirks = RETRO_SERIALIZATION_QUIRK_CORE_VARIABLE_SIZE;
        env_cb(RETRO_ENVIRONMENT_SET_SERIALIZATION_QUIRKS, &quirks);
    }
    declare_options();
}
MOCK_API void retro_set_video_refresh(retro_video_refresh_t cb) { video_cb = cb; }
MOCK_API void retro_set_audio_sample(retro_audio_sample_t cb) { (void)cb; }
MOCK_API void retro_set_audio_sample_batch(retro_audio_sample_batch_t cb) { audio_batch_cb = cb; }
MOCK_API void retro_set_input_poll(retro_input_poll_t cb) { poll_cb = cb; }
MOCK_API void retro_set_input_state(retro_input_state_t cb) { input_cb = cb; }

static int init_seen = 0;
MOCK_API void retro_init(void) {
    if (getenv("MOCK_REFUSE_REINIT") && init_seen) {
        fputs("mock core: second retro_init in the same image\n", stderr);
        abort();
    }
    init_seen = 1;
    memset(port_devices, 0, sizeof port_devices);
    counter = 0;
    seed = 0;
    memset(sram, 0, sizeof sram);
    reset_protocol_state();
    reset_count = 0;
    ff_get_value = -1;
    dump_probe();
    if (load_error_on && log_cb) log_cb(RETRO_LOG_ERROR, "mock core: error before load\n");
}
MOCK_API void retro_deinit(void) {
    if (load_error_on && log_cb) log_cb(RETRO_LOG_ERROR, "mock core: error after load\n");
    log_cb = NULL;
}

MOCK_API void retro_get_system_info(struct retro_system_info *info) {
    memset(info, 0, sizeof *info);
    info->library_name = "Mock Core";
    info->library_version = "1.0";
    {
        static char ext[256];
        const char *e = getenv("MOCK_EXTENSIONS");
        if (e && e[0]) { snprintf(ext, sizeof ext, "%s", e); info->valid_extensions = ext; }
        else info->valid_extensions = "bin|md|mock";
    }
    info->need_fullpath = NEED_FULLPATH;
    info->block_extract = false;
}

MOCK_API void retro_get_system_av_info(struct retro_system_av_info *info) {
    memset(info, 0, sizeof *info);
    info->geometry.base_width = img_w;
    info->geometry.base_height = img_h;
    info->geometry.max_width = img_w;
    info->geometry.max_height = img_h;
    info->geometry.aspect_ratio = img_aspect;
    info->timing.fps = mock_fps;
    info->timing.sample_rate = 44100.0;
}

MOCK_API void retro_set_controller_port_device(unsigned port, unsigned device) {
    char path[1100];
    FILE *f;
    if (port < 3) port_devices[port] = device;
    if (!env_flag("MOCK_CONTROLLERS") || !save_file_path("mock-controllers.txt", path, sizeof path)) return;
    if (!(f = fopen(path, "a"))) return;
    fprintf(f, "port=%u device=%u\n", port, device);
    fclose(f);
}

MOCK_API bool retro_load_game(const struct retro_game_info *game) {
    int fmt = PIXEL_FORMAT;
    const char *save_dir = NULL;
    uint32_t h = 2166136261u;
    size_t total = 0;

    if (!game && !no_game_on) return false;
    if (load_error_on) {
        if (log_cb) {
            log_cb(RETRO_LOG_ERROR, "mock core: first error during load\n");
            log_cb(RETRO_LOG_ERROR, "%s\n", load_error_text);
            log_cb(RETRO_LOG_WARN, "mock core: load refused\n");
        }
        return false;
    }
    if (!env_cb(RETRO_ENVIRONMENT_SET_PIXEL_FORMAT, &fmt)) return false;
    if (!hw_request()) return false;
    if (!v85_on_load()) return false;

    if (path_only_on) {
        uint8_t buf[4096];
        size_t n;
        FILE *f;
        if (!game || !game->path) return false;
        f = fopen(game->path, "rb");
        if (!f) abort(); /* handy: true, then a native crash on the missing cartridge */
        while ((n = fread(buf, 1, sizeof buf, f)) > 0) { h = fnv1a(h, buf, n); total += n; }
        fclose(f);
    } else if (!game) {
        loaded_no_game = true; /* no content: seed 0 */
        h = 0;
    } else if (game->data) {
        h = fnv1a(h, (const uint8_t *)game->data, game->size);
        total = game->size;
    } else if (game->path) {
        /* need_fullpath: read the file ourselves so the seed matches the in-memory variant. */
        uint8_t buf[4096];
        size_t n;
        FILE *f = fopen(game->path, "rb");
        if (!f) return false;
        while ((n = fread(buf, 1, sizeof buf, f)) > 0) { h = fnv1a(h, buf, n); total += n; }
        fclose(f);
    } else {
        return false;
    }
    seed = h;
    counter = 0;
    game_loaded = true;
#ifdef MOCK_DYNAMIC_OPTIONS
    dynamic_done = false;
#endif

    if (log_cb) log_cb(RETRO_LOG_INFO, "mock core: loaded %s (%u bytes, seed %08x)\n",
                       !game ? "<no game>" : game->path ? game->path : "<memory>", (unsigned)total, (unsigned)seed);

    if (env_cb(RETRO_ENVIRONMENT_GET_SAVE_DIRECTORY, &save_dir) && save_dir) {
        char path[1024];
        FILE *f;
        /* Fixed format, bounded by snprintf; a truncated path simply fails to open. */
        snprintf(path, sizeof path, "%s/mock-was-here.txt", save_dir);
        f = fopen(path, "wb");
        if (f) { fputs("mock\n", f); fclose(f); }
    }
    if (disk_mode && game) {
        /* Playlist body: from memory, or read from the path (need_fullpath); bounded, NUL-terminated. */
        static char body[4096];
        size_t n = 0;
        body[0] = 0;
        if (game->data) {
            n = game->size < sizeof body - 1 ? game->size : sizeof body - 1;
            memcpy(body, game->data, n);
        } else if (game->path) {
            FILE *f = fopen(game->path, "rb");
            if (f) { n = fread(body, 1, sizeof body - 1, f); fclose(f); }
        }
        body[n] = 0;
        disk_populate(game->path, body);
    }
    ff_on_load();
    vfs_exercise();
    two_drives_load(game ? game->path : NULL);
    send_descriptors();
    send_handy_descriptors();
    write_content(game);
    write_entries(game);
    if (flood_on) flood(5000);
    return true;
}

MOCK_API bool retro_load_game_special(unsigned type, const struct retro_game_info *info, size_t num) {
    (void)type; (void)info; (void)num;
    return false;
}

MOCK_API void retro_unload_game(void) {
    game_loaded = false;
    /* Like real cores: the disk list belongs to the loaded content. */
    memset(disk_path, 0, sizeof disk_path);
    memset(disk_label, 0, sizeof disk_label);
    disk_num = disk_index = 0;
    disk_ejected = false;
}

MOCK_API void retro_reset(void) {
    counter = 0;
    reset_poll_keys();
    send_rotations("reset", getenv("MOCK_ROTATION_RESET"));
    geometry_on_reset();
    apply_dips();
    record_dips(true);
}

MOCK_API void retro_run(void) {
    unsigned x, y, i;
    unsigned mask = 0;
    const char *color = get_option("mock_color", "red");
    const char *speed = get_option("mock_speed", "1");
    unsigned step = (unsigned)(speed[0] - '0');
    unsigned dominant = !strcmp(color, "green") ? 1u : !strcmp(color, "blue") ? 2u : 0u;
    bool start;

    if (step < 1 || step > 3) step = 1;
    if (!game_loaded) return;

    poll_cb();
    for (i = 0; i < 16; i++)
        if (input_cb(0, RETRO_DEVICE_JOYPAD, 0, i)) mask |= 1u << i;
    poll_protocol_inputs();
    poll_analog();
    future_run_hooks();
    v8_run_hooks();
    v85_run_hooks();
    record_port_inputs();
    two_drives_run();
    if (!dips_recorded) {
        dips_recorded = true;
        record_dips(false);
    }
    start = (mask >> RETRO_DEVICE_ID_JOYPAD_START) & 1u;

    if (counter == 10) {
        struct retro_message msg = { "mock: frame 10", 60 };
        env_cb(RETRO_ENVIRONMENT_SET_MESSAGE, &msg);
        if (log_cb) log_cb(RETRO_LOG_WARN, "mock core: reached frame %u (color=%s speed=%u)\n",
                           (unsigned)counter, color, step);
    }
#ifdef MOCK_DYNAMIC_OPTIONS
    {
        bool updated = false;
        if (env_cb(RETRO_ENVIRONMENT_GET_VARIABLE_UPDATE, &updated) && updated) {
            struct retro_message m = { "mock: variables updated", 60 };
            env_cb(RETRO_ENVIRONMENT_SET_MESSAGE, &m);
        }
        if (!dynamic_done && counter >= 20) {
            struct retro_variable v = { "mock_color", "blue" };
            dynamic_done = true;
            env_cb(RETRO_ENVIRONMENT_SET_VARIABLE, &v);
            color = get_option("mock_color", "red");
            dominant = !strcmp(color, "green") ? 1u : !strcmp(color, "blue") ? 2u : 0u;
        }
    }
#endif
    if (start) {
        put_u32(sram, counter);
        sram[4] = 0xA5;
    }

    for (y = 0; y < HEIGHT; y++) {
        for (x = 0; x < WIDTH; x++) {
            uint32_t v = (x * 4u + counter * 2u + seed) & 0xFFu;
            uint32_t w = ((y * 5u + counter * 3u + (seed >> 8)) & 0xFFu) >> 2;
            uint32_t ch[3] = { w, w, w };
            uint32_t px;
            ch[dominant] = v;
            px = (ch[0] << 16) | (ch[1] << 8) | ch[2];
            px ^= (mask * 0x00010101u) & 0x00FFFFFFu;
            frame_pixels[y * WIDTH + x] = px;
        }
    }
    if (chart_on) {
        draw_chart(); /* no register display: its cells assume the 64x48 image */
    } else {
        if (mock_visible) draw_registers(frame_pixels);
        if (savedir_on) draw_dirs(frame_pixels);
    }
    if (no_frame_on) goto frame_done;
    if (dupe_at >= 0 && (long)counter >= dupe_at) {
        video_cb(NULL, img_w, img_h, 0);
        goto frame_done;
    }
    if (hw_frame_on) {
        video_cb((const void *)(intptr_t)-1, img_w, img_h, 0);
        goto frame_done;
    }
#ifdef PIXEL_16
    for (y = 0; y < img_h; y++) {
        for (x = 0; x < img_w; x++) {
            uint32_t px = frame_pixels[y * img_w + x];
            uint32_t r = (px >> 16) & 0xFFu, g = (px >> 8) & 0xFFu, b = px & 0xFFu;
#ifdef MOCK_PIXEL_RGB565
            frame_pixels16[y * (img_w + ROW_PAD_U16) + x] = (uint16_t)(((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3));
#else
            frame_pixels16[y * (img_w + ROW_PAD_U16) + x] = (uint16_t)(((r >> 3) << 10) | ((g >> 3) << 5) | (b >> 3));
#endif
        }
    }
    video_cb(frame_pixels16, img_w, img_h, (img_w + ROW_PAD_U16) * sizeof(uint16_t));
#else
    video_cb(frame_pixels, img_w, img_h, img_w * sizeof(uint32_t));
#endif
frame_done:

    for (i = 0; i < audio_frames; i++) {
        uint32_t n = counter * audio_frames + i;
        int16_t s = (int16_t)(((n * 220u) % 4096u) - 2048);
        audio_buf[2 * i] = s;
        audio_buf[2 * i + 1] = (int16_t)(-s);
    }
    audio_batch_cb(audio_buf, audio_frames);

    counter += step;
}

MOCK_API size_t retro_serialize_size(void) { return current_state_size(); }

MOCK_API bool retro_serialize(void *data, size_t size) {
    uint8_t *p = (uint8_t *)data;
    size_t need = current_state_size();
    if (!data || size < need) return false;
    memset(p, 0, need);
    memcpy(p, "MOCK", 4);
    put_u32(p + 4, counter);
    put_u32(p + 8, seed);
    return true;
}

MOCK_API bool retro_unserialize(const void *data, size_t size) {
    const uint8_t *p = (const uint8_t *)data;
    if (!data || size < STATE_SIZE || memcmp(p, "MOCK", 4) != 0) return false;
    counter = get_u32(p + 4);
    seed = get_u32(p + 8);
    return true;
}

MOCK_API void retro_cheat_reset(void) {}
MOCK_API void retro_cheat_set(unsigned index, bool enabled, const char *code) {
    (void)index; (void)enabled; (void)code;
}

MOCK_API unsigned retro_get_region(void) { return RETRO_REGION_NTSC; }

MOCK_API void *retro_get_memory_data(unsigned id) { return id == RETRO_MEMORY_SAVE_RAM ? sram : NULL; }
MOCK_API size_t retro_get_memory_size(unsigned id) { return id == RETRO_MEMORY_SAVE_RAM ? SRAM_SIZE : 0; }
