# GNOME Shell frontend tests

## Pure logic

Run from `linux/gnome` with a recent Node.js release.

```sh
node --experimental-default-type=module --test tests/model.test.mjs
```

The test module imports only `model.js`. It covers sizing and overflow, color schemes, block order and overrides, translations, favorite insertion, workspace selection, search, player choice, calendar dates and popup positioning.

## Disposable GNOME Shell session

Use a **separate virtual desktop** with its own session bus, user profile, empty home and `GSETTINGS_BACKEND=memory`. Run the following only on an unpacked test copy. The `tests/` directory and the hook below must stay out of distributed packages.

1. Compile the extension schema and place the executable `lunokray-core` plus `lunokray.svg` alongside `extension.js`.
2. In the copy only, import `run` from `./tests/smoke.js` in `extension.js`. After `this._session.start(this)`, call the function with the extension instance. Keep the regular synchronous enable/disable lifecycle.
3. Before enabling the extension, open a single disposable GUI window with a title starting with `LK_DEMO`. Other windows must belong to separate applications. Ensure the fixture supports minimization and fullscreen.
4. Enable the extension in the isolated GNOME Shell. Look for `LK_SMOKE PASS` and check for additional GJS, Clutter or St warnings. Disable the extension and confirm its chrome and keybindings are gone.

```js
import {run} from './tests/smoke.js';

// At the end of enable(), in the test copy only
run(this).catch(error => console.error('LK_SMOKE FAILED ' + error.message + ' ' + error.stack));
```

Optional environment variables must be present in the test Shell process.

| Variable | Effect |
| --- | --- |
| `LK_SMOKE_QUERY` | Exact unique name of an existing local fixture file. The launcher waits for a matching result from the Rust helper. |
| `LK_SMOKE_PREFS=1` | Requests the separate preferences window after other checks have finished. Verify the preferences process log separately. |
| `LK_SMOKE_MPRIS=1` | Exports a temporary metadata-only session player. Exercises pause, play, next and previous over D-Bus. No audio or external media is used. |
| `LK_SMOKE_DELAY` | UI settling time in milliseconds, between 280 and 3000. Default 330. |
| `LK_SMOKE_SHOT` | Absolute path for a **new** private PNG. Requires exactly one fixture window. Without this option no screenshot is taken. |
| `LK_SMOKE_SHOT_VIEW` | Choose `panel`, `launcher`, `groups`, `calendar`, `player` or `preview`. Default `panel`. |

The fixture window is temporarily moved aside for the optional cropped screenshot and restored afterwards. Window actions are restricted to the named fixture. Workspace dispatch uses test recorders in place of real apps. Temporary pins, groups, shortcut and appearance checks require the in-memory settings backend. The test deliberately leaves the fixture open.
