import Adw from 'gi://Adw';
import Gdk from 'gi://Gdk';
import Gio from 'gi://Gio';
import GLib from 'gi://GLib';
import Gtk from 'gi://Gtk';
import {ExtensionPreferences} from 'resource:///org/gnome/Shell/Extensions/js/extensions/prefs.js';
import {BLOCKS, blockOrder, blockStyles, palette, STYLES} from './model.js';
import {translator} from './strings.js';

function section(page, title) {
    const group = new Adw.PreferencesGroup({title});
    page.add(group);
    return group;
}

function control(group, title, child, subtitle = '') {
    const row = new Adw.ActionRow({title, subtitle});
    child.valign = Gtk.Align.CENTER;
    row.add_suffix(child);
    row.activatable_widget = child;
    group.add(row);
    return row;
}

function switchRow(group, settings, key, title, dependsOn = null) {
    const toggle = new Gtk.Switch();
    control(group, title, toggle);
    const {DEFAULT, GET, NO_SENSITIVITY} = Gio.SettingsBindFlags;
    settings.bind(key, toggle, 'active', dependsOn ? NO_SENSITIVITY : DEFAULT);
    if (dependsOn) {
        if (settings.is_writable(key))
            settings.bind(dependsOn, toggle, 'sensitive', GET | NO_SENSITIVITY);
        else
            toggle.sensitive = false;
    }
    return toggle;
}

function toRGBA(hex) {
    const rgba = new Gdk.RGBA();
    rgba.parse(palette(hex).hex);
    return rgba;
}

function colorString(rgba) {
    return '#' + [rgba.red, rgba.green, rgba.blue].map(c =>
        Math.round(c * 255).toString(16).padStart(2, '0')).join('');
}

function colors(group, settings, t) {
    const target = Gtk.DropDown.new_from_strings([t('panel'), ...BLOCKS.map(t)]);
    const presets = Gtk.DropDown.new_from_strings([t('custom'), ...STYLES.map(([name]) => t(name))]);
    const makePicker = key => new Gtk.ColorDialogButton({
        dialog: new Gtk.ColorDialog({with_alpha: false, title: t(key)}),
        rgba: toRGBA(settings.get_string(key)),
    });
    const background = makePicker('color');
    const accent = makePicker('accent');
    const opacity = Gtk.SpinButton.new_with_range(0, 100, 1);
    const inherit = new Gtk.Button({icon_name: 'edit-undo-symbolic', tooltip_text: t('inherit')});
    control(group, t('target'), target);
    control(group, t('style'), presets);
    control(group, t('color'), background);
    const accentRow = control(group, t('accent'), accent);
    control(group, t('opacity') + ' (%)', opacity);
    const inheritRow = control(group, t('inherit'), inherit);
    const overrides = () => settings.get_value('block-styles').recursiveUnpack();
    const write = values => settings.set_value('block-styles', new GLib.Variant('a{s(si)}', values));
    const key = () => BLOCKS[target.selected - 1];
    let updating = false;

    function sync() {
        updating = true;
        const block = key();
        const base = settings.get_string('color');
        const highlight = settings.get_string('accent');
        const alpha = settings.get_int('opacity');
        const current = block ? blockStyles(base, alpha, overrides())[block] : null;
        const color = current?.theme.hex ?? base;
        const selection = STYLES.findIndex(([, bg, fg]) => bg === color && (block || fg === highlight));
        if (presets.selected !== selection + 1)
            presets.selected = selection + 1;
        if (colorString(background.rgba) !== color)
            background.rgba = toRGBA(color);
        if (colorString(accent.rgba) !== highlight)
            accent.rgba = toRGBA(highlight);
        opacity.value = current?.opacity ?? alpha;
        inheritRow.visible = !!block;
        inherit.sensitive = !!current?.custom;
        accentRow.visible = !block;
        updating = false;
    }

    function apply(color, alpha, highlight) {
        const block = key();
        if (block) {
            const values = overrides();
            values[block] = [color, alpha];
            write(values);
        } else {
            if (settings.get_string('color') !== color)
                settings.set_string('color', color);
            if (settings.get_int('opacity') !== alpha)
                settings.set_int('opacity', alpha);
            if (highlight && settings.get_string('accent') !== highlight)
                settings.set_string('accent', highlight);
        }
        sync();
    }

    function manual() {
        if (!updating)
            apply(colorString(background.rgba), opacity.get_value_as_int(), colorString(accent.rgba));
    }
    target.connect('notify::selected', sync);
    presets.connect('notify::selected', () => {
        if (updating)
            return;
        const preset = STYLES[presets.selected - 1];
        if (preset)
            apply(preset[1], opacity.get_value_as_int(), preset[2]);
    });
    background.connect('notify::rgba', manual);
    accent.connect('notify::rgba', manual);
    opacity.connect('value-changed', manual);
    inherit.connect('clicked', () => {
        const values = overrides();
        delete values[key()];
        write(values);
        sync();
    });
    sync();
    return () => {
        for (const name of ['color', 'accent', 'opacity', 'block-styles'])
            settings.reset(name);
        target.selected = 0;
        sync();
    };
}

function arrange(page, settings, t) {
    const group = section(page, t('order'));
    const rows = [];
    let order = blockOrder(settings.get_strv('block-order'));
    const refresh = () => rows.forEach((row, i) => {
        row.title = (i + 1) + '. ' + t(order[i]);
    });
    const move = (from, to) => {
        if (to < 0 || to >= order.length)
            return;
        [order[from], order[to]] = [order[to], order[from]];
        settings.set_strv('block-order', order);
        refresh();
    };
    for (let i = 0; i < order.length; i++) {
        const row = new Adw.ActionRow();
        for (const [direction, offset] of [['left', -1], ['right', 1]]) {
            const next = i + offset;
            const arrow = new Gtk.Button({
                icon_name: offset < 0 ? 'go-previous-symbolic' : 'go-next-symbolic',
                tooltip_text: t(direction), valign: Gtk.Align.CENTER,
                sensitive: next >= 0 && next < order.length,
            });
            arrow.connect('clicked', () => move(i, next));
            row.add_suffix(arrow);
        }
        group.add(row);
        rows.push(row);
    }
    refresh();
    return () => {
        settings.reset('block-order');
        order = blockOrder(settings.get_strv('block-order'));
        refresh();
    };
}

function keyboard(group, settings, key, title, binding) {
    const toggle = new Gtk.Switch({active: settings.get_strv(key).length > 0});
    control(group, title, toggle, binding);
    toggle.connect('notify::active', () => {
        if (toggle.active)
            settings.reset(key);
        else
            settings.set_strv(key, []);
    });
}

export default class Preferences extends ExtensionPreferences {
    fillPreferencesWindow(window) {
        const settings = this.getSettings();
        const t = translator(settings);
        window.set_default_size(546, 660);
        const page = new Adw.PreferencesPage({title: 'Lunokray', icon_name: 'preferences-desktop-symbolic'});
        const appearance = section(page, t('look'));
        const resets = [colors(appearance, settings, t)];
        for (const [key, name, min, max] of [
            ['panel-height', 'size', 36, 84],
            ['icon-size', 'icons', 18, 64],
            ['gap', 'gap', 2, 24],
            ['margin', 'margin', 0, 112],
        ]) {
            const spin = Gtk.SpinButton.new_with_range(min, max, 1);
            spin.value = settings.get_int(key);
            spin.connect('value-changed', () => settings.set_int(key, spin.get_value_as_int()));
            control(appearance, t(name) + ' (px)', spin);
            resets.push(() => {
                settings.reset(key);
                spin.value = settings.get_int(key);
            });
        }
        const reset = new Gtk.Button({icon_name: 'edit-undo-symbolic', tooltip_text: t('reset')});
        reset.connect('clicked', () => resets.forEach(fn => fn()));
        control(appearance, t('reset'), reset);

        resets.push(arrange(page, settings, t));
        const behavior = section(page, t('behavior'));
        const keys = ['auto', 'en', 'ru', 'zh'];
        const language = Gtk.DropDown.new_from_strings([t('auto'), 'English', 'Русский', '简体中文']);
        language.selected = keys.indexOf(settings.get_string('language'));
        language.connect('notify::selected', () => {
            if (language.selected < keys.length)
                settings.set_string('language', keys[language.selected]);
        });
        control(behavior, t('language'), language);
        for (const [key, name] of [
            ['reserve-space', 'reserve'],
            ['all-monitors', 'displays'],
            ['show-player', 'media'],
            ['show-previews', 'previews'],
            ['animations', 'animations'],
            ['clock-24h', 'clock24'],
            ['show-seconds', 'seconds'],
        ])
            switchRow(behavior, settings, key, t(name));
        const restore = new Gtk.Button({icon_name: 'starred-symbolic', tooltip_text: t('restorePins')});
        restore.connect('clicked', () => settings.reset('pinned-apps'));
        control(behavior, t('restorePins'), restore);

        const search = section(page, t('search'));
        switchRow(search, settings, 'file-search', t('find'));
        switchRow(search, settings, 'home-only', t('onlyHome'), 'file-search');
        const shortcuts = section(page, t('keys'));
        keyboard(shortcuts, settings, 'lunokray-launcher', t('launcher'), 'Ctrl + Alt + Space');
        keyboard(shortcuts, settings, 'lunokray-preferences', t('settings'), 'Ctrl + Alt + ,');
        switchRow(shortcuts, settings, 'workspace-keys', t('groupKeys'));
        window.add(page);
    }
}
