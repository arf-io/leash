/* leash-play: the Leash mock screens, live, at the terminal's own frame rate.
 *
 *   leash-play DIR [START]                   in a terminal (DIR holds the *.json scene documents)
 *   leash-play DIR [START] --serve [PORT]    and in a browser, the same frames
 *   leash-play DIR 16 --size 160x48 --fps 60 --seconds 4 --dump out.cells
 *
 *   n tab right   next screen          p left   previous screen
 *   1..9 0        the screen whose name starts with that number (0 is 10)
 *   r             play this screen's arrival again
 *   ctrl-q        quit
 *
 * One Nocturne scene is kept alive per screen and advanced with the host's
 * clock, so text transitions, materials, stage backgrounds and the 3D view run
 * at 30 to 60 frames a second. Every other key and every pointer event goes to
 * the scene, as it will in the real front end.
 *
 * Reactive layout: on every frame whose size differs from the last, the player
 * writes /view/columns and /view/rows, the two values the documents' style
 * rules watch. Resize the terminal and the screen re-arranges itself. */
#include "nk.h"

#include <nocturne/scene.h>
#include <nocturne/scene_graph.h>
#include <nocturne/scene_simulation.h>
#include <nocturne/scene_spatial.h>

#include <dirent.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

enum { MAX_SCREENS = 64 };

typedef struct Player {
    NtTree *tree;
    NtNodeId stage;
    NtScene *scene;
    const NtFrame *frame;
    char directory[1024];
    char names[MAX_SCREENS][128];
    size_t count, index;
    long want;                 /* a screen to load before the next frame, or -1 */
    bool restart;
    NtTimeUs born;
    bool started;
    NtCellSize told;           /* the size last written to /view/columns and /view/rows */
    char error[512];
} Player;

static int by_name(const void *a, const void *b) { return strcmp((const char *)a, (const char *)b); }

static bool list_screens(Player *player)
{
    DIR *dir = opendir(player->directory);
    if (!dir) return false;
    struct dirent *entry;
    while ((entry = readdir(dir)) && player->count < MAX_SCREENS) {
        const char *name = entry->d_name;
        const size_t length = strlen(name);
        /* scene documents only: not the per-size variants (NAME@CxR.json) nor live-data lists */
        if (length < 6 || length >= sizeof player->names[0] || strcmp(name + length - 5, ".json")) continue;
        if (strchr(name, '@') || (length > 10 && !strcmp(name + length - 10, ".feed.json"))) continue;
        memcpy(player->names[player->count++], name, length + 1);
    }
    closedir(dir);
    qsort(player->names, player->count, sizeof player->names[0], by_name);
    return player->count > 0;
}

/* The array a document keeps under "steps", as a view into its text. */
static NtByteView document_steps(const char *document)
{
    const char *at = strstr(document, "\"steps\"");
    if (!at || !(at = strchr(at, '['))) return (NtByteView){0};
    int depth = 0;
    bool string = false;
    for (const char *p = at; *p; ++p) {
        if (string) {
            if (*p == '\\' && p[1]) ++p;
            else if (*p == '"') string = false;
        } else if (*p == '"') string = true;
        else if (*p == '[' || *p == '{') ++depth;
        else if ((*p == ']' || *p == '}') && --depth == 0) return (NtByteView){at, (size_t)(p - at) + 1};
    }
    return (NtByteView){0};
}

static bool load(Player *player, size_t index)
{
    char path[1280];
    snprintf(path, sizeof path, "%s/%s", player->directory, player->names[index]);
    FILE *file = fopen(path, "rb");
    if (!file) { snprintf(player->error, sizeof player->error, "cannot read %s", path); return false; }
    fseek(file, 0, SEEK_END);
    const long size = ftell(file);
    fseek(file, 0, SEEK_SET);
    char *text = size > 0 ? malloc((size_t)size + 1) : NULL;
    const bool read = text && fread(text, 1, (size_t)size, file) == (size_t)size;
    fclose(file);
    if (!read) { free(text); snprintf(player->error, sizeof player->error, "cannot read %s", path); return false; }
    text[size] = 0;

    NtScene *scene = NULL;
    bool ok = nt_scene_create(NULL, NULL, &scene) == NT_RESULT_OK;
    if (ok) {
        nt_scene_register_stock(scene);
        nt_scene_register_graph(scene);
        nt_scene_register_spatial(scene);
        nt_scene_register_simulation(scene);
        const NtByteView steps = document_steps(text);
        ok = steps.count && nt_scene_command(scene, steps) == NT_RESULT_OK;
        if (!ok) snprintf(player->error, sizeof player->error, "%s: %s", player->names[index], steps.count ? nt_scene_error(scene) : "no steps");
    }
    free(text);
    if (!ok) { if (scene) nt_scene_destroy(scene); return false; }
    /* The frame last rendered belongs to the old scene: nothing may read it again. */
    player->frame = NULL;
    if (player->scene) nt_scene_destroy(player->scene);
    player->scene = scene;
    player->index = index;
    player->started = false;
    player->told = (NtCellSize){0, 0};
    player->error[0] = 0;
    return true;
}

static NtResult stage_measure(const void *state, NtMeasureContext *context, NtConstraints constraints, NtCellSize *preferred)
{
    (void)state; (void)context;
    *preferred = (NtCellSize){constraints.columns.bounded ? constraints.columns.max : 160,
                              constraints.rows.bounded ? constraints.rows.max : 48};
    return NT_RESULT_OK;
}

static NtResult stage_layout(const void *state, NtLayoutContext *context, NtCellSize assigned)
{
    (void)state; (void)context; (void)assigned;
    return NT_RESULT_OK;
}

static NtResult stage_paint(const void *state, NtPaintContext *paint, NtCellSize assigned)
{
    const Player *player = state;
    const NkInk ink = nk_ink(paint, assigned);
    if (player->frame) nk_blit(&ink, 0, 0, nk_w(&ink), nk_h(&ink), player->frame, 1.0);
    if (player->error[0]) nk_text(&ink, 2, 1, player->error, (NtRgba){224, 122, 134, 255});
    return NT_RESULT_OK;
}

static long screen_starting(const Player *player, const char *prefix)
{
    for (size_t i = 0; i < player->count; ++i)
        if (!strncmp(player->names[i], prefix, strlen(prefix))) return (long)i;
    return -1;
}

static NtResult stage_event(void *state, NtEventContext *context, const NtEvent *event, NtEventReply *reply)
{
    Player *player = state;
    if (nt_event_phase(context) != NT_EVENT_TARGET) return NT_RESULT_OK;
    reply->invalidate = NT_INVALIDATE_PAINT;
    if (event->kind == NT_EVENT_KEY && event->data.key.state != NT_KEY_RELEASE) {
        const NtKeyInput pressed = event->data.key;
        if ((pressed.modifiers & NT_MOD_CONTROL) && (pressed.key == 'q' || pressed.key == 'c')) { nk_app_quit(); return NT_RESULT_OK; }
        long want = -1;
        if (!(pressed.modifiers & (NT_MOD_CONTROL | NT_MOD_ALT))) {
            if (pressed.key == 'n' || pressed.key == NT_KEY_TAB || pressed.key == NT_KEY_RIGHT) want = (long)((player->index + 1) % player->count);
            else if (pressed.key == 'p' || pressed.key == NT_KEY_LEFT) want = (long)((player->index + player->count - 1) % player->count);
            else if (pressed.key >= '0' && pressed.key <= '9') {
                char prefix[3];
                snprintf(prefix, sizeof prefix, "%02d", pressed.key == '0' ? 10 : (int)(pressed.key - '0'));
                want = screen_starting(player, prefix);
            } else if (pressed.key == 'r') { player->restart = true; reply->consume = true; return NT_RESULT_OK; }
        }
        if (want >= 0) { player->want = want; reply->consume = true; return NT_RESULT_OK; }
    }
    if (player->scene) {
        NtDispatchResult result = {0};
        const NtDispatchPolicy policy = {.traverse_focus = true};
        (void)nt_scene_dispatch(player->scene, event, (NtByteView){0}, &policy, &result);
    }
    if (event->kind == NT_EVENT_POINTER_DOWN) reply->capture = NT_CAPTURE_TAKE;
    if (event->kind == NT_EVENT_POINTER_UP) reply->capture = NT_CAPTURE_RELEASE;
    reply->consume = !nk_key_types(event);
    return NT_RESULT_OK;
}

static const NtComponentOps stage_ops = {.measure = stage_measure, .layout = stage_layout, .paint = stage_paint, .event = stage_event};

static void frame(void *user, NtTimeUs now, NtCellSize size)
{
    Player *player = user;
    if (player->want >= 0) { (void)load(player, (size_t)player->want); player->want = -1; }
    if (player->restart) { (void)load(player, player->index); player->restart = false; }
    if (player->scene) {
        if (!player->started) { player->born = now; player->started = true; }
        if (size.columns < 80) size.columns = 80;
        if (size.rows < 25) size.rows = 25;
        if (size.columns != player->told.columns || size.rows != player->told.rows) {
            /* A screen without the two values refuses the write and stays as it is. */
            char command[160];
            const int length = snprintf(command, sizeof command,
                                        "[{\"op\":\"set\",\"path\":\"/view/columns\",\"value\":%u},{\"op\":\"set\",\"path\":\"/view/rows\",\"value\":%u}]",
                                        (unsigned)size.columns, (unsigned)size.rows);
            (void)nt_scene_command(player->scene, (NtByteView){command, (size_t)length});
            player->told = size;
        }
        if (nt_scene_advance(player->scene, now - player->born, nk_app_reduced() ? NT_MOTION_REDUCED : NT_MOTION_FULL) != NT_RESULT_OK ||
            nt_scene_render(player->scene, size, &player->frame) != NT_RESULT_OK) {
            snprintf(player->error, sizeof player->error, "%s: %s", player->names[player->index], nt_scene_error(player->scene));
            player->frame = NULL;
        }
    }
    if (!nt_tree_focus(player->tree).tree) (void)nt_tree_set_focus(player->tree, player->stage);
    (void)nt_tree_invalidate(player->tree, player->stage, NT_INVALIDATE_PAINT);
}

int main(int argc, char **argv)
{
    static Player player;
    player.want = -1;
    const char *start = NULL;
    for (int i = 1; i < argc; ++i) {
        if (argv[i][0] == '-') {
            /* the kit's flags; those that take a value are followed by it */
            if (i + 1 < argc && argv[i + 1][0] != '-') ++i;
            continue;
        }
        if (!player.directory[0]) snprintf(player.directory, sizeof player.directory, "%s", argv[i]);
        else if (!start) start = argv[i];
    }
    if (!player.directory[0] || !list_screens(&player)) {
        fprintf(stderr, "usage: leash-play DIR [START] [--serve [PORT]] [--size CxR --fps N --seconds S --dump PATH]\n"
                        "DIR holds the scene documents: design/mock/scenes\n");
        return 2;
    }
    long first = start ? screen_starting(&player, start) : 0;
    if (first < 0) first = 0;
    if (nt_tree_create(NULL, &player.tree) != NT_RESULT_OK) return 1;
    if (nt_tree_mount(player.tree, (NtNodeId){0}, &stage_ops, &player, (NtMountOptions){true, true, true}, &player.stage) != NT_RESULT_OK) return 1;
    if (!load(&player, (size_t)first)) { fprintf(stderr, "%s\n", player.error); return 1; }
    const NkAppOptions options = {.name = "Leash mock", .tree = player.tree, .matte = {10, 13, 20, 255}, .frame = frame,
                                  .user = &player, .size = {160, 48}};
    const int status = nk_app_run(&options, &argc, argv);
    if (player.error[0]) fprintf(stderr, "%s\n", player.error);
    if (player.scene) nt_scene_destroy(player.scene);
    nt_tree_destroy(player.tree);
    return status;
}
