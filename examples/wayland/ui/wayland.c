#include <linux/input-event-codes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#include <wayland-cursor.h>
#include "events.h"
#include "xdg-shell.h"
#include "gpu.h"

static struct wl_display *display;
static struct wl_compositor *compositor;
static struct wl_surface *surface, *cursor_surface;
static struct wl_shm *shm;
static struct wl_cursor_theme *theme;
static struct wl_seat *seat;
static struct wl_pointer *pointer;
static struct wl_keyboard *keyboard;
static struct xdg_wm_base *shell;
static struct xdg_surface *window;
static struct xdg_toplevel *toplevel;
static int32_t width = 480, height = 300, pointer_x, pointer_y;
static int closing;

struct event {
    uint32_t kind, x, y, serial;
    struct event *next;
};
static struct event *first, *last;
static uint32_t x, y;

static void enqueue(uint32_t kind, uint32_t x, uint32_t y) {
    struct event *event = malloc(sizeof *event);
    if (!event) exit(1);
    *event = (struct event){.kind = kind, .x = x, .y = y};
    if (last) last->next = event;
    else first = event;
    last = event;
}

static void motion(void *data, struct wl_pointer *p, uint32_t time, wl_fixed_t a, wl_fixed_t b) {
    pointer_x = wl_fixed_to_int(a);
    pointer_y = wl_fixed_to_int(b);
}

static void enter(void *data, struct wl_pointer *p, uint32_t serial, struct wl_surface *s,
                  wl_fixed_t a, wl_fixed_t b) {
    motion(data, p, 0, a, b);
    struct wl_cursor *cursor = theme ? wl_cursor_theme_get_cursor(theme, "left_ptr") : NULL;
    if (!cursor) return;
    struct wl_cursor_image *image = cursor->images[0];
    wl_pointer_set_cursor(p, serial, cursor_surface, image->hotspot_x, image->hotspot_y);
    wl_surface_attach(cursor_surface, wl_cursor_image_get_buffer(image), 0, 0);
    wl_surface_damage(cursor_surface, 0, 0, image->width, image->height);
    wl_surface_commit(cursor_surface);
}

static void leave(void *data, struct wl_pointer *p, uint32_t serial, struct wl_surface *s) {}
static void axis(void *data, struct wl_pointer *p, uint32_t t, uint32_t a, wl_fixed_t v) {}

static void button(void *data, struct wl_pointer *p, uint32_t serial, uint32_t time,
                   uint32_t code, uint32_t state) {
    if (code == BTN_LEFT && state == WL_POINTER_BUTTON_STATE_PRESSED)
        enqueue(UI_CLICK, pointer_x, pointer_y);
}

static const struct wl_pointer_listener pointer_events = {
    .enter = enter, .leave = leave, .motion = motion, .button = button, .axis = axis
};

static void keymap(void *data, struct wl_keyboard *k, uint32_t format, int32_t fd, uint32_t size) {
    close(fd);
}

static void keyboard_enter(void *data, struct wl_keyboard *k, uint32_t serial,
                           struct wl_surface *s, struct wl_array *keys) {}

static void keyboard_leave(void *data, struct wl_keyboard *k, uint32_t serial, struct wl_surface *s) {
    enqueue(UI_BLUR, 0, 0);
}

static void key(void *data, struct wl_keyboard *k, uint32_t serial, uint32_t time,
                uint32_t code, uint32_t state) {
    if (state != WL_KEYBOARD_KEY_STATE_PRESSED) return;
    switch (code) {
    case KEY_TAB: enqueue(UI_TAB, 0, 0); break;
    case KEY_SPACE: enqueue(UI_SPACE, 0, 0); break;
    case KEY_ENTER:
    case KEY_KPENTER: enqueue(UI_ENTER, 0, 0); break;
    }
}

static void modifiers(void *data, struct wl_keyboard *k, uint32_t serial, uint32_t depressed,
                      uint32_t latched, uint32_t locked, uint32_t group) {}

static const struct wl_keyboard_listener keyboard_events = {
    .keymap = keymap, .enter = keyboard_enter, .leave = keyboard_leave,
    .key = key, .modifiers = modifiers
};

static void capabilities(void *data, struct wl_seat *s, uint32_t caps) {
    if ((caps & WL_SEAT_CAPABILITY_KEYBOARD) && !keyboard) {
        keyboard = wl_seat_get_keyboard(s);
        wl_keyboard_add_listener(keyboard, &keyboard_events, NULL);
    } else if (!(caps & WL_SEAT_CAPABILITY_KEYBOARD) && keyboard) {
        wl_keyboard_destroy(keyboard);
        keyboard = NULL;
        enqueue(UI_BLUR, 0, 0);
    }
    if ((caps & WL_SEAT_CAPABILITY_POINTER) && !pointer) {
        pointer = wl_seat_get_pointer(s);
        wl_pointer_add_listener(pointer, &pointer_events, NULL);
    } else if (!(caps & WL_SEAT_CAPABILITY_POINTER) && pointer) {
        wl_pointer_destroy(pointer);
        pointer = NULL;
    }
}

static const struct wl_seat_listener seat_events = {.capabilities = capabilities};

static void ping(void *data, struct xdg_wm_base *base, uint32_t serial) {
    xdg_wm_base_pong(base, serial);
}
static const struct xdg_wm_base_listener shell_events = {.ping = ping};

static void global(void *data, struct wl_registry *registry, uint32_t id,
                   const char *name, uint32_t version) {
    if (!strcmp(name, "wl_compositor"))
        compositor = wl_registry_bind(registry, id, &wl_compositor_interface, 1);
    if (!strcmp(name, "wl_shm"))
        shm = wl_registry_bind(registry, id, &wl_shm_interface, 1);
    if (!strcmp(name, "xdg_wm_base")) {
        shell = wl_registry_bind(registry, id, &xdg_wm_base_interface, 1);
        xdg_wm_base_add_listener(shell, &shell_events, NULL);
    }
    if (!strcmp(name, "wl_seat") && !seat) {
        seat = wl_registry_bind(registry, id, &wl_seat_interface, 1);
        wl_seat_add_listener(seat, &seat_events, NULL);
    }
}

static void removed(void *data, struct wl_registry *registry, uint32_t id) {}
static const struct wl_registry_listener globals = {.global = global, .global_remove = removed};

static void configure(void *data, struct xdg_toplevel *top, int32_t w, int32_t h,
                      struct wl_array *states) {
    if (w > 0) width = w;
    if (h > 0) height = h;
}

static void close_window(void *data, struct xdg_toplevel *top) {
    closing = 1;
}
static const struct xdg_toplevel_listener top_events = {.configure = configure, .close = close_window};

static void queue_configure(void *data, struct xdg_surface *s, uint32_t serial) {
    if (last && last->kind == UI_RESIZE) {
        last->x = width;
        last->y = height;
    } else {
        enqueue(UI_RESIZE, width, height);
    }
    last->serial = serial;
}
static const struct xdg_surface_listener window_events = {.configure = queue_configure};

uint32_t uiOpen(void) {
    display = wl_display_connect(NULL);
    if (!display) {
        fprintf(stderr, "Wayland display unavailable\n");
        return 0;
    }
    struct wl_registry *registry = wl_display_get_registry(display);
    wl_registry_add_listener(registry, &globals, NULL);
    if (wl_display_roundtrip(display) < 0 || !compositor || !shell || !shm) {
        fprintf(stderr, "Wayland session requires wl_compositor, wl_shm and xdg_wm_base\n");
        return 0;
    }
    wl_registry_destroy(registry);
    cursor_surface = wl_compositor_create_surface(compositor);
    theme = wl_cursor_theme_load(NULL, 24, shm);
    surface = wl_compositor_create_surface(compositor);
    window = xdg_wm_base_get_xdg_surface(shell, surface);
    xdg_surface_add_listener(window, &window_events, NULL);
    toplevel = xdg_surface_get_toplevel(window);
    xdg_toplevel_add_listener(toplevel, &top_events, NULL);
    xdg_toplevel_set_title(toplevel, "gilt");
    xdg_toplevel_set_min_size(toplevel, 240, 216);
    wl_surface_commit(surface);
    gpu_open(display, surface);
    return 1;
}

uint32_t uiNext(void) {
    while (!first && !closing) {
        if (wl_display_dispatch(display) < 0) {
            fprintf(stderr, "Wayland display disconnected\n");
            exit(1);
        }
    }
    if (!first) return 0;
    struct event *event = first;
    first = event->next;
    if (!first) last = NULL;
    uint32_t kind = event->kind;
    x = event->x;
    y = event->y;
    if (kind == UI_RESIZE) {
        xdg_surface_ack_configure(window, event->serial);
        gpu_resize(x, y);
    }
    free(event);
    return kind;
}

uint32_t uiX(void) { return x; }
uint32_t uiY(void) { return y; }

uint32_t uiClose(void) {
    gpu_close();
    xdg_toplevel_destroy(toplevel);
    xdg_surface_destroy(window);
    wl_surface_destroy(surface);
    if (pointer) wl_pointer_destroy(pointer);
    if (keyboard) wl_keyboard_destroy(keyboard);
    if (seat) wl_seat_destroy(seat);
    if (theme) wl_cursor_theme_destroy(theme);
    wl_surface_destroy(cursor_surface);
    wl_shm_destroy(shm);
    xdg_wm_base_destroy(shell);
    wl_compositor_destroy(compositor);
    wl_display_flush(display);
    wl_display_disconnect(display);
    return 1;
}
