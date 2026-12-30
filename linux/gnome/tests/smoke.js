// Load only in an isolated GNOME Shell test session. Not part of the extension.
import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {showApp, visibleWindows} from '../apps.js';
import {launchGroup, readGroups} from '../workspaces.js';

function wait(ms) {
    return new Promise(resolve => {
        GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, () => {
            resolve();
            return GLib.SOURCE_REMOVE;
        });
    });
}

function report(step, data = {}) {
    console.log('LK_SMOKE ' + step + ' ' + JSON.stringify(data));
}

function check(condition, message) {
    if (!condition)
        throw new Error(message);
}

function tree(actor) {
    if (!actor)
        return [];
    return [actor, ...actor.get_children().flatMap(tree)];
}

function findButton(root, name) {
    return tree(root).find(actor => actor instanceof St.Button && actor.accessible_name === name);
}

function click(root, name) {
    const target = findButton(root, name);
    check(target, 'Missing button ' + name);
    target.emit('clicked', 1);
}

function geometry(actor) {
    const [x, y] = actor.get_transformed_position();
    return {x: Math.round(x), y: Math.round(y), w: actor.width, h: actor.height};
}

// Optional, explicitly requested PNG for disposable test sessions only.
// Capture just the panel and open menu, never the entire desktop.
function screenshotOnce() {
    const path = GLib.getenv('LK_SMOKE_SHOT');
    const target = GLib.getenv('LK_SMOKE_SHOT_VIEW') || 'panel';
    let taken = false;
    return async (bar, stage, popup = null) => {
        if (taken || !path || target !== stage)
            return;
        // The launcher opens several times. Reserve this run's single capture
        // before any async operations so a later visit never reopens the file.
        taken = true;
        await capture(path, bar, stage, popup);
    };
}

async function capture(path, bar, stage, popup) {
    check(GLib.getenv('GSETTINGS_BACKEND') === 'memory', 'Screenshot requires isolated settings');
    check(path.startsWith('/') && path.endsWith('.png'), 'Expected an absolute PNG output path');
    const demo = bar.shell.appSystem.get_running().flatMap(visibleWindows)
        .filter(win => win.get_title()?.startsWith('LK_DEMO'));
    check(demo.length === 1, 'Expected one test window');
    const win = demo[0];
    const {monitor, scale} = bar;
    const dock = geometry(bar.row);
    const menu = popup ? geometry(popup.actor) : dock;
    const left = Math.max(monitor.x, Math.min(dock.x, menu.x) - 24 * scale);
    const right = Math.min(monitor.x + monitor.width, Math.max(dock.x + dock.w, menu.x + menu.w) + 24 * scale);
    const top = Math.max(monitor.y, menu.y - 20 * scale);
    const width = Math.ceil(right - left);
    const height = monitor.y + monitor.height - top;
    const original = win.get_frame_rect();
    const area = i => Main.layoutManager.getWorkAreaForMonitor(i);
    const target = Main.layoutManager.monitors.find(other => other.index !== monitor.index);
    const free = target ? area(target.index) : area(monitor.index);
    const x = free.x + Math.max(0, free.width - original.width - 12);
    const y = free.y + 4;
    const move = !win.minimized && !win.is_fullscreen();
    try {
        if (move) {
            win.move_frame(false, x, y);
            await wait(360);
        }
        const stream = Gio.File.new_for_path(path).create(Gio.FileCreateFlags.PRIVATE, null);
        try {
            const screenshot = new Shell.Screenshot();
            await screenshot.screenshot_area(left, top, width, height, stream);
        } finally {
            stream.close(null);
        }
    } finally {
        if (move && win.get_workspace()) {
            win.move_frame(false, original.x, original.y);
            await wait(190);
        }
    }
    report('shot', {stage, width, height});
}

function hitTests(bar) {
    const {row, scale, shell} = bar;
    const rects = row.get_children().map(geometry);
    let controls = 0;
    for (const actor of tree(row)) {
        if (!(actor instanceof St.Button) || !actor.mapped)
            continue;
        const rect = geometry(actor);
        check(rect.w > 0 && rect.h > 0, 'Empty control');
        const target = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE,
            Math.round(rect.x + rect.w / 2), Math.round(rect.y + rect.h / 2));
        check(target && actor.contains(target), 'Control center blocked: ' + actor.accessible_name);
        controls++;
    }
    const gaps = [];
    for (let i = 1; i < rects.length; i++) {
        const a = rects[i - 1];
        const b = rects[i];
        const gap = b.x - a.x - a.w;
        gaps.push(gap);
        check(Math.abs(gap - shell.opts.gap * scale) <= 1, 'Capsule gap mismatch: ' + gap);
        const hit = global.stage.get_actor_at_pos(Clutter.PickMode.REACTIVE,
            Math.floor(b.x - gap / 2), Math.round(b.y + b.h / 2));
        check(!hit || !row.contains(hit), 'Transparent gap consumed a click');
    }
    const margin = bar.monitor.y + bar.monitor.height - rects[0].y - rects[0].h;
    check(Math.abs(margin - shell.opts.margin * scale) <= 1, 'Wrong bottom margin: ' + margin);
    report('hit-test', {controls, gaps, margin});
}

async function until(test, message) {
    for (let i = 0; i < 32; i++) {
        if (test()) {
            await wait(245);
            return;
        }
        await wait(100);
    }
    throw new Error(message);
}

// Optional, metadata-only MPRIS fixture. It never opens a media file or plays
// audio. Its name is unique and no commands are sent to unrelated players.
function testPlayer() {
    check(GLib.getenv('GSETTINGS_BACKEND') === 'memory', 'Test player requires a disposable session');
    const name = 'org.mpris.MediaPlayer2.LunokraySmoke';
    const path = '/org/mpris/MediaPlayer2';
    const bus = Gio.DBus.session;
    const root = Gio.DBusExportedObject.wrapJSObject(
        '<node><interface name="org.mpris.MediaPlayer2">' +
        '<property name="Identity" type="s" access="read"/>' +
        '<property name="DesktopEntry" type="s" access="read"/>' +
        '<property name="CanRaise" type="b" access="read"/>' +
        '</interface></node>', {Identity: 'Lunokray demo', DesktopEntry: '', CanRaise: false});
    const names = ['Night Drive', 'Northern Lights'];
    let playing = true;
    let index = 0;
    let impl;
    const player = {
        CanPlay: true, CanPause: true, CanControl: true, CanGoNext: true, CanGoPrevious: true,
        get PlaybackStatus() {
            return playing ? 'Playing' : 'Paused';
        },
        get Metadata() {
            return {
                'mpris:trackid': new GLib.Variant('o', '/org/lunokray/Test/' + index),
                'xesam:title': new GLib.Variant('s', names[index]),
                'xesam:artist': new GLib.Variant('as', ['Lunokray demo']),
            };
        },
        PlayPause() {
            playing = !playing;
            impl.emit_property_changed('PlaybackStatus', new GLib.Variant('s', this.PlaybackStatus));
        },
        Next() {
            index = 1;
            impl.emit_property_changed('Metadata', new GLib.Variant('a{sv}', this.Metadata));
        },
        Previous() {
            index = 0;
            impl.emit_property_changed('Metadata', new GLib.Variant('a{sv}', this.Metadata));
        },
    };
    impl = Gio.DBusExportedObject.wrapJSObject(
        '<node><interface name="org.mpris.MediaPlayer2.Player">' +
        '<method name="PlayPause"/><method name="Previous"/><method name="Next"/>' +
        '<property name="PlaybackStatus" type="s" access="read"/>' +
        '<property name="Metadata" type="a{sv}" access="read"/>' +
        ['CanPlay', 'CanPause', 'CanControl', 'CanGoNext', 'CanGoPrevious'].map(key =>
            '<property name="' + key + '" type="b" access="read"/>').join('') +
        '</interface></node>', player);
    root.export(bus, path);
    let owner = 0;
    let acquired = false;
    const close = () => {
        if (owner)
            Gio.bus_unown_name(owner);
        impl.unexport();
        root.unexport();
    };
    try {
        impl.export(bus, path);
        owner = Gio.bus_own_name_on_connection(bus, name, Gio.BusNameOwnerFlags.DO_NOT_QUEUE,
            () => { acquired = true; }, () => { acquired = false; });
    } catch (e) {
        close();
        throw e;
    }
    const current = shell => acquired && shell.players.current?.name === name;
    return {
        close,
        current,
        async checkControls(view) {
            const {shell, body} = view;
            const command = async (key, confirm) => {
                check(current(shell), 'Test player lost ownership');
                click(body, shell.t(key));
                await until(() => current(shell) && confirm(shell.players.current),
                    'MPRIS control failed: ' + key);
            };
            await command('pause', p => p.paused);
            await command('play', p => p.playing);
            await command('next', p => p.title === names[1]);
            await command('previous', p => p.title === names[0]);
            report('mpris-play-pause-next-previous');
        },
    };
}

// Limit mutating checks to the single, explicitly named window in a fixture app.
async function fixtureActions(shell, fixture) {
    const windows = visibleWindows(fixture);
    if (windows.length !== 1 || !windows[0].get_title()?.startsWith('LK_DEMO')) {
        report('skip-commands', {reason: 'fixture app has non-test or multiple windows'});
        return;
    }
    const win = windows[0];
    const target = () => shell.bars.find(b => b.monitor.index === win.get_monitor());
    const source = () => tree(target()?.row).find(actor =>
        actor instanceof St.Button && actor._delegate?.app === fixture);
    if (!source() || !win.can_minimize()) {
        report('skip-commands', {reason: 'button hidden or window does not support minimize'});
        return;
    }
    const initial = {minimized: win.minimized, fullscreen: win.is_fullscreen()};
    try {
        if (initial.fullscreen)
            win.unmake_fullscreen();
        if (win.minimized)
            win.unminimize();
        Main.activateWindow(win);
        await until(() => win.has_focus() && !win.minimized, 'Fixture did not get focus');
        source().emit('clicked', 1);
        await until(() => win.minimized, 'Press did not minimize the active test app');
        report('minimized');
        source().emit('clicked', 1);
        await until(() => !win.minimized && win.has_focus(), 'Press did not restore the test app');
        report('restored');
        win.make_fullscreen();
        await until(() => win.is_fullscreen() && !target().row.visible, 'Dock did not hide in fullscreen');
        report('fullscreen-hidden');
        win.unmake_fullscreen();
        await until(() => !win.is_fullscreen() && target().row.mapped, 'Dock did not return after fullscreen');
        report('fullscreen-restored');
    } finally {
        if (win.get_workspace()) {
            if (initial.fullscreen !== win.is_fullscreen())
                initial.fullscreen ? win.make_fullscreen() : win.unmake_fullscreen();
            if (initial.minimized !== win.minimized)
                initial.minimized ? win.minimize() : win.unminimize();
        }
    }
}

// Run the actual drop delegates against in-memory extension settings. These
// tests never write the global favorite-apps key or launch the chosen app.
async function pinDrop(shell, launcher) {
    if (GLib.getenv('GSETTINGS_BACKEND') !== 'memory')
        return;
    if (launcher.focus.get_text()) {
        launcher.focus.set_text('');
        await wait(95);
    }
    const source = tree(launcher.body).find(actor =>
        actor instanceof St.Button && actor._delegate?.getDragActor && actor._delegate?.app);
    if (!source)
        return;
    const before = shell.settings.get_user_value('pinned-apps');
    const original = shell.pins.join();
    const favorites = global.settings.get_strv('favorite-apps').join();
    const dock = launcher.bar.dock;
    const id = source._delegate.app.get_id();
    try {
        shell.dragStart(source);
        const accepted = dock._delegate.acceptDrop(source._delegate, null, dock.width - 1);
        shell.dragEnd();
        check(accepted, 'Launcher drop was not accepted');
        await until(() => !shell.popup && shell.pins.at(-1) === id,
            'Drop did not persist the last pinned app');
        check(global.settings.get_strv('favorite-apps').join() === favorites, 'GNOME favorites changed');
        report('launcher-drop');
    } finally {
        if (shell.dragging)
            shell.dragEnd();
        if (before)
            shell.settings.set_value('pinned-apps', before);
        else
            shell.settings.reset('pinned-apps');
        await until(() => shell.pins.join() === original, 'Could not restore test pins');
    }
}

async function groupEditor(view, delay, shot) {
    const {shell, body, bar} = view;
    const {t, settings} = shell;
    const entry = name => tree(body).find(actor =>
        actor instanceof St.Entry && actor.accessible_name === t(name));
    const name = entry('groupName');
    const search = entry('appHint');
    check(name && search, 'Workspace name or application picker missing');
    const apps = shell.catalog;
    report('workspace-catalog', {count: apps.length});
    if (GLib.getenv('GSETTINGS_BACKEND') !== 'memory' || !apps.length) {
        await shot(bar, 'groups', view);
        return;
    }
    const keys = ['workspaces', 'workspace-keys'];
    const values = keys.map(key => settings.get_user_value(key));
    try {
        const index = shell.lastGroup;
        name.clutter_text.grab_key_focus();
        await wait(65);
        name.set_text('Studio');
        await wait(65);
        search.clutter_text.grab_key_focus();
        await wait(65);
        const choices = apps.slice(0, 3);
        for (const app of choices) {
            search.set_text(app.name);
            await wait(65);
            click(body, app.name);
            await wait(65);
        }
        search.set_text('');
        await wait(65);
        click(body, t('save'));
        await wait(65);
        const slot = readGroups(shell)[index];
        check(slot.name === 'Studio', 'Name did not persist');
        check(slot.ids.join() === choices.map(a => a.app.get_id()).join(), 'App selection changed');
        check(findButton(body, t('launch')).reactive, 'Saved workspace not launchable');
        // Exercise dispatch with recorders in place of real desktop apps.
        const invoked = [];
        const recorders = choices.map(({app}) => {
            const id = app.get_id();
            return {app: {get_id: () => id, activate: () => invoked.push(id)}};
        });
        launchGroup({settings, catalog: recorders, cancel() {}, after(_key, _delay, fn) { fn(); }}, index);
        check(invoked.join() === slot.ids.join(), 'Workspace dispatch order changed');
        settings.set_boolean('workspace-keys', true);
        check(shell.groupKeys.has('lunokray-group-' + (index + 1)), 'No registered group shortcut');
        settings.set_boolean('workspace-keys', false);
        check(shell.groupKeys.size === 0, 'Group shortcut survived deactivation');
        click(body, t('chosen'));
        await wait(delay);
        await shot(bar, 'groups', view);
        click(body, t('groupClear'));
        await wait(65);
        check(readGroups(shell)[index].ids.length > 0, 'Cleared without confirmation');
        click(body, t('groupConfirm'));
        await wait(65);
        check(readGroups(shell)[index].ids.length === 0, 'Workspace not cleared');
        report('workspace-saved-cleared', {apps: slot.ids.length});
    } finally {
        keys.forEach((key, i) => values[i] ? settings.set_value(key, values[i]) : settings.reset(key));
    }
}

export async function run(ext) {
    const shot = screenshotOnce();
    const shell = ext._session;
    const bar = () => shell.bars[0];
    const delay = Math.min(3000, Math.max(280, Number(GLib.getenv('LK_SMOKE_DELAY') || 330)));
    await wait(820);
    check(shell?.bars.length > 0, 'No monitors');
    for (let tries = 0; tries < 25 && !bar().row.mapped; tries++)
        await wait(100);
    const modal = Main.modalCount;
    const panel = () => {
        const {row, monitor, depth, caps} = bar();
        const rect = geometry(row);
        const area = Main.layoutManager.getWorkAreaForMonitor(monitor.index);
        report('panel', {...rect, mapped: row.mapped, capsules: row.get_n_children(),
            count: shell.bars.length, scale: bar().scale,
            workBottom: area.y + area.height, screenBottom: monitor.y + monitor.height});
        check(row.mapped && rect.w > 0 && rect.w <= monitor.width && rect.h >= caps.height,
            'Invalid dock allocation');
        check(Math.abs(rect.y - (monitor.y + monitor.height - depth)) <= 1, 'Wrong dock baseline');
        check(Math.abs(rect.x + rect.w / 2 - (monitor.x + monitor.width / 2)) <= 1, 'Wrong center');
        if (shell.opts.reserve)
            check(area.y + area.height <= rect.y + 1, 'No work area reservation');
        return rect;
    };
    const start = panel();
    for (const current of shell.bars)
        hitTests(current);
    async function open(id, key) {
        const title = key === 'media' && shell.players.current ? shell.players.current.title : shell.t(key);
        const actor = key ? findButton(bar().row, title) : bar().launcher;
        check(actor, 'No trigger for ' + id);
        actor.emit('clicked', 1);
        await wait(delay);
        const pop = shell.popup;
        check(pop && pop.id === id, id + ' did not open');
        const rect = geometry(pop.actor);
        const {monitor} = bar();
        const dock = geometry(bar().row);
        report(id, {...rect, children: pop.body.get_n_children(), modal: Main.modalCount});
        check(pop.actor.mapped && pop.body.get_n_children() > 0, id + ' empty');
        check(rect.x >= monitor.x && rect.x + rect.w <= monitor.x + monitor.width + 2,
            id + ' horizontal overflow');
        check(rect.y >= monitor.y && rect.y + rect.h <= dock.y + 2, id + ' vertical overflow');
        check(start.x === dock.x && start.y === dock.y, id + ' moved the dock');
        if (id !== 'groups')
            await shot(bar(), id, pop);
        return pop;
    }
    const close = async () => {
        shell.popup?.close();
        await wait(95);
        check(shell.popup === null && Main.modalCount === modal, 'Modal leaked');
    };
    const player = GLib.getenv('LK_SMOKE_MPRIS') === '1' ? testPlayer() : null;
    try {
        if (player)
            await until(() => player.current(shell), 'No test player detected');
        await shot(bar(), 'panel');
        const launcher = await open('launcher');
        check(launcher.focus instanceof Clutter.Text, 'No entry');
        check(global.stage.get_key_focus() === launcher.focus, 'Entry did not get focus');
        const query = GLib.getenv('LK_SMOKE_QUERY');
        if (query) {
            launcher.focus.set_text(query);
            const found = () => tree(launcher.actor).some(n => n instanceof St.Label && n.text === query);
            for (let i = 0; i < 50 && !found(); i++)
                await wait(100);
            check(found(), 'Fixture not found by helper');
            report('file-result');
        }
        await pinDrop(shell, launcher);
        await close();
        if (bar().caps.groups) {
            const groups = await open('groups', 'groups');
            await groupEditor(groups, delay, shot);
        } else {
            const apps = await open('launcher');
            click(apps.body, shell.t('groups'));
            await wait(delay);
            check(shell.popup?.id === 'groups', 'Compact workspace picker did not open');
            await groupEditor(shell.popup, delay, shot);
        }
        await close();
        if (bar().caps.clock) {
            const calendar = await open('calendar', 'calendar');
            const headings = () => tree(calendar.body).filter(n => n instanceof St.Label)
                .map(item => item.text).join('');
            const month = headings();
            click(calendar.body, shell.t('next'));
            check(headings() !== month, 'Month navigation failed');
            click(calendar.body, shell.t('previous'));
            check(headings() === month, 'Calendar did not return');
            await close();
        }
        if (bar().caps.media) {
            const media = await open('player', 'media');
            report('players', {count: shell.players.list.length});
            await player?.checkControls(media);
            await close();
        }
        if (bar().caps.system) {
            const audio = tree(bar().row).find(actor => actor instanceof St.Button &&
                actor.accessible_name?.startsWith(shell.t('sound')));
            check(audio, 'No speaker button');
            audio.emit('clicked', 1);
            await wait(delay);
            const pop = shell.popup;
            check(pop?.id === 'sound' && pop.body.get_n_children() >= 4, 'Audio panel failed');
            report('sound', {...geometry(pop.actor), enabled: !!shell.devices.sink});
            await close();
        }
        const fixture = shell.appSystem.get_running().find(app =>
            visibleWindows(app).some(w => w.get_title()?.startsWith('LK_DEMO')));
        if (fixture) {
            const anchor = () => tree(bar().row).find(actor =>
                actor instanceof St.Button && actor._delegate?.app === fixture) ?? bar().launcher;
            bar().open('peek-smoke', anchor(), 394, v => showApp(v, fixture, false), true);
            await wait(delay);
            const peek = shell.popup;
            check(peek?.preview && peek.actor.mapped, 'Missing preview');
            const clones = tree(peek.actor).filter(a => a instanceof Clutter.Clone);
            report('preview', {...geometry(peek.actor), clones: clones.length});
            check(clones.length, 'No compositor thumbnail');
            await shot(bar(), 'preview', peek);
            await close();
            bar().open('app-smoke', anchor(), 394, v => showApp(v, fixture, true));
            await wait(delay);
            check(shell.popup?.body.get_n_children() >= visibleWindows(fixture).length, 'Missing app menu');
            report('app-menu');
            await close();
            await fixtureActions(shell, fixture);
        } else {
            report('skip-preview', {reason: 'no LK_DEMO window'});
        }

        // Settings are written only in a test process with an ephemeral backend.
        if (GLib.getenv('GSETTINGS_BACKEND') === 'memory') {
            const s = shell.settings;
            const keys = ['panel-height', 'language', 'opacity', 'color',
                'block-order', 'block-styles', 'clock-24h'];
            const values = keys.map(key => s.get_user_value(key));
            try {
                const oldAnchor = bar().launcher;
                const target = shell.opts.height === 54 ? 48 : 54;
                s.set_int('panel-height', target);
                s.set_string('language', 'zh');
                s.set_int('opacity', 77);
                s.set_string('color', '#20355b');
                s.set_boolean('clock-24h', false);
                s.set_strv('block-order', ['clock', 'media', 'apps', 'system']);
                s.set_value('block-styles', new GLib.Variant('a{s(si)}', {
                    apps: ['#f0f3ff', 63], clock: ['#381554', 71],
                }));
                await wait(delay);
                panel();
                hitTests(bar());
                check(shell.opts.height === target && shell.opts.opacity === 77 &&
                    shell.t.code === 'zh' && shell.theme.hex === '#20355b', 'Settings not applied');
                const order = bar().row.get_children().map(actor => actor._lkBlock);
                const expected = shell.order.filter(block => block === 'apps' || bar().caps[block]);
                check(order.join() === expected.join() && !shell.opts.clock24, 'Capsule order or clock format');
                check(bar().styleFor(bar().launcher).opacity === 63 &&
                    shell.skins.media.opacity === 77 && shell.skins.clock.opacity === 71,
                'Per-capsule overrides leaked');
                bar().launcher.emit('clicked', 1);
                await wait(delay);
                check(shell.popup?.theme.bright && shell.popup?.theme.hex === '#f0f3ff' &&
                    shell.popup?.opacity === 63, 'Popover lost its capsule style');
                await close();
                report('capsule-styles', {order});
                check(!bar().owns(oldAnchor), 'A retired button is still live');
                bar().open('stale', oldAnchor, 400, () => {
                    throw new Error('Retired button accepted by current panel');
                });
                check(shell.popup === null, 'Stale button opened a popup');
                report('appearance');
            } finally {
                keys.forEach((key, i) => values[i] ? s.set_value(key, values[i]) : s.reset(key));
                await wait(delay);
            }
        }
        // A separate application opens asynchronously. Do this last so its
        // map/focus events cannot hide the fixture or race popup measurements.
        if (GLib.getenv('LK_SMOKE_PREFS') === '1') {
            const appMenu = await open('launcher');
            click(appMenu.body, shell.t('settings'));
            await wait(delay);
            check(shell.popup === null, 'Shell modal was not released to preferences');
            report('prefs-requested');
        }
        check(Main.modalCount === modal, 'Unexpected grab after smoke');
        report('PASS');
    } finally {
        shell.popup?.close();
        player?.close();
    }
}
