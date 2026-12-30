import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {activate, catalog, visibleWindows} from './apps.js';
import {clamp, GROUP_COUNT, GROUP_LIMIT, groupItems, groupSlots, rankApps} from './model.js';
import {add, appIcon, box, button, icon, label, titleRow, tool} from './ui.js';

export function readGroups(shell) {
    return groupSlots(shell.settings.get_value('workspaces').recursiveUnpack());
}

function saveGroup(shell, index, name, ids) {
    const values = readGroups(shell).map(slot => [slot.name, slot.ids]);
    values[index] = [name, [...ids]];
    const validated = groupSlots(values).map(slot => [slot.name, slot.ids]);
    return shell.settings.set_value('workspaces', new GLib.Variant('a(sas)', validated));
}

// An explicit launch uses the current permitted desktop catalog. Stagger app
// activations and cancel any pending queue on a new launch or extension disable.
export function launchGroup(shell, index) {
    const slot = readGroups(shell)[index];
    if (!slot?.ids.length || shell.dead)
        return;
    shell.lastGroup = index;
    shell.cancel('group-launch');
    const queue = [...slot.ids];
    let skipped = false;
    const next = () => {
        const id = queue.shift();
        const apps = shell.catalog ??= catalog(shell);
        const item = apps.find(record => record.app.get_id() === id);
        try {
            if (item)
                activate(item.app);
            else
                skipped = true;
        } catch {
            skipped = true;
        }
        if (queue.length)
            shell.after('group-launch', 220, next);
        else if (skipped)
            Main.notify('Lunokray', shell.t('groupError'));
    };
    next();
}

function enabled(widget, state) {
    widget.reactive = widget.can_focus = state;
    widget.opacity = state ? 255 : 85;
}

function highlight(widget, active) {
    if (active)
        widget.add_style_class_name('lk-selected');
    else
        widget.remove_style_class_name('lk-selected');
}

function field(theme, name, maxLength) {
    const entry = new St.Entry({
        style_class: 'lk-entry',
        style: 'color: ' + theme.ink + ';',
        hint_text: name,
        accessible_name: name,
        can_focus: true,
        x_expand: true,
    });
    entry.clutter_text.set_max_length(maxLength);
    return entry;
}

export function workspaces(view) {
    const {shell, body, scale} = view;
    const {t, settings} = shell;
    const apps = shell.catalog ??= catalog(shell);
    const wide = view.width / scale >= 585;
    const pageSize = clamp(Math.floor((view.monitor.height / scale - (wide ? 350 : 390)) / 43), 3, 6);
    let groups = readGroups(shell);
    const drafts = groups.map(group => ({
        name: group.name,
        ids: new Set(groupItems(apps, group.ids).map(item => item.app.get_id())),
        dirty: false,
    }));
    let index = shell.lastGroup ?? Math.max(0, groups.findIndex(g => g.ids.length));
    let mode = 'all';
    let page = 0;
    let clearing = false;
    let loading = false;
    const slotName = i => t('slot') + ' ' + (i + 1);
    const menu = box(true, 'lk-tight lk-card', {width: 174 * scale, y_align: Clutter.ActorAlign.START});
    const editor = box(true, 'lk-body', {x_expand: true});
    const name = field(view.theme, t('groupName'), 36);
    const search = field(view.theme, t('appHint'), 96);
    const focusSearch = () => {
        if (global.stage.get_key_focus() !== search.clutter_text)
            search.clutter_text.grab_key_focus();
    };
    const results = box(true, 'lk-tight');
    const count = label('', 'lk-small', true);
    const prev = tool(t('previous'), 'go-previous-symbolic', () => move(-1));
    const next = tool(t('next'), 'go-next-symbolic', () => move(1));
    const remove = tool(t('groupClear'), 'user-trash-symbolic', () => {
        if (!clearing) {
            clearing = true;
            saveText.text = t('groupConfirm');
            save.accessible_name = t('groupConfirm');
            enabled(save, true);
            return;
        }
        resetAction();
    });
    const saveText = label(t('save'), 'lk-bold');
    const save = button(t('save'), saveText, () => {
        const draft = drafts[index];
        if (!clearing && !draft.ids.size)
            return;
        if (!saveGroup(shell, index, clearing ? '' : draft.name, clearing ? [] : draft.ids)) {
            Main.notify('Lunokray', t('groupSaveError'));
            return;
        }
        groups = readGroups(shell);
        drafts[index] = {name: groups[index].name, ids: new Set(groups[index].ids), dirty: false};
        select(index);
        saveText.text = t('saved');
        view.after('saved', 1300, resetAction);
    }, 'lk-option');
    save.style = 'background-color: ' + shell.accent.hex + '; color: ' + shell.accent.ink + ';';
    const launch = button(t('launch'), add(box(false, 'lk-tight'), icon('media-playback-start-symbolic', 15),
        label(t('launch'), 'lk-bold')), () => {
        if (drafts[index].dirty || !groups[index].ids.length)
            return;
        view.close();
        launchGroup(shell, index);
    }, 'lk-option lk-selected');

    const knob = new St.Widget({width: 11 * scale, height: 11 * scale, y_align: Clutter.ActorAlign.CENTER});
    const track = new St.Bin({
        width: 28 * scale, height: 16 * scale, child: knob, y_align: Clutter.ActorAlign.CENTER,
    });
    const shortcut = add(box(false, 'lk-line'), label('Super + Alt + 1–9', 'lk-small'), track);
    const keys = button(t('groupKeys'), shortcut, () => {
        settings.set_boolean('workspace-keys', !settings.get_boolean('workspace-keys'));
    }, 'lk-option');
    const refreshKeys = () => {
        const active = settings.get_boolean('workspace-keys');
        track.style = 'padding: 2px; border-radius: 9px; background-color: ' +
            (active ? shell.accent.hex : 'rgba(147, 150, 178, 0.45)') + ';';
        knob.style = 'border-radius: 6px; background-color: ' +
            (active ? shell.accent.ink : view.theme.ink) + ';';
        knob.x_align = active ? Clutter.ActorAlign.END : Clutter.ActorAlign.START;
    };
    refreshKeys();
    view.watch(settings, 'changed::workspace-keys', refreshKeys);
    const settingsButton = tool(t('settings'), 'emblem-system-symbolic', () => shell.preferences());
    const header = titleRow(view, t('groups'), wide ? [keys, settingsButton] : [settingsButton]);
    const pages = add(box(false, 'lk-tight'), count, prev, next);
    const actions = add(box(false, 'lk-tight'), remove, save, new St.Widget({x_expand: true}), launch);
    const tabs = box(false, 'lk-tight');
    const modes = new Map();
    for (const kind of ['all', 'running', 'chosen']) {
        const tab = button(t(kind), label(t(kind)), () => {
            mode = kind;
            page = 0;
            refresh();
            focusSearch();
        }, 'lk-option');
        modes.set(kind, tab);
        add(tabs, tab);
    }
    const compact = label('', 'lk-bold', true);
    add(body, header);
    if (wide) {
        add(body, add(box(false, 'lk-line'), menu, editor));
    } else {
        const moveSlot = offset => select((index + offset + GROUP_COUNT) % GROUP_COUNT);
        add(body, add(box(false, 'lk-tight'),
            tool(t('previous'), 'go-previous-symbolic', () => moveSlot(-1)),
            compact,
            tool(t('next'), 'go-next-symbolic', () => moveSlot(1))), editor);
    }
    add(editor, name, search, tabs, results, pages, actions);
    view.focus = search.clutter_text;

    function resetAction() {
        view.cancel('saved');
        clearing = false;
        saveText.text = t('save');
        save.accessible_name = t('save');
        enabled(save, drafts[index].dirty && drafts[index].ids.size > 0);
        enabled(remove, groups[index].ids.length > 0);
        enabled(launch, !drafts[index].dirty && groups[index].ids.length > 0);
    }

    function updateSidebar() {
        if (!wide) {
            compact.text = slotName(index) + ' / ' + GROUP_COUNT;
            return;
        }
        menu.destroy_all_children();
        drafts.forEach((draft, i) => {
            const title = draft.name.trim() || slotName(i);
            const number = label(String(i + 1), 'lk-date');
            number.width = 24 * scale;
            if (index === i)
                number.style = 'background-color: ' + shell.accent.hex + '; color: ' + shell.accent.ink + ';';
            const row = add(box(false, 'lk-line', {x_expand: true}), number, label(title, '', true));
            if (draft.dirty)
                add(row, icon('document-save-symbolic', 13));
            else if (groups[i].ids.length)
                add(row, label(String(groups[i].ids.length), 'lk-small'));
            const trigger = button(title, row, () => select(i), 'lk-option');
            highlight(trigger, i === index);
            add(menu, trigger);
        });
    }

    function select(i) {
        shell.lastGroup = index = i;
        loading = true;
        if (name.get_text() !== drafts[i].name)
            name.set_text(drafts[i].name);
        if (search.get_text())
            search.set_text('');
        loading = false;
        page = 0;
        mode = 'all';
        updateSidebar();
        refresh();
    }

    function changed() {
        const draft = drafts[index];
        const group = groups[index];
        const ordered = [...draft.ids];
        draft.dirty = draft.name.trim() !== group.name || ordered.length !== group.ids.length ||
            group.ids.some((id, i) => ordered[i] !== id);
        resetAction();
        updateSidebar();
    }

    function move(step) {
        page += step;
        refresh();
        focusSearch();
    }

    function refresh() {
        resetAction();
        const {ids} = drafts[index];
        for (const [kind, tab] of modes)
            highlight(tab, kind === mode);
        const pool = mode === 'chosen' ? groupItems(apps, ids) : mode === 'running'
            ? apps.filter(item => visibleWindows(item.app).length) : apps;
        const matched = rankApps(pool, search.get_text());
        const pagesCount = Math.ceil(matched.length / pageSize);
        page = clamp(page, 0, Math.max(0, pagesCount - 1));
        prev.visible = next.visible = pagesCount > 1;
        enabled(prev, page > 0);
        enabled(next, page < pagesCount - 1);
        count.text = t('chosen') + '  ' + ids.size + ' / ' + GROUP_LIMIT +
            (pagesCount > 1 ? '      ' + (page + 1) + ' / ' + pagesCount : '');
        results.destroy_all_children();
        if (!matched.length)
            add(results, label(t('nothing'), 'lk-caption'));
        for (const item of matched.slice(page * pageSize, (page + 1) * pageSize)) {
            const id = item.app.get_id();
            const selected = ids.has(id);
            const row = add(box(false, 'lk-line', {x_expand: true}), appIcon(item.app, 22),
                label(item.name, '', true), icon(selected ? 'object-select-symbolic' : 'list-add-symbolic', 16));
            const choice = button(item.name, row, () => {
                if (selected)
                    ids.delete(id);
                else if (ids.size < GROUP_LIMIT)
                    ids.add(id);
                changed();
                refresh();
                focusSearch();
            }, 'lk-option');
            highlight(choice, selected);
            enabled(choice, selected || ids.size < GROUP_LIMIT);
            add(results, choice);
        }
        view.reflow();
    }

    name.clutter_text.connect('text-changed', () => {
        if (!loading) {
            drafts[index].name = name.get_text();
            changed();
        }
    });
    search.clutter_text.connect('text-changed', () => {
        if (!loading) {
            page = 0;
            refresh();
        }
    });
    select(index);
}
