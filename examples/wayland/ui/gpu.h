#include <wayland-client.h>

void gpu_open(struct wl_display *display, struct wl_surface *surface);
void gpu_close(void);
void gpu_resize(uint32_t width, uint32_t height);
