import Clutter from 'gi://Clutter';
import GLib from 'gi://GLib';
import Pango from 'gi://Pango';
import St from 'gi://St';
import * as Main from 'resource:///org/gnome/shell/ui/main.js';
import {positionPopup} from './model.js';

// Keep timers and signals of long-lived Shell objects scoped to one owner.
export class Lifetime {
    constructor() {
        this.dead = false;
        this._cleanups = [];
        this._sources = new Map();
    }

    defer(fn) {
        this._cleanups.push(fn);
    }

    watch(object, signal, fn) {
        const id = object.connect(signal, fn);
        this.defer(() => object.disconnect(id));
    }

    cancel(key) {
        const id = this._sources.get(key);
        if (id) {
            GLib.Source.remove(id);
            this._sources.delete(key);
        }
    }

    after(key, ms, fn) {
        if (this.dead)
            return;
        this.cancel(key);
        const fire = () => {
            this._sources.delete(key);
            if (!this.dead)
                fn();
            return GLib.SOURCE_REMOVE;
        };
        const id = ms > 0
            ? GLib.timeout_add(GLib.PRIORITY_DEFAULT, ms, fire)
            : GLib.idle_add(GLib.PRIORITY_DEFAULT_IDLE, fire);
        this._sources.set(key, id);
    }

    destroy() {
        if (this.dead)
            return;
        this.dead = true;
        for (const id of this._sources.values())
            GLib.Source.remove(id);
        this._sources.clear();
        for (const fn of this._cleanups.reverse()) {
            try {
                fn();
            } catch (e) {
                console.warn('Lunokray cleanup: ' + e.message);
            }
        }
        this._cleanups = [];
    }
}

export function box(vertical = false, style = '', props = {}) {
    const actor = new St.BoxLayout({style_class: style, ...props});
    if (vertical) {
        if (typeof actor.set_orientation === 'function')
            actor.set_orientation(Clutter.Orientation.VERTICAL);
        else
            actor.vertical = true;
    }
    return actor;
}

export function add(parent, ...items) {
    for (const item of items)
        parent.add_child(item);
    return parent;
}

export function label(text, style = '', expand = false) {
    const actor = new St.Label({
        text,
        style_class: style,
        x_expand: expand,
        y_align: Clutter.ActorAlign.CENTER,
    });
    actor.clutter_text.ellipsize = Pango.EllipsizeMode.END;
    actor.clutter_text.single_line_mode = true;
    return actor;
}

export function icon(name, size = 17) {
    return new St.Icon({
        icon_name: name,
        icon_size: size,
        y_align: Clutter.ActorAlign.CENTER,
    });
}

export function appIcon(app, size) {
    return app?.create_icon_texture(size) ?? icon('application-x-executable-symbolic', size);
}

export function button(name, child, fn, style = 'lk-action', mask = St.ButtonMask.ONE) {
    const actor = new St.Button({
        accessible_name: name,
        style_class: style,
        can_focus: true,
        track_hover: true,
        button_mask: mask,
        child,
    });
    actor.connect('clicked', (_, mouseButton) => fn(mouseButton, actor));
    return actor;
}

export function tool(name, symbolic, fn, size = 17) {
    return button(name, icon(symbolic, size), fn);
}

export function action(text, symbolic, fn, active = false) {
    const row = add(box(false, 'lk-line', {x_expand: true}), icon(symbolic), label(text, '', true));
    if (active)
        row.add_child(icon('object-select-symbolic'));
    return button(text, row, fn, 'lk-option');
}

export function titleRow(surface, text, controls = []) {
    const bar = box(false, 'lk-line');
    add(bar, label(text, 'lk-title', true), ...controls,
        tool(surface.shell.t('close'), 'window-close-symbolic', () => surface.close(), 16));
    return bar;
}

export function enterAnimation(actor, enabled) {
    if (!enabled)
        return;
    actor.opacity = 0;
    actor.translation_y = 8;
    actor.ease({opacity: 255, translation_y: 0, duration: 155, mode: Clutter.AnimationMode.EASE_OUT_CUBIC});
}

export function scrollStep(event) {
    switch (event.get_scroll_direction()) {
    case Clutter.ScrollDirection.UP:
    case Clutter.ScrollDirection.LEFT:
        return -1;
    case Clutter.ScrollDirection.DOWN:
    case Clutter.ScrollDirection.RIGHT:
        return 1;
    default: {
        const [dx, dy] = event.get_scroll_delta();
        return Math.sign(dy || dx);
    }
    }
}

export function surfaceStyle(theme, opacity, height) {
    return 'background-color: ' + theme.fill(opacity) + '; color: ' + theme.ink +
        '; border-radius: ' + Math.round(height / 2) + 'px;';
}

// Popovers never share the strut actor. Changing content or opening a menu
// cannot change the work area or move the dock by a frame.
export class Surface extends Lifetime {
    constructor(bar, id, anchor, width, preview) {
        super();
        this.bar = bar;
        this.shell = bar.shell;
        this.id = id;
        this.anchor = anchor;
        this.preview = preview;
        this.scale = bar.scale;
        this.monitor = bar.monitor;
        this.width = Math.min(width * this.scale, this.monitor.width - 24 * this.scale);
        const {theme, opacity} = bar.styleFor(anchor);
        this.theme = theme;
        this.opacity = opacity;
        this.actor = box(true, 'lk-popup ' + (theme.bright ? 'lk-light' : 'lk-dark'), {
            reactive: true, track_hover: true, can_focus: true, width: this.width,
            style: surfaceStyle(theme, opacity, 38),
        });
        this.body = box(true, 'lk-body');
        this.scroll = new St.ScrollView({
            hscrollbar_policy: St.PolicyType.NEVER,
            vscrollbar_policy: St.PolicyType.AUTOMATIC,
            overlay_scrollbars: true,
        });
        if (typeof this.scroll.set_child === 'function')
            this.scroll.set_child(this.body);
        else
            this.scroll.add_actor(this.body);
        this.actor.add_child(this.scroll);
        Main.layoutManager.addChrome(this.actor, {trackFullscreen: true});
        // Shell automatically untracks destroyed chrome. Keep the actor
        // attached throughout destruction so themed children still have a stage.
        this.defer(() => this.actor.destroy());
        this.watch(anchor, 'destroy', () => this.close());
        if (preview) {
            this.actor.connect('notify::hover', () => this.updateHover());
        } else {
            this.actor.connect('captured-event', (_, event) => this._captured(event));
        }
    }

    _captured(event) {
        const type = event.type();
        if (type === Clutter.EventType.KEY_PRESS && event.get_key_symbol() === Clutter.KEY_Escape) {
            this.close();
            return Clutter.EVENT_STOP;
        }
        if (type === Clutter.EventType.BUTTON_PRESS || type === Clutter.EventType.TOUCH_BEGIN) {
            const source = global.stage.get_event_actor?.(event) ?? event.get_source?.();
            if (source && !this.actor.contains(source)) {
                this.close();
                return Clutter.EVENT_STOP;
            }
        }
        return Clutter.EVENT_PROPAGATE;
    }

    updateHover() {
        if (!this.preview || this.dead)
            return;
        if (this.actor.hover || this.anchor.hover)
            this.cancel('hide');
        else
            this.after('hide', 240, () => this.close());
    }

    show() {
        this.place();
        if (this.dead)
            return;
        if (!this.preview) {
            this._grab = Main.pushModal(this.actor);
            if (this._grab.get_seat_state && Clutter.GrabState &&
                (this._grab.get_seat_state() & Clutter.GrabState.KEYBOARD) === 0) {
                this.close();
                return;
            }
            this.focus?.grab_key_focus();
        }
        enterAnimation(this.actor, this.shell.opts.animate);
    }

    place() {
        if (this.dead)
            return;
        if (!this.bar.owns(this.anchor)) {
            this.close();
            return;
        }
        const s = this.scale;
        const bottom = this.monitor.y + this.monitor.height - this.bar.depth;
        const limit = Math.max(100 * s, bottom - this.monitor.y - 54 * s);
        const natural = this.body.get_preferred_height(this.width - 28 * s)[1];
        this.scroll.height = Math.min(limit - 24 * s, natural);
        const height = this.actor.get_preferred_height(this.width)[1];
        const anchorX = this.anchor.get_transformed_position()[0] + this.anchor.width / 2;
        const [x, y] = positionPopup(this.monitor, anchorX, bottom, this.width, height, 6 * s);
        this.actor.set_position(x, y);
    }

    reflow() {
        this.after('place', 0, () => this.place());
    }

    close() {
        if (this.shell.popup === this)
            this.shell.popup = null;
        if (this._grab) {
            Main.popModal(this._grab);
            this._grab = null;
        }
        this.destroy();
    }
}
