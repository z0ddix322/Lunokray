import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {activate, catalog, makeDragSource} from './apps.js';
import {workspaces} from './workspaces.js';
import {clamp, parseFiles, rankApps} from './model.js';
import {add, appIcon, box, button, icon, label, titleRow, tool} from './ui.js';

const MASK = St.ButtonMask.ONE | St.ButtonMask.THREE;

function openPath(view, path) {
    const {t} = view.shell;
    view.close();
    const uri = Gio.File.new_for_path(path).get_uri();
    const context = global.create_app_launch_context(0, -1);
    Gio.AppInfo.launch_default_for_uri_async(uri, context, null, (_, result) => {
        try {
            Gio.AppInfo.launch_default_for_uri_finish(result);
        } catch {
            if (!view.shell.dead)
                Main.notify('Lunokray', t('failed'));
        }
    });
}

class FileSearch {
    constructor(view, refresh) {
        this.view = view;
        this.refresh = refresh;
        this.items = [];
        this.status = '';
        this.job = null;
        const path = GLib.build_filenamev([view.shell.extension.path, 'lunokray-core']);
        this.program = GLib.file_test(path, GLib.FileTest.IS_EXECUTABLE)
            ? path : GLib.find_program_in_path('lunokray-core');
        view.defer(() => this.stop());
    }

    stop() {
        this.view.cancel('find');
        if (this.job) {
            const job = this.job;
            this.job = null;
            job.cancel.cancel();
            job.process.force_exit();
        }
    }

    find(query, limit) {
        this.stop();
        this.items = [];
        this.status = '';
        if (!query || (query.length < 2 && !/\p{Script=Han}/u.test(query)))
            return;
        if (!this.program) {
            this.status = 'missingCore';
            return;
        }
        this.status = 'searching';
        this.view.after('find', 160, () => {
            const args = [this.program, 'search', query, '--limit', String(limit)];
            if (this.view.shell.settings.get_boolean('home-only'))
                args.push('--home-only');
            const cancel = new Gio.Cancellable();
            const flags = Gio.SubprocessFlags.STDOUT_PIPE | Gio.SubprocessFlags.STDERR_SILENCE;
            let process;
            try {
                process = Gio.Subprocess.new(args, flags);
            } catch {
                this.status = 'searchFailure';
                this.refresh();
                return;
            }
            this.job = {process, cancel};
            process.communicate_utf8_async(null, cancel, (proc, result) => {
                let output;
                try {
                    const [, stdout] = proc.communicate_utf8_finish(result);
                    if (proc.get_successful())
                        output = stdout;
                } catch {
                    // Canceled or unavailable. A later request always wins.
                }
                if (cancel.is_cancelled() || this.job?.process !== proc || this.view.dead)
                    return;
                this.job = null;
                this.status = output === undefined ? 'searchFailure' : '';
                this.items = output === undefined ? [] : parseFiles(output, limit);
                this.refresh();
            });
        });
    }
}

export function launcher(view) {
    const {shell, body} = view;
    const {t, settings} = shell;
    const fileSearch = settings.get_boolean('file-search');
    const entry = new St.Entry({
        style_class: 'lk-entry',
        style: 'color: ' + view.theme.ink + ';',
        hint_text: t(fileSearch ? 'hint' : 'appHint'),
        can_focus: true,
        x_expand: true,
    });
    const text = entry.clutter_text;
    text.set_max_length(180);
    view.focus = text;
    const apps = shell.catalog ??= catalog(shell);
    const results = box(true, 'lk-tight');
    const caption = label('', 'lk-small', true);
    const pageSize = clamp(Math.floor((view.monitor.height / view.scale - 285) / 46), 4, 10);
    let query = '';
    let mode = 'all';
    let page = 0;
    let selected = 0;
    let rows = [];
    let list = [];
    let matched = [];
    const fileJob = new FileSearch(view, () => {
        if (shell.dragging)
            return;
        refresh();
    });
    const prev = tool(t('previous'), 'go-previous-symbolic', () => movePage(-1));
    const next = tool(t('next'), 'go-next-symbolic', () => movePage(1));
    const footer = add(box(false, 'lk-line'), caption, prev, next);
    const tabs = box(false, 'lk-tight');
    const switches = new Map();
    for (const [key, name] of [['all', 'all'], ['apps', 'launcher'], ['files', 'files']]) {
        const tab = button(t(name), label(t(name)), () => {
            mode = key;
            text.grab_key_focus();
            reload();
        }, 'lk-option');
        switches.set(key, tab);
        tabs.add_child(tab);
    }
    const header = titleRow(view, t('launcher'), [
        tool(t('groups'), 'view-grid-symbolic', () =>
            view.bar.open('groups', view.anchor, 656, workspaces)),
        tool(t('overview'), 'focus-windows-symbolic', () => {
            view.close();
            Main.overview.toggle();
        }),
        tool(t('settings'), 'emblem-system-symbolic', () => shell.preferences()),
    ]);
    add(body, header, entry, tabs, results, footer);

    function run(item, alternate = false) {
        if (item.path) {
            openPath(view, alternate ? item.folder : item.path);
        } else {
            view.close();
            activate(item.app, alternate);
        }
    }

    function select(index) {
        if (!rows.length)
            return;
        selected = (index + rows.length) % rows.length;
        rows.forEach((row, i) => {
            if (i === selected)
                row.add_style_class_name('lk-selected');
            else
                row.remove_style_class_name('lk-selected');
        });
    }

    function render(item, index) {
        const glyph = item.app ? appIcon(item.app, 23)
            : icon(item.directory ? 'folder-symbolic' : 'text-x-generic-symbolic', 21);
        const details = add(box(true, '', {x_expand: true}), label(item.name, '', true));
        if (item.folder) {
            const where = label(item.folder, 'lk-small', true);
            where.style = 'color: ' + view.theme.muted + ';';
            add(details, where);
        }
        const content = add(box(false, 'lk-line'), glyph, details);
        const launch = button(item.name, content, key => {
            if (!shell.dragging)
                run(item, key === 3);
        }, 'lk-option', MASK);
        launch.x_expand = true;
        launch.connect('notify::hover', () => {
            if (launch.hover)
                select(index);
        });
        const row = add(box(false, 'lk-tight'), launch);
        if (item.app) {
            const id = item.app.get_id();
            const pinned = shell.pins.includes(id);
            const toggle = tool(t(pinned ? 'unpin' : 'pin'), pinned ? 'starred-symbolic'
                : 'non-starred-symbolic', () => {
                shell.pin(id, pinned ? null : shell.pins.length);
                refresh();
                text.grab_key_focus();
            });
            if (pinned && shell.accent.bright !== view.theme.bright)
                toggle.style = 'color: ' + shell.accent.hex + ';';
            makeDragSource(launch, item.app, shell, 30);
            add(row, toggle);
        } else {
            add(row, tool(t('reveal'), 'folder-open-symbolic', () => run(item, true)));
        }
        results.add_child(row);
        return launch;
    }

    function movePage(n) {
        page = clamp(page + n, 0, Math.max(0, Math.ceil(list.length / pageSize) - 1));
        selected = 0;
        refresh();
        text.grab_key_focus();
    }

    function refresh() {
        if (view.dead)
            return;
        for (const [key, tab] of switches) {
            if (key === mode)
                tab.add_style_class_name('lk-selected');
            else
                tab.remove_style_class_name('lk-selected');
        }
        tabs.visible = fileSearch && query.length > 0;
        const files = fileJob.items;
        const split = Math.max(1, Math.floor(pageSize / 2));
        if (!query || mode === 'apps')
            list = matched;
        else if (mode === 'files')
            list = files;
        else
            list = [...matched.slice(0, split), ...files, ...matched.slice(split)];
        const pages = Math.ceil(list.length / pageSize);
        page = clamp(page, 0, Math.max(0, pages - 1));
        const start = page * pageSize;
        results.destroy_all_children();
        rows = list.slice(start, start + pageSize).map(render);
        select(Math.min(selected, Math.max(0, rows.length - 1)));
        prev.visible = next.visible = pages > 1;
        prev.reactive = page > 0;
        next.reactive = page < pages - 1;
        prev.opacity = prev.reactive ? 255 : 70;
        next.opacity = next.reactive ? 255 : 70;
        const status = mode !== 'apps' && fileJob.status ? t(fileJob.status) : '';
        caption.text = status || (pages > 1 ? (page + 1) + ' / ' + pages : !rows.length ? t('nothing') : '');
        footer.visible = pages > 1 || caption.text.length > 0;
        view.reflow();
    }

    function reload() {
        query = entry.get_text().trim();
        if (!query)
            mode = 'all';
        page = selected = 0;
        matched = rankApps(apps, query);
        fileJob.find(fileSearch && mode !== 'apps' ? query : '', mode === 'files' ? 36 : 8);
        refresh();
    }

    text.connect('text-changed', reload);
    text.connect('key-press-event', (_, event) => {
        switch (event.get_key_symbol()) {
        case Clutter.KEY_Up:
            if (selected === 0 && page > 0) {
                movePage(-1);
                select(rows.length - 1);
            } else {
                select(selected - 1);
            }
            break;
        case Clutter.KEY_Down:
            if (selected === rows.length - 1 && (page + 1) * pageSize < list.length)
                movePage(1);
            else
                select(selected + 1);
            break;
        case Clutter.KEY_Page_Up:
            movePage(-1);
            break;
        case Clutter.KEY_Page_Down:
            movePage(1);
            break;
        case Clutter.KEY_Return:
        case Clutter.KEY_KP_Enter: {
            const item = list[page * pageSize + selected];
            if (item)
                run(item, !!(event.get_state() & Clutter.ModifierType.CONTROL_MASK));
            break;
        }
        default:
            return Clutter.EVENT_PROPAGATE;
        }
        return Clutter.EVENT_STOP;
    });
    reload();
}
