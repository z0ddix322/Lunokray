// Temporary KWin 6 script. All calls are asynchronous and use the session bus.
(function () {
    "use strict";
    const bridge = "io.github.z0ddix322.Lunokray.KWinBridge";
    const path = "/io/github/z0ddix322/Lunokray/KWinBridge";
    const windows = new Map();
    const update = new QTimer();
    const watchdog = new QTimer();
    let owner = "";
    let stopped = false;
    let last = "";
    let sequence = 0;

    function stop(unload) {
        if (stopped) return;
        stopped = true;
        update.stop();
        watchdog.stop();
        windows.clear();
        owner = "";
        if (unload) {
            callDBus("org.kde.KWin", "/Scripting", "org.kde.kwin.Scripting",
                     "unloadScript", bridge);
        }
    }

    function queue() {
        if (!stopped && !update.active) update.start();
    }

    function register(w) {
        if (stopped || windows.has(w)) return;
        windows.set(w, ++sequence);
        for (const name of ["captionChanged", "windowClassChanged", "desktopFileNameChanged",
                            "minimizedChanged", "maximizedChanged", "fullScreenChanged",
                            "skipTaskbarChanged", "outputChanged", "activeChanged",
                            "minimizeableChanged", "maximizeableChanged"]) {
            const signal = w[name];
            if (signal && typeof signal.connect === "function") signal.connect(queue);
        }
    }

    function included(w) {
        return w && !w.deleted && !w.skipTaskbar && !w.popupWindow && !w.specialWindow
            && !w.dock && !w.desktopWindow && (w.normalWindow || w.dialog || w.utility);
    }

    function maximized(w) {
        if (w.maximizeMode !== undefined) return Number(w.maximizeMode) === 3;
        // Early Plasma 6 exposes the maximize area, but no current mode.
        const area = workspace.clientArea(KWin.MaximizeArea, w);
        const frame = w.frameGeometry;
        return !w.fullScreen && Math.abs(area.x - frame.x) < 1
            && Math.abs(area.y - frame.y) < 1 && Math.abs(area.width - frame.width) < 1
            && Math.abs(area.height - frame.height) < 1;
    }

    function publish() {
        if (stopped || !owner) return;
        const rows = [];
        for (const w of workspace.windowList()) {
            if (!included(w)) continue;
            register(w);
            const rect = (w.output && w.output.geometry) || w.frameGeometry;
            rows.push({
                id: windows.get(w),
                desktop: String(w.desktopFileName || "").split("/").pop(),
                resource: String(w.resourceClass || ""),
                instance: String(w.resourceName || ""),
                title: String(w.caption || "").slice(0, 512),
                active: !!w.active,
                minimized: !!w.minimized,
                maximized: maximized(w),
                fullscreen: !!w.fullScreen,
                canMinimize: !!w.minimizable,
                canMaximize: !!w.maximizable,
                x: Math.floor(rect.x + rect.width / 2),
                y: Math.floor(rect.y + rect.height / 2)
            });
        }
        const snapshot = JSON.stringify(rows);
        if (last !== snapshot) {
            last = snapshot;
            callDBus(owner, path, bridge, "Windows", snapshot);
        }
    }

    function activate(w) {
        if (w.minimized) w.minimized = false;
        workspace.activeWindow = w;
    }

    function act(command) {
        const w = workspace.windowList().find(win => windows.get(win) === command[0]);
        if (!included(w)) return;
        switch (command[1]) {
        case "toggle":
            if (w.active && !w.minimized && w.minimizable) w.minimized = true;
            else activate(w);
            break;
        case "activate":
            activate(w);
            break;
        case "minimize":
            if (w.minimizable) w.minimized = true;
            break;
        case "maximize":
            if (w.maximizable) {
                activate(w);
                if (w.maximizeMode === undefined) {
                    // Let KWin decide the correct toggle state for legacy clients.
                    if (workspace.activeWindow === w) workspace.slotWindowMaximize();
                } else {
                    const state = !maximized(w);
                    w.setMaximize(state, state);
                }
            }
            break;
        case "fullscreen":
            if (w.fullScreenable || w.fullScreen) {
                activate(w);
                w.fullScreen = !w.fullScreen;
            }
            break;
        case "close":
            if (w.closeable) w.closeWindow();
            break;
        }
        queue();
    }

    function listen() {
        // There is always at most one outstanding request. An idle reply
        // renews the request without inspecting the workspace.
        watchdog.start();
        callDBus(owner, path, bridge, "NextAction", function (message) {
            if (stopped) return;
            if (message === "stop") {
                stop(false);
                return;
            }
            if (message) {
                try {
                    act(JSON.parse(message));
                } catch (error) {
                    // A client may have gone away while the action was in flight.
                    queue();
                }
            }
            listen();
        });
    }

    update.singleShot = true;
    update.interval = 32;
    update.timeout.connect(publish);
    // Qt drops the reply callback if the bus peer disappears. Self-unload
    // after a single timeout in that case, even if the panel crashed.
    watchdog.singleShot = true;
    watchdog.interval = 35000;
    watchdog.timeout.connect(function () { stop(true); });
    watchdog.start();
    callDBus("org.freedesktop.DBus", "/org/freedesktop/DBus", "org.freedesktop.DBus",
             "GetNameOwner", bridge, function (uniqueName) {
        if (stopped || !uniqueName || uniqueName.charAt(0) !== ":") return;
        // Never forward titles or accept commands from a replacement owner.
        owner = uniqueName;
        workspace.windowAdded.connect(function (w) { register(w); queue(); });
        workspace.windowRemoved.connect(function (w) { windows.delete(w); queue(); });
        workspace.windowActivated.connect(queue);
        if (workspace.screensChanged) workspace.screensChanged.connect(queue);
        for (const w of workspace.windowList()) register(w);
        publish();
        listen();
    });
})();
