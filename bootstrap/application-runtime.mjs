import {existsSync, readFileSync} from "node:fs";

const installed = new URL("./json.js", import.meta.url);
export const decoder = readFileSync(existsSync(installed) ? installed : new URL("../src/web/json.js", import.meta.url), "utf8");
const {jsonDecoder} = await import(`data:text/javascript;base64,${Buffer.from(decoder + "\nexport {jsonDecoder};").toString("base64")}`);

export function valid(value) {
    return typeof value === "string" && value.isWellFormed() && !value.includes("\0");
}

export function validateRows(rows, file) {
    if (!Array.isArray(rows)) throw Error(`${file}: expected rows`);
    const keys = new Set();
    for (const [i, row] of rows.entries()) {
        const path = `${file}: rows[${i}]`;
        if (!row || typeof row !== "object" || Array.isArray(row))
            throw Error(`${path}=${JSON.stringify(row)}: expected a record`);
        const {id, title, href} = row;
        if (typeof id !== "string" || !/^(0|[1-9]\d{0,19})$/.test(id) || BigInt(id) > 18446744073709551615n)
            throw Error(`${path}.id=${JSON.stringify(id)}: expected an unsigned 64-bit decimal row id`);
        if (keys.has(id)) throw Error(`${path}.id=${id}: duplicate row`);
        keys.add(id);
        if (!valid(title) || !title.trim())
            throw Error(`${path}.title=${JSON.stringify(title)}: expected a nonblank title`);
        if (!valid(href) || !/^https?:\/\/[^/?#\\\s]+(?:[/?#][^\\\s]*)?$/.test(href) ||
            /%(?![\da-f]{2})/i.test(href) || !URL.canParse(href))
            throw Error(`${path}.href=${JSON.stringify(href)}: expected an HTTP or HTTPS link`);
    }
    return rows.map(({id, title, href}) => ({id, title, href}));
}

export async function fetchRows({url, maxBytes, maxRows, timeoutMs}, query, signal, now = () => performance.now()) {
    const deadline = now() + timeoutMs;
    const controller = new AbortController();
    const timer = setTimeout(() => controller.abort(), timeoutMs);
    const stop = () => {
        clearTimeout(timer);
        controller.abort();
    };
    signal?.addEventListener("abort", stop, {once: true});
    try {
        signal?.throwIfAborted();
        const response = await fetch(`${url}?query=${encodeURIComponent(query)}`, {
            redirect: "error", credentials: "omit", referrerPolicy: "no-referrer",
            cache: "no-store", signal: controller.signal,
        });
        if (!response.ok || !response.body) throw Error(`GET failed: ${response.status}`);
        const reader = response.body.getReader();
        const bytes = new Uint8Array(maxBytes);
        let length = 0;
        for (;;) {
            const {done, value} = await reader.read();
            if (done) break;
            if (value.length > maxBytes - length) throw Error("response exceeds maxBytes");
            bytes.set(value, length);
            length += value.length;
        }
        const decode = jsonDecoder("Catalog", [["rows", {type: "list", limit: maxRows,
            fields: ["id", "title", "href"].map(key => [key, {type: "string", limit: maxBytes}])}]]);
        const text = new TextDecoder("utf-8", {fatal: true, ignoreBOM: true}).decode(bytes.subarray(0, length));
        const rows = validateRows(decode(text).rows, url);
        controller.signal.throwIfAborted();
        if (now() >= deadline) throw new DOMException("Search deadline expired", "TimeoutError");
        return rows;
    } finally {
        signal?.removeEventListener("abort", stop);
        stop();
    }
}

export function mount(model, api, commit, transport = fetchRows, snapshot) {
    let state;
    let submitted = "";
    let epoch = 0n, active = false, failed = false, requested = "", accepted;
    let actions, pending, disposed = false;
    const queue = [];
    let draining = false;
    function update(message) {
        return {
            next: api.update(state, message),
            completion: model.effect ? api.effect(state, message) : null,
        };
    }
    function render(next) {
        const handlers = new Map();
        const view = model.controls.map(({id, name, role, fn, checked, max, enabled, emphasis,
                                          rows, statuses, status, compact, loading, failure}) => {
            if (role === "list") {
                const visible = (accepted ?? rows).filter(row =>
                    api[fn](next, BigInt(row.id), !!accepted || row.title.includes(submitted)));
                const index = api[status](next, BigInt(visible.length));
                const template = statuses[index];
                if (template === undefined) throw Error(`unknown status ${index} from ${status} for state ${next}`);
                let label = template.replaceAll("{query}", () => submitted);
                if (active || failed) label = (active ? loading : failure).replaceAll("{query}", () => requested)
                    + (accepted ? ` ${label}` : "");
                return {id, role, name, rows: visible, compact: compact && api[compact](next),
                    status: label, ...(active && {loading: true}), ...(failed && {failed})};
            }
            if (role === "field") return {id, role, name, required: api[fn](next), value: submitted};
            if (role === "submit") {
                handlers.set(id, value => api[fn](next, value === ""));
                return {id, role, name};
            }
            const value = api[fn](next);
            const node = {id, role};
            if (emphasis) node.emphasis = api[emphasis](next);
            if (role === "text") return {...node, text: String(value)};
            if (role === "row" || role === "column") return {...node, gap: value};
            if (role === "notice") return {...node, name, visible: value};
            if (role === "progress") {
                const limit = api[max](next);
                if (!limit || value > limit) throw Error(`invalid progress ${id}: ${value}/${limit}`);
                return {...node, name, value, max: limit};
            }
            if (checked) node.checked = api[checked](next);
            if (enabled) node.enabled = api[enabled](next);
            handlers.set(id, {message: value, enabled: node.enabled !== false});
            return {...node, name};
        });
        state = next;
        actions = handlers;
        if (!snapshot) commit({state, view});
    }
    render(api.initial());
    function activate(id, value) {
        if (disposed) return;
        if (!actions.has(id)) throw Error(`unknown button ${id}`);
        const action = actions.get(id);
        if (typeof action === "function") {
            if (typeof value !== "string" || !value.isWellFormed() || /[\r\n\0]/.test(value))
                throw Error("expected single-line text");
            if (model.service) {
                if (!api.issue_search(epoch)) return;
                pending?.abort();
                const request = pending = new AbortController();
                active = api.start_active(epoch, active);
                const ticket = epoch = api.start_epoch(epoch);
                requested = value;
                failed = false;
                render(state);
                function finish(rows) {
                    if (disposed) return;
                    const publish = api.publish(epoch, active, ticket);
                    active = api.keep_active(epoch, active, ticket);
                    if (!publish) return;
                    pending = undefined;
                    if (!rows) {
                        failed = true;
                        render(state);
                        return;
                    }
                    accepted = rows;
                    dispatch({message: action(value), value});
                }
                if (snapshot) return finish(snapshot.rows);
                return transport(model.service, value, request.signal).then(finish, () => finish(null));
            }
            dispatch({message: action(value), value});
        } else if (action.enabled) dispatch(action);
    }
    function dispatch(event) {
        queue.push(event);
        if (draining) return;
        draining = true;
        try {
            for (let i = 0; i < queue.length; i++) {
                if (i === model.messageLimit) throw Error(`application exceeded ${model.messageLimit} messages in one activation`);
                const {message, value} = queue[i];
                const {next, completion} = update(message);
                if (value !== undefined) submitted = value;
                render(next);
                if (completion?.[0] === 1) queue.push({message: completion[1]});
            }
        } finally {
            queue.length = 0;
            draining = false;
        }
    }
    activate.retry = () => {
        if (failed) return activate(model.submit, requested);
    };
    activate.cancel = () => {
        if (!active) return;
        active = api.cancel_active(active);
        pending.abort();
        pending = undefined;
        if (!disposed) render(state);
    };
    activate.dispose = () => {
        disposed = true;
        activate.cancel();
        failed = false;
        actions.clear();
    };
    if (snapshot) {
        if (snapshot.query !== null)
            activate(model.submit, snapshot.query);
        snapshot = undefined;
        render(state);
    }
    return activate;
}
