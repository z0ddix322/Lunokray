import Clutter from 'gi://Clutter';
import Shell from 'gi://Shell';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {monthGrid} from './model.js';
import {action, add, appIcon, box, button, icon, label, scrollStep, titleRow, tool} from './ui.js';

const PRIMARY_SECONDARY = St.ButtonMask.ONE | St.ButtonMask.THREE;

function muted(theme, text) {
    const item = label(text, 'lk-small', true);
    item.style = 'color: ' + theme.muted + ';';
    return item;
}

function cover(player, size) {
    if (player?.artwork)
        return new St.Icon({gicon: player.artwork, icon_size: size, fallback_icon_name: 'audio-x-generic-symbolic'});
    if (player?.app)
        return appIcon(player.app, size);
    return icon('audio-x-generic-symbolic', size);
}

function showSystemMenu(key, shell) {
    const menu = Main.panel.statusArea[key]?.menu;
    if (menu)
        menu.open();
    else
        Main.notify('Lunokray', shell.t('serviceFailure'));
}

function playerMenu(view) {
    const {shell, body} = view;
    const {players, t} = shell;
    const card = box(true, 'lk-body');
    add(body, titleRow(view, t('media')), card);
    view.refresh = () => {
        card.destroy_all_children();
        const player = players.current;
        if (!player) {
            add(card, action(t('noMedia'), 'audio-x-generic-symbolic', () => {
                view.close();
                Main.overview.showApps();
            }));
        } else {
            const text = add(box(true, 'lk-tight', {x_expand: true, y_align: Clutter.ActorAlign.CENTER}),
                label(player.title, 'lk-bold', true), muted(view.theme, player.subtitle));
            const transport = box(false, 'lk-line', {x_align: Clutter.ActorAlign.CENTER});
            for (const [command, key, symbol, enabled] of [
                ['Previous', 'previous', 'skip-backward', player.previous],
                ['PlayPause', player.playing ? 'pause' : 'play',
                    player.playing ? 'playback-pause' : 'playback-start', player.canToggle],
                ['Next', 'next', 'skip-forward', player.next],
            ]) {
                const control = tool(t(key), 'media-' + symbol + '-symbolic', () => players.send(command), 21);
                if (!enabled) {
                    control.reactive = false;
                    control.can_focus = false;
                    control.opacity = 88;
                }
                if (command === 'PlayPause') {
                    const {accent} = shell;
                    control.style = 'color: ' + accent.ink + '; background-color: ' + accent.hex +
                        '; height: 44px; width: 44px;';
                }
                transport.add_child(control);
            }
            add(card, add(box(false, 'lk-line lk-card'), cover(player, 54), text), transport);
            if (players.list.length > 1 || !players.automatic) {
                add(card, action(t('autoPlayer'), 'media-playlist-consecutive-symbolic',
                    () => players.select(''), players.automatic));
                for (const source of players.list) {
                    add(card, action(source.title, source.playing ? 'media-playback-start-symbolic'
                        : 'audio-x-generic-symbolic', () => players.select(source.name),
                    !players.automatic && player.name === source.name));
                }
            }
        }
        view.reflow();
    };
    view.refresh();
}

export function mediaCapsule(bar) {
    const {shell, caps, scale: s} = bar;
    const {players, t} = shell;
    const row = bar.island('media');
    const {theme} = shell.skins.media;
    const compact = caps.media < 140;
    const contents = box(false, 'lk-line', {y_align: Clutter.ActorAlign.CENTER, x_expand: true});
    const widget = button(t('media'), contents, (key, source) => {
        if (key === 3)
            shell.preferences();
        else
            bar.open('player', source, 342, playerMenu);
    }, 'lk-tile', PRIMARY_SECONDARY);
    widget.width = (caps.media - 12) * s;
    const coverBin = new St.Bin({y_align: Clutter.ActorAlign.CENTER});
    let song, artist, state;
    add(contents, coverBin);
    if (!compact) {
        const text = box(true, '', {x_expand: true, y_align: Clutter.ActorAlign.CENTER});
        song = label(t('music'), 'lk-bold', true);
        state = icon('media-playback-start-symbolic', 15);
        state.style = 'color: ' + (theme.bright === shell.accent.bright
            ? theme.ink : shell.accent.hex) + ';';
        contents.style = 'padding: 0 7px;';
        text.add_child(song);
        if (caps.height >= 44) {
            artist = muted(theme, '');
            text.add_child(artist);
        }
        add(contents, text, state);
    } else {
        contents.x_align = Clutter.ActorAlign.CENTER;
    }
    add(row, widget);
    widget.connect('scroll-event', (_, event) => {
        const step = scrollStep(event);
        if (step)
            players.send(step < 0 ? 'Previous' : 'Next');
        return Clutter.EVENT_STOP;
    });
    bar.updateMedia = () => {
        const player = players.current;
        const old = coverBin.get_child();
        if (old)
            old.destroy();
        coverBin.set_child(cover(player, compact ? 19 : Math.min(caps.height - 14, 33)));
        widget.accessible_name = player?.title || t('media');
        if (compact)
            return;
        song.text = player?.title ?? t('music');
        if (artist)
            artist.text = player?.subtitle ?? t('noMedia');
        state.icon_name = player?.playing ? 'media-playback-pause-symbolic' : 'media-playback-start-symbolic';
    };
    bar.updateMedia();
    return row;
}

function outputMenu(view) {
    const {shell, body} = view;
    const {t, devices} = shell;
    const percent = label('', 'lk-title', true);
    const mute = tool(t('mute'), devices.speaker, () => devices.mute());
    const controls = add(box(false, 'lk-line lk-card'), mute,
        tool(t('quieter'), 'list-remove-symbolic', () => devices.step(-5)), percent,
        tool(t('louder'), 'list-add-symbolic', () => devices.step(5)));
    const choices = box(true, 'lk-tight');
    add(body, titleRow(view, t('sound')), controls, choices,
        action(t('soundSettings'), 'audio-speakers-symbolic', () => {
            view.close();
            const system = Shell.AppSystem.get_default();
            const sound = system.lookup_app('gnome-sound-panel.desktop') ??
                system.lookup_app('org.gnome.Settings.desktop');
            if (sound)
                sound.activate();
            else
                showSystemMenu('quickSettings', shell);
        }),
        action(t('controls'), 'preferences-system-symbolic', () => {
            view.close();
            showSystemMenu('quickSettings', shell);
        }),
        action(t('settings'), 'emblem-system-symbolic', () => shell.preferences()));
    let deviceKey = null;
    view.refresh = () => {
        const current = devices.sink;
        percent.text = current ? devices.level + '%' : '—';
        mute.accessible_name = t(current?.is_muted ? 'unmute' : 'mute');
        mute.get_child().icon_name = devices.speaker;
        const outputs = devices.control.get_sinks() ?? [];
        const key = current?.get_id() + ',' + outputs.map(s => s.get_id() + s.description).join(',');
        if (deviceKey === key)
            return;
        deviceKey = key;
        choices.destroy_all_children();
        for (const sink of outputs) {
            const name = sink.description || sink.name || t('sound');
            const selected = current?.get_id() === sink.get_id();
            add(choices, action(name, 'audio-card-symbolic', () => devices.output(sink), selected));
        }
        view.reflow();
    };
    view.refresh();
}

export function systemCapsule(bar) {
    const {shell, caps, scale: s} = bar;
    const {devices, t} = shell;
    const row = bar.island('system');
    const network = icon(devices.connection, 17);
    const audio = icon(devices.speaker, 17);
    const quick = button(t('controls'), network, key => {
        if (key === 3)
            shell.preferences();
        else
            showSystemMenu('quickSettings', shell);
    }, 'lk-tile', PRIMARY_SECONDARY);
    const sound = button(t('sound'), audio, (key, source) => {
        if (key === 2)
            devices.mute();
        else
            bar.open('sound', source, 338, outputMenu);
    }, 'lk-tile', PRIMARY_SECONDARY | St.ButtonMask.TWO);
    sound.connect('scroll-event', (_, event) => {
        const step = scrollStep(event);
        if (step)
            devices.step(-step * 5);
        return Clutter.EVENT_STOP;
    });
    quick.width = sound.width = caps.small * s;
    add(row, quick, sound);
    let power = null;
    let charge = null;
    if (devices.battery) {
        power = icon(devices.batteryIcon, 17);
        charge = label('', 'lk-small');
        const contents = add(box(false, 'lk-tight'), power, charge);
        const battery = button(t('battery'), contents,
            () => showSystemMenu('quickSettings', shell), 'lk-tile');
        battery.width = 2 * caps.small * s;
        add(row, battery);
    }
    bar.updateDevices = () => {
        network.icon_name = devices.connection;
        audio.icon_name = devices.speaker;
        sound.accessible_name = t('sound') + ' ' + devices.level + '%';
        if (power && devices.battery) {
            power.icon_name = devices.batteryIcon;
            charge.text = devices.battery.level + '%';
        }
    };
    bar.updateDevices();
    return row;
}

function calendar(view) {
    const {shell, body} = view;
    const {t, accent} = shell;
    const start = () => {
        const now = new Date();
        return new Date(now.getFullYear(), now.getMonth(), 1, 12);
    };
    let date = start();
    const header = label('', 'lk-title', true);
    const step = amount => {
        date.setMonth(date.getMonth() + amount);
        paint();
    };
    const grid = box(true, 'lk-tight');
    add(body, add(box(false, 'lk-tight'), header,
        tool(t('previous'), 'go-previous-symbolic', () => step(-1)),
        tool(t('next'), 'go-next-symbolic', () => step(1)),
        tool(t('close'), 'window-close-symbolic', () => view.close())), grid,
    action(t('today'), 'go-home-symbolic', () => {
        date = start();
        paint();
    }),
    action(t('notifications'), 'preferences-system-notifications-symbolic', () => {
        view.close();
        showSystemMenu('dateMenu', shell);
    }));
    const paint = () => {
        const now = new Date();
        const days = monthGrid(date.getFullYear(), date.getMonth(), t.code === 'en');
        const current = date.getMonth() === now.getMonth() && date.getFullYear() === now.getFullYear();
        header.text = date.toLocaleDateString(t.code, {month: 'long', year: 'numeric'});
        grid.destroy_all_children();
        const weekdays = t('weekdays').split(' ');
        for (let week = -1; week < 6; week++) {
            const line = box(false);
            for (let j = 0; j < 7; j++) {
                const day = week === -1 ? weekdays[j] : days[7 * week + j];
                const mark = current && day === now.getDate();
                const cell = new St.Bin({
                    child: label(String(day || ''), week === -1 ? 'lk-small' : ''),
                    style_class: 'lk-date',
                    width: Math.floor((view.width - 26 * view.scale) / 7),
                    style: mark ? 'background-color: ' + accent.hex + '; color: ' + accent.ink + ';'
                        : week === -1 ? 'color: ' + view.theme.muted + ';' : '',
                });
                add(line, cell);
            }
            add(grid, line);
        }
        view.reflow();
    };
    paint();
}

export function clockCapsule(bar) {
    const {shell, caps, scale: s} = bar;
    const {t} = shell;
    const clock = label('', 'lk-bold');
    const day = caps.date ? label('') : null;
    const line = add(box(false, 'lk-line'), clock);
    if (day) {
        day.style = 'color: ' + shell.skins.clock.theme.muted + ';';
        line.add_child(day);
    }
    const item = button(t('calendar'), line, (key, source) => {
        if (key === 3)
            shell.preferences();
        else
            bar.open('calendar', source, 344, calendar);
    }, 'lk-tile', PRIMARY_SECONDARY);
    item.width = (caps.clock - 12) * s;
    bar.updateTime = now => {
        clock.text = now.toLocaleTimeString(t.code, {
            hour: '2-digit', minute: '2-digit', hourCycle: shell.opts.clock24 ? 'h23' : 'h12',
            ...(shell.opts.seconds ? {second: '2-digit'} : {}),
        });
        if (day)
            day.text = now.toLocaleDateString(t.code, {weekday: 'short', day: 'numeric'});
    };
    bar.updateTime(new Date());
    return add(bar.island('clock'), item);
}
