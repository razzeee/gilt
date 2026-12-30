import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Gio from 'gi://Gio';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';

export default class Probe {
    enable() {
        const seat = global.stage.get_context().get_backend().get_default_seat();
        const keyboard = seat.create_virtual_device(Clutter.InputDeviceType.KEYBOARD_DEVICE);
        const pointer = seat.create_virtual_device(Clutter.InputDeviceType.POINTER_DEVICE);
        const now = GLib.get_monotonic_time;
        const reply = data => GLib.file_set_contents('/result/reply', JSON.stringify(data));
        this.timer = GLib.timeout_add(0, 40, () => {
            if (!GLib.file_test('/result/request', GLib.FileTest.EXISTS))
                return true;
            try {
                const [, bytes] = GLib.file_get_contents('/result/request');
                GLib.unlink('/result/request');
                const [cmd, a, b] = JSON.parse(new TextDecoder().decode(bytes));
                if (cmd === 'activate') {
                    Main.overview.hide();
                    Main.activateWindow(global.get_window_actors().map(x => x.meta_window).find(x => x.get_pid() === a));
                }
                const w = global.display.get_focus_window();
                if (cmd === 'start') {
                    if (Main.layoutManager._startingUp) reply(false);
                    else { Main.overview.hide(); reply(true); }
                    return true;
                }
                if (cmd === 'resize') w.move_resize_frame(true, 180, 60, a, b);
                if (cmd === 'clipboard') St.Clipboard.get_default().set_text(St.ClipboardType.CLIPBOARD, a);
                if (cmd === 'key') keyboard.notify_key(now(), a, b);
                if (cmd === 'move') pointer.notify_absolute_motion(now(), a, b);
                if (cmd === 'button') pointer.notify_button(now(), 1, a);
                const r = w?.get_frame_rect();
                if (cmd === 'shot') {
                    const s = Gio.File.new_for_path('/result/' + a + '.png').replace(null, false, 0, null);
                    new Shell.Screenshot().screenshot_area(r.x, r.y, r.width, r.height, s, (obj, res) => {
                        obj.screenshot_area_finish(res);
                        s.close(null);
                        reply(true);
                    });
                } else reply(r ? [r.x, r.y, r.width, r.height] : []);
            } catch (e) { reply(String(e)); }
            return true;
        });
    }

    disable() {
        GLib.source_remove(this.timer);
    }
}
