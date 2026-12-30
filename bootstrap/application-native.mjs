import {execFileSync} from "node:child_process";
import {dirname, join} from "node:path";
import {fileURLToPath} from "node:url";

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

function render({role, fn, type, enabled, checked, max, compact}, index) {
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
        GtkRoot *root = gtk_widget_get_root(GTK_WIDGET(bar));
        if (gtk_widget_get_mapped(GTK_WIDGET(root)) && g_strcmp0(gtk_label_get_text(GTK_LABEL(counts[${index}])), text))
            gtk_accessible_announce(GTK_ACCESSIBLE(root), text, GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM);
#endif
        gtk_progress_bar_set_fraction(bar, (double)count / limit);
        gtk_label_set_text(GTK_LABEL(counts[${index}]), text);
        gtk_accessible_update_property(GTK_ACCESSIBLE(bar), GTK_ACCESSIBLE_PROPERTY_VALUE_TEXT, text, -1);
    }`;
    if (role === "field") return `    required = ${value};
    gtk_accessible_update_property(GTK_ACCESSIBLE(widgets[${index}]), GTK_ACCESSIBLE_PROPERTY_REQUIRED, required, -1);`;
    if (role === "submit") return "";
    if (role === "list") return `    update_list(&list${index}, ${compact ? `gilt_${compact}(state) ? 0 : 6` : 0});`;
    if (type === "bool") return `    gtk_label_set_text(GTK_LABEL(widgets[${index}]), ${value} ? "true" : "false");`;
    return `    g_snprintf(text, sizeof text, "%llu", (U)${value});
    gtk_label_set_text(GTK_LABEL(widgets[${index}]), text);`;
}

function append(item, index, controls, toggle) {
    const parent = item.parent ? `widgets[${controls.findIndex(c => c.id === item.parent)}]` : "box";
    const widget = ["switch", "progress"].includes(item.role) ? `group${index}` : `widgets[${index}]`;
    const center = ["text", "button"].includes(item.role);
    return `${control(item, index)}
    ${center ? `gtk_widget_set_halign(${widget}, GTK_ALIGN_CENTER);` : ""}
    gtk_box_append(GTK_BOX(${parent}), ${widget});${index === toggle ? `
    save_error = gtk_label_new(${literal(`Could not save ${item.name}.`)});
    gtk_label_set_wrap(GTK_LABEL(save_error), TRUE);
    gtk_widget_set_visible(save_error, FALSE);
    gtk_box_append(GTK_BOX(${parent}), save_error);` : ""}`;
}

function style({role, emphasis}, index) {
    if (!emphasis) return "";
    const cls = role === "button" ? "suggested-action" : "title-2";
    return `
    if (gilt_${emphasis}(state)) gtk_widget_add_css_class(widgets[${index}], "${cls}");
    else gtk_widget_remove_css_class(widgets[${index}], "${cls}");`;
}

function lists(controls, state, service) {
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
    GtkListBox *box;
} List;

${controls.map(({role, fn, status, rows, statuses}, i) => role !== "list" ? "" : `
static Item items${i}[] = {${rows.map(row => `{${row.id}ULL, ${literal(row.title)}, ${literal(row.href)}}`).join(",\n")}};
static const char *statuses${i}[] = {${statuses.map(literal).join(", ")}};
static List list${i} = {items${i}, G_N_ELEMENTS(items${i}), statuses${i}, G_N_ELEMENTS(statuses${i}), gilt_${fn}, gilt_${status}};`).join("")}

static void append_rows(List *list) {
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
        gtk_list_box_append(list->box, item->row);
    }
}

static GtkWidget *create_list(List *list, const char *name) {
    GtkWidget *box = gtk_box_new(GTK_ORIENTATION_VERTICAL, 8);
    GtkWidget *output = gtk_label_new(NULL);
    list->output = GTK_LABEL(output);
    gtk_label_set_wrap(list->output, TRUE);
    gtk_label_set_wrap_mode(list->output, PANGO_WRAP_WORD_CHAR);
    gtk_box_append(GTK_BOX(box), output);
    ${service ? `retry = gtk_button_new_with_label("Retry");
    gtk_box_append(GTK_BOX(box), retry);` : ""}
    GtkWidget *rows = gtk_list_box_new();
    gtk_accessible_update_property(GTK_ACCESSIBLE(rows), GTK_ACCESSIBLE_PROPERTY_LABEL, name, -1);
    gtk_list_box_set_selection_mode(GTK_LIST_BOX(rows), GTK_SELECTION_NONE);
    gtk_box_append(GTK_BOX(box), rows);
    list->box = GTK_LIST_BOX(rows);
    append_rows(list);
    return box;
}

static char *format_query(const char *template, const char *query) {
    char **parts = g_strsplit(template, "{query}", -1);
    char *text = g_strjoinv(query, parts);
    g_strfreev(parts);
    return text;
}

static void update_list(List *list, int spacing) {
    size_t count = 0;
    for (size_t i = 0; i < list->length; i++) {
        Item *item = &list->items[i];
        gboolean visible = list->visible(state, item->key, ${service ? "TRUE" : "strstr(item->title, submitted) != NULL"});
        gtk_widget_set_margin_top(item->row, spacing);
        gtk_widget_set_margin_bottom(item->row, spacing);
        gtk_widget_set_visible(item->row, visible);
        if (visible) count++;
    }
    unsigned status = list->status(state, count);
    if (status >= list->count) g_error("unknown list status %u for state %llu and %llu rows", status, state, (U)count);
    char *text = format_query(list->statuses[status], submitted);
    ${service ? `gtk_widget_set_visible(retry, failed_query != NULL);
    if (notice) {
        char *previous = text;
        text = accepted ? g_strconcat(notice, " ", previous, NULL) : g_strdup(notice);
        g_free(previous);
    }` : ""}
    if (strcmp(gtk_label_get_text(list->output), text)) {
        gtk_label_set_text(list->output, text);
#if GTK_CHECK_VERSION(4, 14, 0)
        GtkRoot *root = gtk_widget_get_root(GTK_WIDGET(list->output));
        if (gtk_widget_get_mapped(GTK_WIDGET(root)))
            gtk_accessible_announce(GTK_ACCESSIBLE(root), text, GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM);
#endif
    }
    g_free(text);
}`;
}

function liveList({url, maxBytes, maxRows, timeoutMs}, controls, submit, request) {
    const index = controls.findIndex(c => c.service);
    const {loading, failure} = controls[index];
    return `
#include <json-glib/json-glib.h>
#define GILT_APPLICATION_SCOPE
#define GILT_MONOTONIC_CLOCK
static void fail(const char *message) { g_error("%s", message); }
#include <runtime.c>
#define GILT_APPLICATION_HTTP
#include <http.c>

typedef struct {
    U ticket, message;
    char *query;
    TaskScope scope;
} Search;

static U epoch;
static GCancellable *pending;
static JsonParser *response;

static void wake_transfer(GCancellable *cancel, gpointer multi) {
    curl_multi_wakeup(multi);
}

static gboolean transfer(CURL *curl, GCancellable *cancel) {
    CURLM *multi = curl_multi_init();
    if (!multi) return FALSE;
    gulong handler = g_cancellable_connect(cancel, G_CALLBACK(wake_transfer), multi, NULL);
    gboolean ok = FALSE;
    if (curl_multi_add_handle(multi, curl) == CURLM_OK) {
        int running;
        while (!g_cancellable_is_cancelled(cancel) &&
               curl_multi_perform(multi, &running) == CURLM_OK) {
            if (!running) {
                int left;
                CURLMsg *message = curl_multi_info_read(multi, &left);
                ok = message && message->msg == CURLMSG_DONE && message->data.result == CURLE_OK;
                break;
            }
            if (curl_multi_poll(multi, NULL, 0, 1000, NULL) != CURLM_OK) break;
        }
        curl_multi_remove_handle(multi, curl);
    }
    g_cancellable_disconnect(cancel, handler);
    curl_multi_cleanup(multi);
    return ok;
}

static void stop_search(void) {
    active = gilt_cancel_active(active);
    if (pending) g_cancellable_cancel(pending);
    g_clear_object(&pending);
}

static void cancel_search(GtkButton *button, gpointer field) {
    stop_search();
    g_clear_pointer(&notice, g_free);
    render(state);
    gtk_widget_grab_focus(field);
}

static void window_removed(GtkApplication *app, GtkWindow *window, gpointer data) {
    stop_search();
}

static void free_search(gpointer data) {
    Search *search = data;
    g_free(search->query);
    g_free(search);
}

static gboolean has_nul_escape(const char *json) {
    while ((json = strchr(json, '\\\\'))) {
        json++;
        if (g_str_has_prefix(json, "u0000")) return TRUE;
        if (!*json) break;
        json++;
    }
    return FALSE;
}

static void count_member(JsonParser *parser, JsonObject *object, const char *name, guint *members) {
    (*members)++;
}

static void subtract_unique_members(JsonParser *parser, JsonObject *object, guint *members) {
    *members -= json_object_get_size(object);
}

static void fetch_rows(GTask *task, gpointer source, gpointer data, GCancellable *cancel) {
    Search *search = data;
    g_autofree char *escaped = g_uri_escape_string(search->query, NULL, FALSE);
    g_autofree char *url = g_strconcat(${literal(url)}, "?query=", escaped, NULL);
    g_autofree guint8 *bytes = g_malloc(${maxBytes} + 1);
    HttpRequest request = {.data = bytes, .body = ${maxBytes}, .headers = 65536};
    CURL *curl = curl_easy_init();
    long status = 0;
    long ms = remaining_ns(search->scope.deadline) / 1000000;
    gboolean ok = ms > 0 && http_destination_allowed(url) &&
        configure_url(curl, &request, url, ms) &&
        !curl_easy_setopt(curl, CURLOPT_TIMEOUT_MS, ms) &&
        !curl_easy_setopt(curl, CURLOPT_NOSIGNAL, 1L) &&
        transfer(curl, cancel) &&
        !curl_easy_getinfo(curl, CURLINFO_RESPONSE_CODE, &status) &&
        status >= 200 && status < 300;
    if (curl) curl_easy_cleanup(curl);
    if (g_task_return_error_if_cancelled(task)) return;
    bytes[request.result.t_count] = 0;
    g_autoptr(JsonParser) parser = json_parser_new();
    json_parser_set_strict(parser, TRUE);
    guint duplicates = 0;
    g_signal_connect(parser, "object-member", G_CALLBACK(count_member), &duplicates);
    g_signal_connect(parser, "object-end", G_CALLBACK(subtract_unique_members), &duplicates);
    gboolean valid = ok && g_utf8_validate((char *)bytes, request.result.t_count, NULL) &&
        !has_nul_escape((char *)bytes) &&
        json_parser_load_from_data(parser, (char *)bytes, request.result.t_count, NULL) && !duplicates;
    g_signal_handlers_disconnect_by_data(parser, &duplicates);
    if (valid)
        g_task_return_pointer(task, g_steal_pointer(&parser), g_object_unref);
    else g_task_return_pointer(task, NULL, NULL);
}

static const char *string_member(JsonObject *object, const char *key) {
    JsonNode *value = json_object_get_member(object, key);
    return value && json_node_get_value_type(value) == G_TYPE_STRING ? json_node_get_string(value) : NULL;
}

static gboolean whitespace(gunichar c) {
    return c == 0xfeff || c == 11 || g_unichar_isspace(c);
}

static gboolean nonblank(const char *text) {
    for (; *text; text = g_utf8_next_char(text)) {
        if (!whitespace(g_utf8_get_char(text))) return TRUE;
    }
    return FALSE;
}

static gboolean replace_rows(List *list, JsonParser *parser, U deadline) {
    JsonNode *root = parser ? json_parser_get_root(parser) : NULL;
    if (!root || !JSON_NODE_HOLDS_OBJECT(root)) return FALSE;
    if (json_object_get_size(json_node_get_object(root)) != 1) return FALSE;
    JsonNode *node = json_object_get_member(json_node_get_object(root), "rows");
    if (!node || !JSON_NODE_HOLDS_ARRAY(node)) return FALSE;
    JsonArray *rows = json_node_get_array(node);
    guint count = json_array_get_length(rows);
    if (count > ${maxRows}) return FALSE;
    g_autofree Item *items = g_new0(Item, count);
    for (guint i = 0; i < count; i++) {
        JsonNode *row = json_array_get_element(rows, i);
        if (!JSON_NODE_HOLDS_OBJECT(row)) return FALSE;
        JsonObject *object = json_node_get_object(row);
        if (json_object_get_size(object) != 3) return FALSE;
        const char *id = string_member(object, "id");
        const char *title = string_member(object, "title");
        const char *href = string_member(object, "href");
        guint64 key;
        if (!id || (*id == '0' && id[1]) || !g_ascii_string_to_unsigned(id, 10, 0, G_MAXUINT64, &key, NULL)
            || !title || !nonblank(title) || !href || strchr(href, '\\\\') ||
            !(g_str_has_prefix(href, "https://") || g_str_has_prefix(href, "http://"))) return FALSE;
        for (const char *p = href; *p; p = g_utf8_next_char(p))
            if (whitespace(g_utf8_get_char(p))) return FALSE;
        g_autoptr(GUri) uri = g_uri_parse(href, G_URI_FLAGS_NONE, NULL);
        if (!uri || !g_uri_get_host(uri) || !*g_uri_get_host(uri)) return FALSE;
        for (guint j = 0; j < i; j++) if (items[j].key == key) return FALSE;
        items[i] = (Item){key, title, href};
    }
    if (!remaining_ns(deadline)) return FALSE;
    for (size_t i = 0; i < list->length; i++) gtk_list_box_remove(list->box, list->items[i].row);
    if (accepted) g_free(list->items);
    g_set_object(&response, parser);
    list->items = g_steal_pointer(&items);
    list->length = count;
    append_rows(list);
    return TRUE;
}

static void completed(GObject *source, GAsyncResult *result, gpointer data) {
    g_application_release(G_APPLICATION(source));
    Search *search = g_task_get_task_data(G_TASK(result));
    gboolean publish = gilt_publish(epoch, active, search->ticket);
    active = gilt_keep_active(epoch, active, search->ticket);
    if (!publish) return;
    g_clear_object(&pending);
    g_autoptr(JsonParser) parser = g_task_propagate_pointer(G_TASK(result), NULL);
    g_clear_pointer(&notice, g_free);
    if (!replace_rows(&list${index}, parser, search->scope.deadline)) {
        notice = format_query(${literal(failure)}, search->query);
        failed_query = g_steal_pointer(&search->query);
        render(state);
        return;
    }
    accepted = TRUE;
    g_free(submitted);
    submitted = g_steal_pointer(&search->query);
    dispatch(search->message);
}

static void search_rows(const char *value, gboolean retrying) {
    U message = gilt_${submit.fn}(state, !*value);
    ${request ? `if (!gilt_${request}(state, message, retrying)) return;` : ""}
    if (!gilt_issue_search(epoch)) return;
    stop_search();
    active = gilt_start_active(epoch, active);
    epoch = gilt_start_epoch(epoch);
    Search *search = g_new(Search, 1);
    *search = (Search){epoch, message, g_strdup(value),
                       new_scope(NULL, 0, 1, deadline_ns(${timeoutMs}ULL * 1000000))};
    g_free(notice);
    notice = format_query(${literal(loading)}, value);
    g_clear_pointer(&failed_query, g_free);
    render(state);
    GApplication *app = g_application_get_default();
    g_application_hold(app);
    pending = g_cancellable_new();
    GTask *task = g_task_new(app, pending, completed, NULL);
    g_task_set_task_data(task, search, free_search);
    g_task_run_in_thread(task, fetch_rows);
    g_object_unref(task);
}`;
}

function storage({app, id, checked}) {
    return `
#include <fcntl.h>
#include <unistd.h>
#include <glib/gstdio.h>

static GtkWidget *save_error;

static char *preference_path(void) {
    return g_build_filename(g_get_user_config_dir(), "gilt", ${literal(app)}, ${literal(id)}, NULL);
}

static gboolean should_toggle(void) {
    g_autofree char *path = preference_path();
    int fd = g_open(path, O_RDONLY | O_NONBLOCK | O_NOFOLLOW, 0);
    if (fd < 0) return FALSE;
    char value[2];
    ssize_t length = read(fd, value, sizeof value);
    close(fd);
    return length == 1 && (value[0] == '0' || value[0] == '1') &&
        gilt_${checked}(state) != (value[0] == '1');
}

static void save_preference(void) {
    g_autofree char *path = preference_path();
    g_autofree char *directory = g_path_get_dirname(path);
    const char *value = gilt_${checked}(state) ? "1" : "0";
    gboolean saved = g_mkdir_with_parents(directory, 0700) == 0 &&
        g_file_set_contents_full(path, value, 1, G_FILE_SET_CONTENTS_CONSISTENT, 0600, NULL);
    gtk_widget_set_visible(save_error, !saved);
#if GTK_CHECK_VERSION(4, 14, 0)
    if (!saved) gtk_accessible_announce(GTK_ACCESSIBLE(gtk_widget_get_root(save_error)), gtk_label_get_text(GTK_LABEL(save_error)),
        GTK_ACCESSIBLE_ANNOUNCEMENT_PRIORITY_MEDIUM);
#endif
}`;
}

function application({model, native, title}) {
    const {controls, effect, message, service, preference} = model;
    const toggle = preference && controls.findIndex(c => c.id === preference.id);
    const {field, request} = model;
    const submit = controls.find(c => c.id === model.submit);
    const name = title.charAt(0).toUpperCase() + title.slice(1);
    return `
#include <gtk/gtk.h>

static U state;
#define trap() g_error("application precondition failed in %s for state %llu", __func__, state)

${native}

static GtkWidget *widgets[${controls.length}];
static GtkWidget *counts[${controls.length}];
static U actions[${controls.length}];
static gboolean rendering;
${submit ? `static char *submitted;
static gboolean required;` : ""}
${service ? `static char *notice;
static char *failed_query;
static GtkWidget *retry;
static GtkWidget *cancel_button;
static gboolean accepted, active;` : ""}
${lists(controls, model.state, service)}
${preference ? storage(preference) : ""}

static void render(U next) {
    char text[32];
    rendering = TRUE;
    state = next;
    ${service ? "gtk_widget_set_visible(cancel_button, active);" : ""}
${controls.map((item, index) => render(item, index) + style(item, index)).join("\n")}
    rendering = FALSE;
}

static void dispatch(U message) {
    for (unsigned i = 0; i < ${model.messageLimit}; i++) {
        U next = gilt_update(state, message);
        ${effect ? `${message === "u64" ? "WidePair" : "Pair"} completion = gilt_effect(state, message);` : ""}
        render(next);
        ${effect ? `if (!completion.tag) return;
        message = completion.payload;` : "return;"}
    }
    g_error("application exceeded ${model.messageLimit} messages in one activation");
}

${service ? `${liveList(service, controls, submit, request)}

static void retry_search(GtkButton *button, gpointer data) {
    if (!failed_query) return;
    gtk_entry_grab_focus_without_selecting(GTK_ENTRY(widgets[${field}]));
    search_rows(failed_query, TRUE);
}` : ""}
static void toggled(GtkSwitch *widget, GParamSpec *property, gpointer data) {
    if (rendering) return;
    dispatch(*(U *)data);
    ${preference ? `if (GTK_WIDGET(widget) == widgets[${toggle}]) save_preference();` : ""}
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
    ${service ? "search_rows(value, FALSE);" : `U message = gilt_${submit.fn}(state, !*value);
    ${request ? `if (!gilt_${request}(state, message, FALSE)) return;` : ""}
    g_free(submitted);
    submitted = g_strdup(value);
    dispatch(message);`}
}` : ""}

static void activate(GtkApplication *app, gpointer data) {
    GtkWidget *window = gtk_application_window_new(app);
    gtk_window_set_title(GTK_WINDOW(window), ${literal(name)});
    gtk_window_set_default_size(GTK_WINDOW(window), 460, ${submit || controls.some(c => c.role === "column") ? 480 : 260});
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
${controls.map((item, index) => append(item, index, controls, toggle) + (service && item === submit ? `
    cancel_button = gtk_button_new_with_label("Cancel");
    g_signal_connect(cancel_button, "clicked", G_CALLBACK(cancel_search), widgets[${field}]);
    gtk_box_append(GTK_BOX(gtk_widget_get_parent(widgets[${index}])), cancel_button);` : "")).join("\n")}
    ${service ? `g_signal_connect(retry, "clicked", G_CALLBACK(retry_search), NULL);` : ""}
    ${submit ? `submitted = g_strdup("");` : ""}
    render(gilt_initial());
    ${preference ? `if (should_toggle()) dispatch(actions[${toggle}]);` : ""}
    gtk_window_present(GTK_WINDOW(window));
    gtk_widget_grab_focus(widgets[${Math.max(0, controls.findIndex(c => ["field", "switch", "text", "button"].includes(c.role)))}]);
}

int main(int argc, char **argv) {
    if (!gtk_init_check()) {
        g_printerr("Cannot open a display. Run this application in a graphical session with Wayland or X11.\\n");
        return 1;
    }
    ${service ? "if (curl_global_init(CURL_GLOBAL_DEFAULT)) return 1;" : ""}
    GtkApplication *app = gtk_application_new(NULL, G_APPLICATION_NON_UNIQUE);
    g_signal_connect(app, "activate", G_CALLBACK(activate), NULL);
    ${service ? `g_signal_connect(app, "window-removed", G_CALLBACK(window_removed), NULL);` : ""}
    int status = g_application_run(G_APPLICATION(app), argc, argv);
    ${submit ? "g_free(submitted);" : ""}
    ${service ? `curl_global_cleanup();
    g_free(notice);
    g_free(failed_query);
    g_clear_object(&response);
    if (accepted) g_free(list${controls.findIndex(c => c.service)}.items);` : ""}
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
        const extra = compiled.model.service ? ["libcurl >= 7.68", "json-glib-1.0 >= 1.10"] : [];
        flags = execFileSync("pkg-config", ["--cflags", "--libs", "gtk4", ...extra], {encoding: "utf8"}).trim().split(/\s+/);
    } catch {
        const extra = compiled.model.service ? ", libcurl 7.68 and JSON-GLib 1.10" : "";
        throw Error(`install pkg-config and the GTK 4${extra} development files to build a native application`);
    }
    const header = fileURLToPath(new URL("./scalar.h", import.meta.url));
    execFileSync(process.env.CC || "gcc", ["-std=gnu11", "-O2", "-include", header,
        "-I", dirname(header), "-x", "c", "-", "-o", join(directory, "program"), ...flags], {input: application(compiled)});
}
