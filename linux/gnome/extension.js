import Clutter from 'gi://Clutter';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Meta from 'gi://Meta';
import Shell from 'gi://Shell';
import St from 'gi://St';
import {Extension} from 'resource:///org/gnome/shell/extensions/extension.js';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import * as ParentalControls from 'resource:///org/gnome/shell/misc/parentalControlsManager.js';

import {appButton, collectApps, dropTarget, overflow, visibleWindows} from './apps.js';
import {clockCapsule, mediaCapsule, systemCapsule} from './islands.js';
import {launcher} from './launcher.js';
import {launchGroup, readGroups, workspaces} from './workspaces.js';
import {blockOrder, blockStyles, caps, dockPins, palette} from './model.js';
import {Devices, Players} from './services.js';
import {translator} from './strings.js';
import {add, box, button, icon, Lifetime, Surface, surfaceStyle} from './ui.js';

const KEY_FLAGS = Meta.KeyBindingFlags.IGNORE_AUTOREPEAT ?? Meta.KeyBindingFlags.NONE;

class Bar extends Lifetime {
    constructor(shell, monitor) {
        super();
        this.shell = shell;
        this.monitor = monitor;
        this.scale = shell.themeContext.scale_factor;
        this._buttons = new Map();
        this.depth = (shell.opts.height + shell.opts.margin + 4) * this.scale;
        this.row = box(false, '', {
            height: this.depth,
            style: 'padding-top: 4px; padding-bottom: ' + shell.opts.margin + 'px; spacing: ' +
                shell.opts.gap + 'px;',
        });
        Main.layoutManager.addChrome(this.row, {affectsStruts: shell.opts.reserve});
        // LayoutManager untracks on destroy. Detaching before destruction
        // leaves descendants without a stage during style invalidation.
        this.defer(() => this.row.destroy());
    }

    island(block) {
        const {opts, skins} = this.shell;
        const {theme, opacity} = skins[block];
        const actor = box(false, 'lk-island ' + (theme.bright ? 'lk-light' : 'lk-dark'), {
            reactive: true,
            height: opts.height * this.scale,
            y_align: Clutter.ActorAlign.CENTER,
            style: surfaceStyle(theme, opacity, opts.height),
        });
        actor._lkBlock = block;
        actor.connect('button-press-event', (_, event) => {
            if (event.get_button() === 3 && global.stage.get_event_actor(event) === actor) {
                this.shell.preferences();
                return Clutter.EVENT_STOP;
            }
            return Clutter.EVENT_PROPAGATE;
        });
        return actor;
    }

    owns(button) {
        // Check identity without invoking GI on a possibly disposed St.Button.
        return !this.dead && this._buttons.has(button);
    }

    styleFor(button) {
        return this.shell.skins[this._buttons.get(button)];
    }

    _trackButtons(parent, block = parent._lkBlock) {
        for (const actor of parent.get_children()) {
            if (actor instanceof St.Button) {
                this._buttons.set(actor, block);
                actor.connect('destroy', () => this._buttons.delete(actor));
            } else {
                this._trackButtons(actor, block);
            }
        }
    }

    draw(apps) {
        const {shell, scale: s, monitor, row} = this;
        if (shell.popup?.bar === this)
            shell.popup.close();
        this._buttons.clear();
        this.updateDevices = this.updateMedia = this.updateTime = null;
        row.destroy_all_children();
        const c = caps(Math.floor(monitor.width / s), apps.length, {
            ...shell.opts, battery: !!shell.devices.battery,
        });
        this.caps = c;
        const dock = this.island('apps');
        this.dock = dock;
        const mask = St.ButtonMask.ONE | St.ButtonMask.THREE;
        const control = (name, glyph, fn) => {
            const b = button(shell.t(name), glyph, (key, source) => {
                if (key === 3)
                    shell.preferences();
                else
                    fn(source);
            }, 'lk-tile', mask);
            b.width = c.tools * s;
            dock.add_child(b);
            return b;
        };
        const mark = shell.logo
            ? new St.Icon({gicon: shell.logo, icon_size: c.icon})
            : icon('view-app-grid-symbolic', c.icon);
        const open = source => this.open('launcher', source, 416, launcher);
        this.launcher = control('launcher', mark, open);
        if (c.search)
            control('search', icon('system-search-symbolic', 18), open);
        if (c.overview)
            control('overview', icon('focus-windows-symbolic', 18), () => Main.overview.toggle());
        if (c.groups)
            control('groups', icon('view-grid-symbolic', 18), source =>
                this.open('groups', source, 656, workspaces));
        if (c.slots && apps.length) {
            add(dock, new St.Widget({
                style_class: 'lk-separator',
                height: 20 * s, y_align: Clutter.ActorAlign.CENTER,
            }));
        }
        for (const app of apps.slice(0, c.visible))
            dock.add_child(appButton(this, app));
        if (c.slots && c.overflow) {
            const more = control('more', icon('view-more-symbolic'), source =>
                this.open('overflow', source, 352, view => overflow(view, apps.slice(c.visible))));
            more.width = c.step * s;
        }
        dropTarget(dock, shell);
        const blocks = {
            apps: dock,
            media: c.media && mediaCapsule(this),
            system: c.system && systemCapsule(this),
            clock: c.clock && clockCapsule(this),
        };
        for (const key of shell.order) {
            if (blocks[key]) {
                add(row, blocks[key]);
                this._trackButtons(blocks[key]);
            }
        }
        row.width = -1;
        const width = Math.min(row.get_preferred_width(this.depth)[1], monitor.width - 4 * s);
        row.set_size(width, this.depth);
        // Only the bottom edge touches the monitor, giving Mutter a bottom strut.
        row.set_position(monitor.x + Math.round((monitor.width - width) / 2),
            monitor.y + monitor.height - this.depth);
        this.visibility();
    }

    refreshFocus() {
        for (const actor of this._buttons.keys())
            actor._refreshFocus?.();
    }

    visibility() {
        const current = Main.layoutManager.monitors[this.monitor.index];
        this.row.visible = !!current && !current.inFullscreen && !Main.overview.visible;
    }

    open(id, anchor, width, build, preview = false) {
        const {shell} = this;
        if (!this.owns(anchor) || shell.dead || !this.row.visible)
            return;
        shell.cancel('hover');
        const same = shell.popup?.id === id && shell.popup.anchor === anchor;
        shell.popup?.close();
        if (same || !this.owns(anchor))
            return;
        const view = new Surface(this, id, anchor, width, preview);
        shell.popup = view;
        view.defer(() => shell.flush());
        try {
            build(view);
            view.show();
        } catch (e) {
            view.close();
            throw e;
        }
    }
}

class Session extends Lifetime {
    start(extension) {
        this.extension = extension;
        this.settings = extension.getSettings();
        this.themeContext = St.ThemeContext.get_for_stage(global.stage);
        this.appSystem = Shell.AppSystem.get_default();
        this.parental = ParentalControls.getDefault();
        this.bars = [];
        this.popup = null;
        this.dragging = false;
        this._dirty = false;
        this._layoutDirty = false;
        const logo = GLib.build_filenamev([extension.path, 'lunokray.svg']);
        if (GLib.file_test(logo, GLib.FileTest.IS_REGULAR))
            this.logo = new Gio.FileIcon({file: Gio.File.new_for_path(logo)});
        this.players = new Players(() => {
            this.bars.forEach(bar => bar.updateMedia?.());
            if (this.popup?.id === 'player')
                this.popup.refresh?.();
        });
        this.defer(() => this.players.destroy());
        this.devices = new Devices(() => {
            this.bars.forEach(bar => bar.updateDevices?.());
            if (this.popup?.id === 'sound')
                this.popup.refresh?.();
        }, () => this.schedule(true));
        this.defer(() => this.devices.destroy());
        this.defer(() => this._removeBars());
        this.groupKeys = new Set();
        this.defer(() => {
            this.groupKeys.forEach(name => Main.wm.removeKeybinding(name));
            this.groupKeys.clear();
        });
        this.watch(this.settings, 'changed', (_s, key) => {
            if (key === 'workspaces' || key === 'workspace-keys')
                this._syncGroupKeys();
            else if (!key.startsWith('lunokray-'))
                this.schedule(key !== 'pinned-apps');
        });
        this.watch(global.settings, 'changed::favorite-apps', () => this.schedule());
        this.watch(Main.layoutManager, 'monitors-changed', () => {
            this.popup?.close();
            this.schedule(true);
        });
        this.watch(this.themeContext, 'notify::scale-factor', () => this.schedule(true));
        this.watch(global.display, 'in-fullscreen-changed', () => this._visibility());
        this.watch(Main.overview, 'showing', () => this._visibility());
        this.watch(Main.overview, 'hidden', () => this._visibility());
        this.watch(global.display, 'notify::focus-window', () => {
            this.after('focus', 0, () => this.bars.forEach(bar => bar.refreshFocus()));
        });
        this.watch(global.workspace_manager, 'active-workspace-changed', () => this.schedule());
        this.watch(this.appSystem, 'app-state-changed', () => this.schedule());
        this.watch(Shell.WindowTracker.get_default(), 'tracked-windows-changed', () => this.schedule());
        const catalogChanged = () => {
            // An application cache refresh can arrive during login or while
            // editing an unsaved app group. Keep its anchor until closed.
            this.catalog = null;
            this.schedule();
        };
        this.watch(this.appSystem, 'installed-changed', catalogChanged);
        this.watch(this.parental, 'app-filter-changed', () => {
            this.popup?.close();
            catalogChanged();
        });
        this._rebuild();
        this._key('lunokray-launcher', () => {
            const monitor = global.display.get_current_monitor();
            const bar = this.bars.find(b => b.monitor.index === monitor) ?? this.bars[0];
            if (bar)
                bar.open('launcher', bar.launcher, 416, launcher);
        });
        this._key('lunokray-preferences', () => this.preferences());
        this._syncGroupKeys();
    }

    _syncGroupKeys() {
        const enabled = this.settings.get_boolean('workspace-keys');
        readGroups(this).forEach(({ids}, index) => {
            const name = 'lunokray-group-' + (index + 1);
            const needed = enabled && ids.length > 0;
            if (this.groupKeys.has(name) === needed)
                return;
            if (!needed) {
                Main.wm.removeKeybinding(name);
                this.groupKeys.delete(name);
                return;
            }
            const action = Main.wm.addKeybinding(name, this.settings, KEY_FLAGS,
                Shell.ActionMode.NORMAL, () => launchGroup(this, index));
            if (action !== Meta.KeyBindingAction.NONE)
                this.groupKeys.add(name);
        });
    }

    _key(name, callback) {
        const action = Main.wm.addKeybinding(name, this.settings, KEY_FLAGS,
            Shell.ActionMode.NORMAL, callback);
        if (action !== Meta.KeyBindingAction.NONE)
            this.defer(() => Main.wm.removeKeybinding(name));
    }

    get pins() {
        // With no local overrides we follow the user's Shell favorites. Editing
        // this dock writes only the extension's private settings.
        const value = this.settings.get_user_value('pinned-apps');
        return [...new Set(value ? value.deepUnpack() : global.settings.get_strv('favorite-apps'))];
    }

    pin(id, index) {
        this.settings.set_strv('pinned-apps', dockPins(this.pins, id, index));
    }

    preferences() {
        this.popup?.close();
        this.extension.openPreferences();
    }

    _visibility() {
        this.popup?.close();
        this.bars.forEach(bar => bar.visibility());
    }

    dragStart(actor) {
        this.dragging = true;
        this.cancel('hover');
        if (this.popup?.preview)
            this.popup.close();
        this.dragSource = actor;
    }

    dragMark(target) {
        if (target === this.dropOn)
            return;
        this.dropOn?.remove_style_pseudo_class('drop');
        this.dropOn = target;
        this.dropOn?.add_style_pseudo_class('drop');
    }

    dragEnd() {
        this.dragMark(null);
        this.dragSource = null;
        this.dragging = false;
        this.flush();
    }

    schedule(layout = false) {
        this._dirty = true;
        this._layoutDirty ||= layout;
        this.flush();
    }

    flush() {
        if (this.dead || !this._dirty || this.dragging)
            return;
        this.after('apps', 65, () => {
            if (this.dragging)
                return;
            if (this._layoutDirty) {
                this._rebuild();
                return;
            }
            // The popup owns its anchor until closed. Window rows also watch
            // unmanaged, so a disappearing source dismisses a preview directly.
            if (this.popup)
                return;
            this._dirty = false;
            const apps = collectApps(this);
            const key = this._keyForApps(apps);
            if (key === this._appsKey)
                return;
            this._appsKey = key;
            this.cancel('hover');
            this.popup?.close();
            this.dragMark(null);
            this.bars.forEach(bar => bar.draw(apps));
        });
    }

    _keyForApps(apps) {
        return JSON.stringify(apps.map(app => [app.get_id(), visibleWindows(app).length]));
    }

    _removeBars() {
        this.cancel('hover');
        this.dragMark(null);
        this.popup?.close();
        for (const bar of this.bars)
            bar.destroy();
        this.bars.length = 0;
    }

    _rebuild() {
        this._dirty = this._layoutDirty = false;
        this._removeBars();
        const settings = this.settings;
        this.t = translator(settings);
        this.theme = palette(settings.get_string('color'));
        this.accent = palette(settings.get_string('accent'), '#b397f9');
        this.order = blockOrder(settings.get_strv('block-order'));
        this.skins = blockStyles(this.theme.hex, settings.get_int('opacity'),
            settings.get_value('block-styles').recursiveUnpack());
        this.opts = {
            height: settings.get_int('panel-height'),
            icon: settings.get_int('icon-size'),
            margin: settings.get_int('margin'),
            gap: settings.get_int('gap'),
            opacity: settings.get_int('opacity'),
            reserve: settings.get_boolean('reserve-space'),
            player: settings.get_boolean('show-player'),
            animate: settings.get_boolean('animations'),
            previews: settings.get_boolean('show-previews'),
            seconds: settings.get_boolean('show-seconds'),
            clock24: settings.get_boolean('clock-24h'),
        };
        const layout = Main.layoutManager;
        const monitors = settings.get_boolean('all-monitors')
            ? layout.monitors : [layout.primaryMonitor].filter(Boolean);
        const apps = collectApps(this);
        this._appsKey = this._keyForApps(apps);
        for (const monitor of monitors) {
            const bar = new Bar(this, monitor);
            this.bars.push(bar);
            bar.draw(apps);
        }
        this._clock();
    }

    _clock() {
        const now = new Date();
        this.bars.forEach(bar => bar.updateTime?.(now));
        const interval = this.opts.seconds ? 1000 : 60000;
        this.after('clock', interval - now.getTime() % interval + 10, () => this._clock());
    }
}

export default class LunokrayExtension extends Extension {
    enable() {
        this._session = new Session();
        try {
            this._session.start(this);
        } catch (e) {
            this.disable();
            throw e;
        }
    }

    disable() {
        this._session?.destroy();
        this._session = null;
    }
}
