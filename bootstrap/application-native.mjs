import {execFileSync} from "node:child_process";
import {mkdirSync, rmSync} from "node:fs";
import {join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {compileApplication} from "./application.mjs";

function literal(text) {
    return `"${Array.from(Buffer.from(text), byte => "\\" + byte.toString(8).padStart(3, "0")).join("")}"`;
}

function control({role, name}, index) {
    if (role === "row" || role === "column") return `
    widgets[${index}] = gtk_box_new(GTK_ORIENTATION_${role === "row" ? "HORIZONTAL" : "VERTICAL"}, 0);`;
    if (role === "notice") return `
    widgets[${index}] = gtk_label_new(${literal(name)});
    gtk_label_set_wrap(GTK_LABEL(widgets[${index}]), TRUE);`;
    if (role === "switch") return `
    GtkWidget *group${index} = gtk_box_new(GTK_ORIENTATION_HORIZONTAL, 12);
    GtkWidget *label${index} = gtk_label_new(${literal(name)});
    gtk_label_set_wrap(GTK_LABEL(label${index}), TRUE);
    gtk_label_set_xalign(GTK_LABEL(label${index}), 0);
    gtk_widget_set_hexpand(label${index}, TRUE);
    widgets[${index}] = gtk_switch_new();
    gtk_widget_set_valign(widgets[${index}], GTK_ALIGN_CENTER);
    gtk_accessible_update_relation(GTK_ACCESSIBLE(widgets[${index}]), GTK_ACCESSIBLE_RELATION_LABELLED_BY, label${index}, NULL, -1);
    gtk_box_append(GTK_BOX(group${index}), label${index});
    gtk_box_append(GTK_BOX(group${index}), widgets[${index}]);
    g_signal_connect(widgets[${index}], "notify::active", G_CALLBACK(toggled), &actions[${index}]);`;
    if (role === "progress") return `
    GtkWidget *group${index} = gtk_box_new(GTK_ORIENTATION_VERTICAL, 6);
    counts[${index}] = gtk_label_new(NULL);
    gtk_label_set_wrap(GTK_LABEL(counts[${index}]), TRUE);
    widgets[${index}] = gtk_progress_bar_new();
    gtk_widget_set_hexpand(widgets[${index}], TRUE);
    gtk_box_append(GTK_BOX(group${index}), counts[${index}]);
    gtk_box_append(GTK_BOX(group${index}), widgets[${index}]);
    gtk_accessible_update_property(GTK_ACCESSIBLE(widgets[${index}]), GTK_ACCESSIBLE_PROPERTY_LABEL, ${literal(name)}, -1);`;
    if (role === "button") return `
    widgets[${index}] = gtk_button_new_with_label(${literal(name)});
    g_signal_connect(widgets[${index}], "clicked", G_CALLBACK(clicked), &actions[${index}]);`;
    if (role === "text") return `
    widgets[${index}] = gtk_label_new(NULL);
    gtk_label_set_selectable(GTK_LABEL(widgets[${index}]), TRUE);
    gtk_label_set_wrap(GTK_LABEL(widgets[${index}]), TRUE);
    gtk_label_set_wrap_mode(GTK_LABEL(widgets[${index}]), PANGO_WRAP_WORD_CHAR);
    gtk_widget_add_css_class(widgets[${index}], "title-1");`;
    throw Error(`unsupported native control: ${role}`);
}

function render({role, fn, type, enabled, checked, max}, index) {
    const value = `gilt_${fn}(state)`;
    if (role === "row" || role === "column") return `    gtk_box_set_spacing(GTK_BOX(widgets[${index}]), ${value});`;
    if (role === "notice") return `    {
        GtkWidget *notice = widgets[${index}];
        gboolean visible = ${value};
#if GTK_CHECK_VERSION(4, 14, 0)
        if (visible && !gtk_widget_get_visible(notice))
            gtk_accessible_announce(GTK_ACCESSIBLE(gtk_widget_get_root(notice)), gtk_label_get_text(GTK_LABEL(notice)), GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM);
#endif
        gtk_widget_set_visible(notice, visible);
    }`;
    if (role === "button" || role === "switch") {
        let body = `    actions[${index}] = ${value};`;
        if (enabled) body += `\n    gtk_widget_set_sensitive(widgets[${index}], gilt_${enabled}(state));`;
        if (checked) body += `\n    gtk_switch_set_active(GTK_SWITCH(widgets[${index}]), gilt_${checked}(state));`;
        return body;
    }
    if (role === "progress") return `    {
        unsigned count = ${value}, limit = gilt_${max}(state);
        if (!limit || count > limit) g_error("invalid progress: %u/%u", count, limit);
        GtkProgressBar *bar = GTK_PROGRESS_BAR(widgets[${index}]);
        g_snprintf(text, sizeof text, "%u of %u", count, limit);
#if GTK_CHECK_VERSION(4, 14, 0)
        if (gtk_widget_get_mapped(GTK_WIDGET(bar)) && g_strcmp0(gtk_label_get_text(GTK_LABEL(counts[${index}])), text))
            gtk_accessible_announce(GTK_ACCESSIBLE(bar), text, GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM);
#endif
        gtk_progress_bar_set_fraction(bar, (double)count / limit);
        gtk_label_set_text(GTK_LABEL(counts[${index}]), text);
        gtk_accessible_update_property(GTK_ACCESSIBLE(bar), GTK_ACCESSIBLE_PROPERTY_VALUE_TEXT, text, -1);
    }`;
    if (type === "bool") return `    gtk_label_set_text(GTK_LABEL(widgets[${index}]), ${value} ? "true" : "false");`;
    return `    g_snprintf(text, sizeof text, "%llu", (U)${value});
    gtk_label_set_text(GTK_LABEL(widgets[${index}]), text);`;
}

function append(item, index, controls) {
    const parent = item.parent ? `widgets[${controls.findIndex(c => c.id === item.parent)}]` : "box";
    const widget = ["switch", "progress"].includes(item.role) ? `group${index}` : `widgets[${index}]`;
    const center = ["text", "button"].includes(item.role);
    return `${control(item, index)}
    ${center ? `gtk_widget_set_halign(${widget}, GTK_ALIGN_CENTER);` : ""}
    gtk_box_append(GTK_BOX(${parent}), ${widget});`;
}

function style({role, emphasis}, index) {
    if (!emphasis) return "";
    const cls = role === "button" ? "suggested-action" : "title-2";
    return `
    if (gilt_${emphasis}(state)) gtk_widget_add_css_class(widgets[${index}], "${cls}");
    else gtk_widget_remove_css_class(widgets[${index}], "${cls}");`;
}

function application({model, native, title}) {
    const {controls, effect, message} = model;
    const name = title.charAt(0).toUpperCase() + title.slice(1);
    return `
#include <gtk/gtk.h>

static void trap(void) {
    g_error("application precondition failed");
}

${native}

static GtkWidget *widgets[${controls.length}];
static GtkWidget *counts[${controls.length}];
static U actions[${controls.length}];
static U state;
static gboolean rendering;

static void render(U next) {
    char text[32];
    rendering = TRUE;
    state = next;
${controls.map((item, index) => render(item, index) + style(item, index)).join("\n")}
    rendering = FALSE;
}

static void clicked(GtkButton *button, gpointer data) {
    U message = *(U *)data;
    for (unsigned i = 0; i < 65536; i++) {
        U next = gilt_update(state, message);
        ${effect ? `${message === "u64" ? "WidePair" : "Pair"} completion = gilt_effect(state, message);` : ""}
        render(next);
        ${effect ? `if (!completion.tag) return;
        message = completion.payload;` : "return;"}
    }
    g_error("application exceeded 65536 messages in one activation");
}

static void toggled(GtkSwitch *widget, GParamSpec *property, gpointer data) {
    if (!rendering) clicked(NULL, data);
}

static void activate(GtkApplication *app, gpointer data) {
    GtkWidget *window = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(window), ${literal(name)});
    gtk_window_set_default_size(GTK_WINDOW(window), 460, ${controls.some(c => c.role === "column") ? 480 : 260});
    gtk_window_set_titlebar(GTK_WINDOW(window), gtk_header_bar_new());
    GtkWidget *scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_window_set_child(GTK_WINDOW(window), scroll);
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 18);
    gtk_widget_set_valign(box, GTK_ALIGN_CENTER);
    gtk_widget_set_margin_top(box, 18);
    gtk_widget_set_margin_bottom(box, 18);
    gtk_widget_set_margin_start(box, 18);
    gtk_widget_set_margin_end(box, 18);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), box);
${controls.map(append).join("\n")}
    render(gilt_initial());
    gtk_window_present(GTK_WINDOW(window));
    gtk_widget_grab_focus(widgets[${Math.max(0, controls.findIndex(c => ["switch", "text", "button"].includes(c.role)))}]);
}

int main(int argc, char **argv) {
    if (!gtk_init_check()) {
        g_printerr("Cannot open a display. Run this application in a graphical session with Wayland or X11.\\n");
        return 1;
    }
    GtkApplication *app = gtk_application_new(NULL, G_APPLICATION_NON_UNIQUE);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    g_object_unref(app);
    return status;
}
`;
}

export function buildNative(compiled, directory) {
    if (process.platform !== "linux" || process.arch !== "x64")
        throw Error("native applications require Linux x86-64");
    let flags;
    try {
        flags = execFileSync("pkg-config", ["--cflags", "--libs", "gtk4"], {encoding: "utf8"}).trim().split(/\s+/);
    } catch {
        throw Error("install pkg-config and the GTK 4 development files to build a native application");
    }
    const header = fileURLToPath(new URL("./scalar.h", import.meta.url));
    execFileSync(process.env.CC || "gcc", ["-std=gnu11", "-O2", "-include", header,
        "-x", "c", "-", "-o", join(directory, "program"), ...flags], {input: application(compiled)});
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
    try {
        const project = resolve(process.argv[2]);
        const compiled = compileApplication(project);
        const driver = fileURLToPath(new URL("./gilt-driver", import.meta.url));
        execFileSync(driver, ["verify", project], {stdio: ["ignore", "pipe", "pipe"]});
        const directory = process.argv[6];
        mkdirSync(directory);
        try {
            buildNative(compiled, directory);
        } catch (error) {
            rmSync(directory, {recursive: true, force: true});
            throw error;
        }
    } catch (error) {
        console.error(`gilt: ${error.message}`);
        process.exitCode = 2;
    }
}
