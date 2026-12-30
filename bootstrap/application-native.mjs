import {execFileSync} from "node:child_process";
import {mkdirSync, rmSync} from "node:fs";
import {join, resolve} from "node:path";
import {fileURLToPath} from "node:url";
import {compileApplication} from "./application.mjs";

function literal(text) {
    return `"${Array.from(Buffer.from(text), byte => "\\" + byte.toString(8).padStart(3, "0")).join("")}"`;
}

function control({role, name}, index) {
    if (role === "field") return `
    widgets[${index}] = gtk_entry_new();
    gtk_entry_set_placeholder_text(GTK_ENTRY(widgets[${index}]), ${literal(name)});
    gtk_accessible_update_property(GTK_ACCESSIBLE(widgets[${index}]), GTK_ACCESSIBLE_PROPERTY_LABEL, ${literal(name)}, -1);
    g_signal_connect(widgets[${index}], "activate", G_CALLBACK(submit), NULL);`;
    if (role === "submit") return `
    widgets[${index}] = gtk_button_new_with_label(${literal(name)});
    g_signal_connect(widgets[${index}], "clicked", G_CALLBACK(submit), NULL);`;
    if (role === "list") return `
    widgets[${index}] = create_list(&list${index}, ${literal(name)});`;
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

function render({role, fn, type}, index) {
    const value = `gilt_${fn}(state)`;
    if (role === "field") return `    required = ${value};
    gtk_accessible_update_property(GTK_ACCESSIBLE(widgets[${index}]), GTK_ACCESSIBLE_PROPERTY_REQUIRED, required, -1);`;
    if (role === "submit") return "";
    if (role === "list") return `    update_list(&list${index});`;
    if (role === "button") return `    actions[${index}] = ${value};`;
    if (type === "bool") return `    gtk_label_set_text(GTK_LABEL(widgets[${index}]), ${value} ? "true" : "false");`;
    return `    g_snprintf(text, sizeof text, "%llu", (U)${value});
    gtk_label_set_text(GTK_LABEL(widgets[${index}]), text);`;
}

function lists(controls, state) {
    if (!controls.some(c => c.role === "list")) return "";
    const type = state === "u64" ? "U" : "unsigned";
    return `
typedef struct {
    U key;
    const char *title, *href;
    GtkWidget *row;
} Item;

typedef struct {
    Item *items;
    size_t length;
    const char **statuses;
    size_t count;
    unsigned (*visible)(${type}, U, unsigned);
    unsigned (*status)(${type}, U);
    GtkLabel *output;
} List;

${controls.map(({role, fn, status, rows, statuses}, i) => role !== "list" ? "" : `
static Item items${i}[] = {${rows.map(row => `{${row.id}ULL, ${literal(row.title)}, ${literal(row.href)}}`).join(",\n")}};
static const char *statuses${i}[] = {${statuses.map(literal).join(", ")}};
static List list${i} = {items${i}, G_N_ELEMENTS(items${i}), statuses${i}, G_N_ELEMENTS(statuses${i}), gilt_${fn}, gilt_${status}};`).join("")}

static GtkWidget *create_list(List *list, const char *name) {
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    GtkWidget *output = gtk_label_new(NULL);
    list->output = GTK_LABEL(output);
    gtk_label_set_wrap(list->output, TRUE);
    gtk_label_set_wrap_mode(list->output, PANGO_WRAP_WORD_CHAR);
    gtk_box_append(GTK_BOX(box), output);
    GtkWidget *rows = gtk_list_box_new();
    gtk_accessible_update_property(GTK_ACCESSIBLE(rows), GTK_ACCESSIBLE_PROPERTY_LABEL, name, -1);
    gtk_list_box_set_selection_mode(GTK_LIST_BOX(rows), GTK_SELECTION_NONE);
    gtk_box_append(GTK_BOX(box), rows);
    for (size_t i = 0; i < list->length; i++) {
        Item *item = &list->items[i];
        GtkWidget *link = gtk_link_button_new_with_label(item->href, item->title);
        GtkLabel *label = GTK_LABEL(gtk_button_get_child(GTK_BUTTON(link)));
        gtk_label_set_wrap(label, TRUE);
        gtk_label_set_wrap_mode(label, PANGO_WRAP_WORD_CHAR);
        gtk_label_set_xalign(label, 0);
        item->row = gtk_list_box_row_new();
        gtk_list_box_row_set_activatable(GTK_LIST_BOX_ROW(item->row), FALSE);
        gtk_widget_set_focusable(item->row, FALSE);
        gtk_list_box_row_set_child(GTK_LIST_BOX_ROW(item->row), link);
        gtk_list_box_append(GTK_LIST_BOX(rows), item->row);
    }
    return box;
}

static void update_list(List *list) {
    size_t count = 0;
    for (size_t i = 0; i < list->length; i++) {
        Item *item = &list->items[i];
        gboolean visible = list->visible(state, item->key, strstr(item->title, submitted) != NULL);
        gtk_widget_set_visible(item->row, visible);
        if (visible) count++;
    }
    unsigned status = list->status(state, count);
    if (status >= list->count) g_error("unknown list status");
    char **parts = g_strsplit(list->statuses[status], "{query}", -1);
    char *text = g_strjoinv(submitted, parts);
    if (strcmp(gtk_label_get_text(list->output), text)) {
        gtk_label_set_text(list->output, text);
#if GTK_CHECK_VERSION(4, 14, 0)
        gtk_accessible_announce(GTK_ACCESSIBLE(list->output), text, GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM);
#endif
    }
    g_free(text);
    g_strfreev(parts);
}`;
}

function application({model, native, title}) {
    const {controls, effect, message} = model;
    const field = controls.findIndex(c => c.role === "field");
    const submit = controls.find(c => c.role === "submit");
    const name = title.charAt(0).toUpperCase() + title.slice(1);
    return `
#include <gtk/gtk.h>

static void trap(void) {
    g_error("application precondition failed");
}

${native}

static GtkWidget *widgets[${controls.length}];
static U actions[${controls.length}];
static U state;
${submit ? `static char *submitted;
static gboolean required;` : ""}
${lists(controls, model.state)}

static void render(U next) {
    char text[32];
    state = next;
${controls.map(render).join("\n")}
}

static void dispatch(U message) {
    for (unsigned i = 0; i < 65536; i++) {
        U next = gilt_update(state, message);
        ${effect ? `${message === "u64" ? "WidePair" : "Pair"} completion = gilt_effect(state, message);` : ""}
        render(next);
        ${effect ? `if (!completion.tag) return;
        message = completion.payload;` : "return;"}
    }
    g_error("application exceeded 65536 messages in one activation");
}

static void clicked(GtkButton *button, gpointer data) {
    dispatch(*(U *)data);
}
${submit ? `
static void submit(GtkWidget *sender, gpointer data) {
    const char *value = gtk_editable_get_text(GTK_EDITABLE(widgets[${field}]));
    if (required && !*value) {
        gtk_widget_grab_focus(widgets[${field}]);
        return;
    }
    g_free(submitted);
    submitted = g_strdup(value);
    dispatch(gilt_${submit.fn}(state, !*value));
}` : ""}

static void activate(GtkApplication *app, gpointer data) {
    GtkWidget *window = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(window), ${literal(name)});
    gtk_window_set_default_size(GTK_WINDOW(window), 460, ${submit ? 480 : 260});
    gtk_window_set_titlebar(GTK_WINDOW(window), gtk_header_bar_new());
    GtkWidget *scroll = gtk_scrolled_window_new();
    gtk_scrolled_window_set_policy(GTK_SCROLLED_WINDOW(scroll), GTK_POLICY_NEVER, GTK_POLICY_AUTOMATIC);
    gtk_window_set_child(GTK_WINDOW(window), scroll);
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 18);
    gtk_widget_set_valign(box, ${submit ? "GTK_ALIGN_START" : "GTK_ALIGN_CENTER"});
    gtk_widget_set_margin_top(box, 18);
    gtk_widget_set_margin_bottom(box, 18);
    gtk_widget_set_margin_start(box, 18);
    gtk_widget_set_margin_end(box, 18);
    gtk_scrolled_window_set_child(GTK_SCROLLED_WINDOW(scroll), box);
${controls.map(control).join("\n")}
    for (unsigned i = 0; i < G_N_ELEMENTS(widgets); i++) {
        gtk_widget_set_halign(widgets[i], ${submit ? "GTK_ALIGN_FILL" : "GTK_ALIGN_CENTER"});
        gtk_box_append(GTK_BOX(box), widgets[i]);
    }
    ${submit ? `submitted = g_strdup("");` : ""}
    render(gilt_initial());
    gtk_window_present(GTK_WINDOW(window));
    gtk_widget_grab_focus(widgets[0]);
}

int main(int argc, char **argv) {
    if (!gtk_init_check()) {
        g_printerr("Cannot open a display. Run this application in a graphical session with Wayland or X11.\\n");
        return 1;
    }
    GtkApplication *app = gtk_application_new(NULL, G_APPLICATION_NON_UNIQUE);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    ${submit ? "g_free(submitted);" : ""}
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
