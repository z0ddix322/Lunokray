// Only session players and the system's public status services are consulted.
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Shell from 'gi://Shell';
import * as Volume from 'resource:///org/gnome/shell/ui/status/volume.js';
import {clamp, preferredPlayer} from './model.js';
import {Lifetime} from './ui.js';

const DBUS = 'org.freedesktop.DBus';
const BUS_PATH = '/org/freedesktop/DBus';
const MPRIS = 'org.mpris.MediaPlayer2.';
const MPRIS_PATH = '/org/mpris/MediaPlayer2';
const UPOWER = 'org.freedesktop.UPower';

function connectProxy(type, bus, path, iface, cancel, receive) {
    Gio.DBusProxy.new_for_bus(type, Gio.DBusProxyFlags.DO_NOT_AUTO_START,
        null, bus, path, iface, cancel, (_, result) => {
            let proxy;
            try {
                proxy = Gio.DBusProxy.new_for_bus_finish(result);
            } catch {
                // Optional services are routinely absent on desktops.
                return;
            }
            if (!cancel.is_cancelled())
                receive(proxy);
        });
}

function property(proxy, key) {
    return proxy?.get_cached_property(key)?.deepUnpack();
}

function safeText(value) {
    return typeof value === 'string'
        ? value.replace(/[\x00-\x1f\x7f]+/g, ' ').trim().slice(0, 320)
        : '';
}

function track(proxy, name) {
    const status = property(proxy, 'PlaybackStatus');
    const metadata = property(proxy, 'Metadata') ?? {};
    const value = key => metadata[key]?.deepUnpack?.() ?? metadata[key];
    const artists = value('xesam:artist');
    const id = name.slice(MPRIS.length).split('.')[0];
    const system = Shell.AppSystem.get_default();
    const app = system.lookup_app(id + '.desktop') ??
        system.lookup_app('org.gnome.' + id + '.desktop');
    const title = safeText(value('xesam:title'));
    const art = safeText(value('mpris:artUrl'));
    // Avoid fetching tracking URLs or decoding arbitrary desktop files.
    let artwork = null;
    if (art.startsWith('file:///')) {
        const file = Gio.File.new_for_uri(art);
        const cache = Gio.File.new_for_path(GLib.get_user_cache_dir());
        if (file.has_prefix(cache))
            artwork = new Gio.FileIcon({file});
    }
    const artist = Array.isArray(artists) ? artists.map(safeText).join(', ') : '';
    const canControl = property(proxy, 'CanControl') !== false;
    return {
        name, app, artwork,
        title: title || app?.get_name() || id,
        subtitle: artist || app?.get_name() || id,
        playing: status === 'Playing',
        paused: status === 'Paused',
        next: canControl && !!property(proxy, 'CanGoNext'),
        previous: canControl && !!property(proxy, 'CanGoPrevious'),
        canToggle: canControl && !!property(proxy, status === 'Playing' ? 'CanPause' : 'CanPlay'),
    };
}

export class Players extends Lifetime {
    constructor(update) {
        super();
        this.update = update;
        this._entries = new Map();
        this._selected = '';
        this._cancel = new Gio.Cancellable();
        const bus = Gio.DBus.session;
        const listener = bus.signal_subscribe(DBUS, DBUS, 'NameOwnerChanged', BUS_PATH,
            null, Gio.DBusSignalFlags.NONE, (_bus, _name, _path, _iface, _signal, params) => {
                const [name, oldOwner, owner] = params.deepUnpack();
                if (this.dead || !name.startsWith(MPRIS))
                    return;
                if (oldOwner)
                    this._forget(name);
                if (owner)
                    this._discover(name);
            });
        this.defer(() => {
            bus.signal_unsubscribe(listener);
            this._cancel.cancel();
            for (const name of this._entries.keys())
                this._forget(name);
        });
        bus.call(DBUS, BUS_PATH, DBUS, 'ListNames', null, new GLib.VariantType('(as)'),
            Gio.DBusCallFlags.NONE, 3000, this._cancel, (connection, result) => {
                let names;
                try {
                    [names] = connection.call_finish(result).deepUnpack();
                } catch {
                    return;
                }
                if (!this.dead)
                    names.filter(name => name.startsWith(MPRIS)).forEach(name => this._discover(name));
            });
    }

    _forget(name) {
        const entry = this._entries.get(name);
        if (!entry)
            return;
        this._entries.delete(name);
        if (this._selected === name)
            this._selected = '';
        entry.life.destroy();
        this.after('update', 30, this.update);
    }

    _discover(name) {
        if (this._entries.has(name) || this._entries.size >= 48)
            return;
        const life = new Lifetime();
        const item = {life, player: null, proxy: null};
        this._entries.set(name, item);
        connectProxy(Gio.BusType.SESSION, name, MPRIS_PATH, MPRIS + 'Player',
            this._cancel, proxy => {
                if (life.dead)
                    return;
                if (!proxy.get_name_owner()) {
                    this._forget(name);
                    return;
                }
                item.proxy = proxy;
                const sync = () => {
                    // A periodic position change alone does not affect the bar.
                    const previous = item.player;
                    item.player = track(proxy, name);
                    if (!previous || previous.title !== item.player.title ||
                        previous.subtitle !== item.player.subtitle ||
                        previous.playing !== item.player.playing ||
                        previous.paused !== item.player.paused ||
                        previous.next !== item.player.next ||
                        previous.previous !== item.player.previous ||
                        previous.canToggle !== item.player.canToggle ||
                        previous.artwork?.file.get_uri() !== item.player.artwork?.file.get_uri())
                        this.after('update', 40, this.update);
                };
                life.watch(proxy, 'g-properties-changed', sync);
                sync();
            });
    }

    get list() {
        return [...this._entries.values()].map(item => item.player).filter(Boolean);
    }

    get current() {
        return preferredPlayer(this.list, this._selected);
    }

    get automatic() {
        return !this._selected;
    }

    select(name) {
        this._selected = name;
        this.update();
    }

    send(command) {
        const current = this.current;
        if (!current || (command === 'Next' && !current.next) ||
            (command === 'Previous' && !current.previous) ||
            (command === 'PlayPause' && !current.canToggle))
            return;
        const proxy = this._entries.get(current.name)?.proxy;
        proxy?.call(command, null, Gio.DBusCallFlags.NO_AUTO_START, 3000, this._cancel,
            (sender, result) => {
                try {
                    sender.call_finish(result);
                } catch {
                    if (!this.dead)
                        this.after('update', 40, this.update);
                }
            });
    }
}

export class Devices extends Lifetime {
    constructor(update, powerChanged) {
        super();
        this._update = () => this.after('update', 50, update);
        this._sinkLife = new Lifetime();
        this.control = Volume.getMixerControl();
        this.sink = null;
        this.network = Gio.NetworkMonitor.get_default();
        this.wifi = false;
        this.battery = null;
        this.watch(this.network, 'network-changed', this._update);
        this.watch(this.control, 'default-sink-changed', () => this._watchSink());
        this.watch(this.control, 'state-changed', () => this._watchSink());
        this.watch(this.control, 'stream-added', this._update);
        this.watch(this.control, 'stream-removed', this._update);
        this._watchSink();
        const cancel = new Gio.Cancellable();
        this.defer(() => {
            cancel.cancel();
            this._sinkLife.destroy();
        });
        connectProxy(Gio.BusType.SYSTEM, UPOWER, '/org/freedesktop/UPower/devices/DisplayDevice',
            UPOWER + '.Device', cancel, proxy => {
                const read = () => {
                    const present = property(proxy, 'Type') === 2 && property(proxy, 'IsPresent');
                    const level = Math.round(property(proxy, 'Percentage') ?? NaN);
                    const charging = property(proxy, 'State') === 1;
                    const was = this.battery !== null;
                    this.battery = present && level >= 0 && level <= 100 ? {level, charging} : null;
                    if (was !== (this.battery !== null))
                        powerChanged();
                    else
                        this._update();
                };
                this.watch(proxy, 'g-properties-changed', read);
                read();
            });
        const nm = 'org.freedesktop.NetworkManager';
        connectProxy(Gio.BusType.SYSTEM, nm, '/org/freedesktop/NetworkManager', nm, cancel, proxy => {
            const read = () => {
                this.wifi = property(proxy, 'PrimaryConnectionType') === '802-11-wireless';
                this._update();
            };
            this.watch(proxy, 'g-properties-changed', read);
            read();
        });
    }

    _watchSink() {
        this._sinkLife.destroy();
        this._sinkLife = new Lifetime();
        this.sink = this.control.get_default_sink();
        if (this.sink) {
            this._sinkLife.watch(this.sink, 'notify::volume', this._update);
            this._sinkLife.watch(this.sink, 'notify::is-muted', this._update);
        }
        this._update();
    }

    get level() {
        return Math.round(100 * (this.sink?.volume ?? 0) /
            Math.max(1, this.control.get_vol_max_norm()));
    }

    get speaker() {
        if (!this.sink || this.sink.is_muted || !this.level)
            return 'audio-volume-muted-symbolic';
        return this.level < 33 ? 'audio-volume-low-symbolic'
            : this.level < 67 ? 'audio-volume-medium-symbolic' : 'audio-volume-high-symbolic';
    }

    get connection() {
        if (!this.network.get_network_available())
            return 'network-offline-symbolic';
        return this.wifi ? 'network-wireless-signal-excellent-symbolic' : 'network-wired-symbolic';
    }

    get batteryIcon() {
        if (!this.battery)
            return 'battery-missing-symbolic';
        const {level, charging} = this.battery;
        const kind = level < 10 ? 'empty' : level < 20 ? 'caution' : level < 40 ? 'low'
            : level < 80 ? 'good' : 'full';
        return 'battery-' + kind + (charging ? '-charging' : '') + '-symbolic';
    }

    mute() {
        if (this.sink)
            this.sink.change_is_muted(!this.sink.is_muted);
    }

    step(delta) {
        if (!this.sink)
            return;
        const next = clamp(this.level + delta, 0, Math.max(100, this.level));
        const value = Math.round(next * this.control.get_vol_max_norm() / 100);
        if (this.sink.set_volume(value))
            this.sink.push_volume();
        if (this.sink.is_muted !== !next)
            this.sink.change_is_muted(!next);
    }

    output(sink) {
        const device = this.control.lookup_device_from_stream(sink);
        if (device)
            this.control.change_output(device);
        else
            this.control.set_default_sink(sink);
    }
}
