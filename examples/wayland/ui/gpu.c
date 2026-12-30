#include <stdbool.h>
#include <stdio.h>
#include <stdlib.h>
#include <webgpu/wgpu.h>
#include "gpu.h"

static WGPUInstance instance;
static WGPUSurface surface;
static WGPUDevice device;
static WGPUQueue queue;
static WGPUSurfaceConfiguration config;
static WGPURenderPipeline pipeline;
static WGPUBuffer buffer;

struct rectangle {
    float bounds[4], rgb_radius[4], viewport[2];
};
static struct rectangle rectangles[2048];
static uint32_t used;

static const char shader[] =
    "struct Vertex {"
    "  @builtin(position) position: vec4f,"
    "  @location(0) rgbRadius: vec4f,"
    "  @location(1) local: vec2f,"
    "  @location(2) halfSize: vec2f"
    "}"
    "@vertex fn vertex(@builtin(vertex_index) n: u32, @location(0) box: vec4f,"
    "                  @location(1) rgbRadius: vec4f, @location(2) viewport: vec2f) -> Vertex {"
    "  let corner = vec2f(f32(n & 1u), f32(n >> 1u));"
    "  let p = (box.xy + corner * box.zw) / viewport;"
    "  let clip = p * vec2f(2, -2) + vec2f(-1, 1);"
    "  return Vertex(vec4f(clip, 0, 1), rgbRadius, (corner - 0.5) * box.zw, box.zw * 0.5);"
    "}"
    "@fragment fn fragment(v: Vertex) -> @location(0) vec4f {"
    "  let radius = v.rgbRadius.w;"
    "  let d = max(abs(v.local) - v.halfSize + radius, vec2f(0));"
    "  if dot(d, d) > radius * radius { discard; }"
    "  return vec4f(v.rgbRadius.rgb, 1);"
    "}";

static void fail(const char *reason) {
    fprintf(stderr, "%s\n", reason);
    exit(1);
}

static void create_pipeline(void) {
    WGPUShaderSourceWGSL wgsl = WGPU_SHADER_SOURCE_WGSL_INIT;
    wgsl.code = (WGPUStringView){shader, sizeof shader - 1};
    WGPUShaderModuleDescriptor desc = WGPU_SHADER_MODULE_DESCRIPTOR_INIT;
    desc.nextInChain = &wgsl.chain;
    WGPUShaderModule module = wgpuDeviceCreateShaderModule(device, &desc);
    WGPUVertexAttribute attributes[] = {
        {.format = WGPUVertexFormat_Float32x4, .shaderLocation = 0},
        {.format = WGPUVertexFormat_Float32x4, .shaderLocation = 1, .offset = offsetof(struct rectangle, rgb_radius)},
        {.format = WGPUVertexFormat_Float32x2, .shaderLocation = 2, .offset = offsetof(struct rectangle, viewport)}
    };
    WGPUVertexBufferLayout layout = WGPU_VERTEX_BUFFER_LAYOUT_INIT;
    layout.stepMode = WGPUVertexStepMode_Instance;
    layout.arrayStride = sizeof(struct rectangle);
    layout.attributeCount = 3;
    layout.attributes = attributes;
    WGPUColorTargetState target = WGPU_COLOR_TARGET_STATE_INIT;
    target.format = config.format;
    WGPUFragmentState fragment = WGPU_FRAGMENT_STATE_INIT;
    fragment.module = module;
    fragment.targetCount = 1;
    fragment.targets = &target;
    WGPURenderPipelineDescriptor render = WGPU_RENDER_PIPELINE_DESCRIPTOR_INIT;
    render.vertex.module = module;
    render.vertex.bufferCount = 1;
    render.vertex.buffers = &layout;
    render.primitive.topology = WGPUPrimitiveTopology_TriangleStrip;
    render.fragment = &fragment;
    pipeline = wgpuDeviceCreateRenderPipeline(device, &render);
    wgpuShaderModuleRelease(module);
    WGPUBufferDescriptor storage = WGPU_BUFFER_DESCRIPTOR_INIT;
    storage.size = sizeof rectangles;
    storage.usage = WGPUBufferUsage_Vertex | WGPUBufferUsage_CopyDst;
    buffer = wgpuDeviceCreateBuffer(device, &storage);
}

static void requested(WGPURequestDeviceStatus status, WGPUDevice result, WGPUStringView message,
                      void *data, void *unused) {
    if (status != WGPURequestDeviceStatus_Success) fail("Vulkan device request failed");
    device = result;
}

void gpu_open(struct wl_display *display, struct wl_surface *window) {
    WGPUInstanceExtras extras = {
        .chain.sType = (WGPUSType)WGPUSType_InstanceExtras,
        .backends = WGPUInstanceBackend_Vulkan
    };
    WGPUInstanceDescriptor descriptor = WGPU_INSTANCE_DESCRIPTOR_INIT;
    descriptor.nextInChain = &extras.chain;
    instance = wgpuCreateInstance(&descriptor);
    if (!instance) fail("Vulkan hardware rendering unavailable");
    WGPUSurfaceSourceWaylandSurface source = WGPU_SURFACE_SOURCE_WAYLAND_SURFACE_INIT;
    source.display = display;
    source.surface = window;
    WGPUSurfaceDescriptor desc = WGPU_SURFACE_DESCRIPTOR_INIT;
    desc.nextInChain = &source.chain;
    surface = wgpuInstanceCreateSurface(instance, &desc);
    if (!surface) fail("could not create Wayland GPU surface");

    WGPUInstanceEnumerateAdapterOptions options = {.backends = WGPUInstanceBackend_Vulkan};
    size_t count = wgpuInstanceEnumerateAdapters(instance, &options, NULL);
    WGPUAdapter *adapters = calloc(count, sizeof *adapters);
    if (!count || !adapters) fail("Vulkan hardware rendering unavailable");
    count = wgpuInstanceEnumerateAdapters(instance, &options, adapters);
    for (size_t i = 0; i < count; ++i) {
        WGPUAdapterInfo info = WGPU_ADAPTER_INFO_INIT;
        if (!device && wgpuAdapterGetInfo(adapters[i], &info) == WGPUStatus_Success) {
            const char *type = NULL;
            if (info.adapterType == WGPUAdapterType_DiscreteGPU) type = "discrete";
            if (info.adapterType == WGPUAdapterType_IntegratedGPU) type = "integrated";
            WGPUSurfaceCapabilities caps = WGPU_SURFACE_CAPABILITIES_INIT;
            if (type && info.backendType == WGPUBackendType_Vulkan &&
                wgpuSurfaceGetCapabilities(surface, adapters[i], &caps) == WGPUStatus_Success) {
                for (size_t f = 0; f < caps.formatCount; ++f) {
                    if (caps.formats[f] != WGPUTextureFormat_BGRA8Unorm &&
                        caps.formats[f] != WGPUTextureFormat_RGBA8Unorm) continue;
                    fprintf(stderr, "Vulkan: %.*s (%s GPU)\n", (int)info.device.length,
                            info.device.data, type);
                    WGPURequestDeviceCallbackInfo callback = WGPU_REQUEST_DEVICE_CALLBACK_INFO_INIT;
                    callback.mode = WGPUCallbackMode_AllowSpontaneous;
                    callback.callback = requested;
                    WGPUDeviceDescriptor request = WGPU_DEVICE_DESCRIPTOR_INIT;
                    wgpuAdapterRequestDevice(adapters[i], &request, callback);
                    config = WGPU_SURFACE_CONFIGURATION_INIT;
                    config.device = device;
                    config.format = caps.formats[f];
                    config.presentMode = WGPUPresentMode_Fifo;
                    break;
                }
                wgpuSurfaceCapabilitiesFreeMembers(caps);
            }
            wgpuAdapterInfoFreeMembers(info);
        }
        wgpuAdapterRelease(adapters[i]);
    }
    free(adapters);
    if (!device) fail("Vulkan hardware rendering unavailable");
    queue = wgpuDeviceGetQueue(device);
    create_pipeline();
}

void gpu_resize(uint32_t width, uint32_t height) {
    config.width = width;
    config.height = height;
    wgpuSurfaceConfigure(surface, &config);
}

uint32_t uiRect(uint32_t x, uint32_t y, uint32_t w, uint32_t h, uint32_t rgb, uint32_t radius) {
    if (used == sizeof rectangles / sizeof *rectangles) fail("UI draw capacity exceeded");
    rectangles[used++] = (struct rectangle){
        {x, y, w, h},
        {(rgb >> 16) / 255.f, ((rgb >> 8) & 255) / 255.f, (rgb & 255) / 255.f, radius},
        {config.width, config.height}
    };
    return 1;
}

uint32_t uiGlyph(uint32_t x, uint32_t y, uint32_t ch, uint32_t scale, uint32_t rgb) {
    static const uint8_t rows[128][7] = {
        [' '] = {0}, ['+'] = {0,4,4,31,4,4,0},
        ['0'] = {14,17,19,21,25,17,14}, ['1'] = {4,12,4,4,4,4,14},
        ['2'] = {14,17,1,2,4,8,31}, ['3'] = {30,1,1,14,1,1,30},
        ['4'] = {2,6,10,18,31,2,2}, ['5'] = {31,16,16,30,1,1,30},
        ['6'] = {14,16,16,30,17,17,14}, ['7'] = {31,1,2,4,8,8,8},
        ['8'] = {14,17,17,14,17,17,14}, ['9'] = {14,17,17,15,1,1,14},
        ['A'] = {14,17,17,31,17,17,17}, ['B'] = {30,17,17,30,17,17,30},
        ['C'] = {15,16,16,16,16,16,15}, ['D'] = {30,17,17,17,17,17,30},
        ['E'] = {31,16,16,30,16,16,31}, ['F'] = {31,16,16,30,16,16,16},
        ['G'] = {15,16,16,23,17,17,15}, ['H'] = {17,17,17,31,17,17,17},
        ['I'] = {14,4,4,4,4,4,14}, ['J'] = {7,2,2,2,2,18,12},
        ['K'] = {17,18,20,24,20,18,17}, ['L'] = {16,16,16,16,16,16,31},
        ['M'] = {17,27,21,21,17,17,17}, ['N'] = {17,25,21,19,17,17,17},
        ['O'] = {14,17,17,17,17,17,14}, ['P'] = {30,17,17,30,16,16,16},
        ['Q'] = {14,17,17,17,21,18,13}, ['R'] = {30,17,17,30,20,18,17},
        ['S'] = {15,16,16,14,1,1,30}, ['T'] = {31,4,4,4,4,4,4},
        ['U'] = {17,17,17,17,17,17,14}, ['V'] = {17,17,17,17,17,10,4},
        ['W'] = {17,17,17,21,21,21,10}, ['X'] = {17,17,10,4,10,17,17},
        ['Y'] = {17,17,10,4,4,4,4}, ['Z'] = {31,1,2,4,8,16,31}
    };
    if (ch >= 128 || (ch != ' ' && !rows[ch][3])) fail("unsupported UI glyph");
    for (unsigned row = 0; row < 7; ++row)
        for (unsigned col = 0; col < 5; ++col)
            if (rows[ch][row] & (16 >> col))
                uiRect(x + col * scale, y + row * scale, scale, scale, rgb, 0);
    return 1;
}

uint32_t uiPresent(void) {
    WGPUSurfaceTexture frame = WGPU_SURFACE_TEXTURE_INIT;
    wgpuSurfaceGetCurrentTexture(surface, &frame);
    if (frame.status == WGPUSurfaceGetCurrentTextureStatus_Outdated ||
        frame.status == WGPUSurfaceGetCurrentTextureStatus_Lost) {
        wgpuSurfaceConfigure(surface, &config);
        wgpuSurfaceGetCurrentTexture(surface, &frame);
    }
    if (frame.status != WGPUSurfaceGetCurrentTextureStatus_SuccessOptimal &&
        frame.status != WGPUSurfaceGetCurrentTextureStatus_SuccessSuboptimal)
        fail("could not acquire Wayland frame");
    WGPURenderPassColorAttachment color = WGPU_RENDER_PASS_COLOR_ATTACHMENT_INIT;
    color.view = wgpuTextureCreateView(frame.texture, NULL);
    color.loadOp = WGPULoadOp_Clear;
    color.storeOp = WGPUStoreOp_Store;
    color.clearValue = (WGPUColor){21/255., 14/255., 41/255., 1};
    WGPURenderPassDescriptor desc = WGPU_RENDER_PASS_DESCRIPTOR_INIT;
    desc.colorAttachmentCount = 1;
    desc.colorAttachments = &color;
    WGPUCommandEncoder encoder = wgpuDeviceCreateCommandEncoder(device, NULL);
    WGPURenderPassEncoder pass = wgpuCommandEncoderBeginRenderPass(encoder, &desc);
    size_t bytes = used * sizeof *rectangles;
    wgpuQueueWriteBuffer(queue, buffer, 0, rectangles, bytes);
    wgpuRenderPassEncoderSetPipeline(pass, pipeline);
    wgpuRenderPassEncoderSetVertexBuffer(pass, 0, buffer, 0, bytes);
    wgpuRenderPassEncoderDraw(pass, 4, used, 0, 0);
    wgpuRenderPassEncoderEnd(pass);
    wgpuRenderPassEncoderRelease(pass);
    WGPUCommandBuffer commands = wgpuCommandEncoderFinish(encoder, NULL);
    wgpuQueueSubmit(queue, 1, &commands);
    if (wgpuSurfacePresent(surface) != WGPUStatus_Success) fail("Wayland presentation failed");
    if (getenv("GILT_UI_TRACE"))
        fprintf(stderr, "submitted %u rectangles, presented %ux%u\n", used, config.width, config.height);
    used = 0;
    wgpuCommandBufferRelease(commands);
    wgpuCommandEncoderRelease(encoder);
    wgpuTextureViewRelease(color.view);
    wgpuTextureRelease(frame.texture);
    return 1;
}

void gpu_close(void) {
    wgpuDevicePoll(device, true, NULL);
    if (buffer) wgpuBufferRelease(buffer);
    if (pipeline) wgpuRenderPipelineRelease(pipeline);
    wgpuSurfaceUnconfigure(surface);
    wgpuSurfaceRelease(surface);
    wgpuQueueRelease(queue);
    wgpuDeviceRelease(device);
    wgpuInstanceRelease(instance);
}
