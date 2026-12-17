# trayserve

A tiny tray icon for your project's local server, on Windows, macOS and Linux: its color tells you how the server is doing, hovering shows a short text, and a click opens it in the browser.

![The tray icon in its four states, responding, warning, failing and stopped, on a dark and a light taskbar](https://raw.githubusercontent.com/gvastethecreator/trayserve/main/docs/states.svg)

One small program (350 KB on Windows), no runtime, no background service. Each project gets its own icon.

## Add it to a project

```sh
npm install -D trayserve                     # or: bun add -d trayserve
npx trayserve init http://localhost:3000     # creates tray/tray.toml
npx trayserve                                # shows the icon
```

`init` looks for an icon your project already has (`favicon.ico`, `icon.png` and similar) and creates a neutral one if there is none. To choose it yourself: `npx trayserve init http://localhost:3000 path/to/icon.png`. If your `package.json` has a `dev` or `start` script, the menu also gets Start, Restart and Stop. It never overwrites a file. Commit the `tray/` folder.

To show the icon every time you work, chain it: `"dev": "trayserve && vite"`. Running it twice is fine.

To show it when you sign in, check **Show when Windows starts** in its menu (**Open at login** on macOS, **Show at login** on Linux), or run `npx trayserve --autostart on`. It is off by default. Turn it off before you delete or move the project.

### Projects without npm

Copy [`template/`](https://github.com/gvastethecreator/trayserve/tree/main/template) to your project as `tray/`, set your address in `tray.toml`, and run:

```powershell
powershell -ExecutionPolicy Bypass -File tray\get.ps1
```

It downloads the program once, checks its SHA256 and shows the icon. Add `-Autostart on` to show it when Windows starts. This script is for Windows only.

## Configuration

`tray/tray.toml` needs two lines:

```toml
url  = "http://localhost:3000/"
icon = "icon.ico"
```

`icon` is an `.ico` or a `.png`, best if square. Edits apply by themselves at the next check, without closing the icon. Everything else is optional:

| Key | Default | What it does |
|---|---|---|
| `health` | `url` | Address to check. It must answer 2xx within 1.5 seconds |
| `interval` | `30` | Seconds between checks, 5 to 3600 |
| `name` | project folder | Name in the tooltip and the menu |
| `id` | host and port of `url` | One icon per `id`. Set it if two projects use the same port; quit the icon after changing it |
| `start` | none | Command that starts the server, as a list: `["npm", "run", "dev"]`. Adds Start, Restart and Stop to the menu |
| `cwd` | project folder | Folder where `start` runs |
| `autostart` | `false` | With `true`, showing the icon also starts the server if it is not responding |

Only `http://localhost` and `http://127.0.0.1` are accepted. Paths are relative to `tray.toml` and cannot be network paths. The file is a small subset of TOML: one `key = value` per line.

`start` is code that runs on your PC, like a `package.json` script. **Showing the icon of someone else's project can run their code**: with `autostart = true` it runs `start` without asking. Read `tray.toml` first. `start` runs hidden, without a window. If your server opens the browser by itself, turn that off, or Stop may close that browser too.

## Say more than "responding"

Any 2xx answer is enough. If `health` also returns JSON, the icon uses these fields, all optional:

```json
{ "status": "warn", "text": "2 jobs waiting", "lines": ["Last backup: yesterday"] }
```

`status` is `ok`, `warn` or `fail`; any other value shows gray. The tooltip shows up to three lines. `text` and `lines` are cut at 60 characters each, and the whole tooltip at 127.

A server that stops answering turns red. One that has never answered is gray, unless you used Start and it failed or 60 seconds went by: then it is red. One that you stopped from the menu is gray.

## What Stop does, and what it doesn't

- **Stop only closes the server this icon started**, with the processes that server created. The icon remembers it, even if you close the icon and open it again.
- If something else is using the port, like a server you started in a terminal, it touches nothing and tells you which process it is. The same happens if your `start` command launches the server and then ends: the icon can no longer recognize it, so close that server yourself.
- **Start and Restart never open a second copy** while the first one is still running.
- If another process is using the port, the menu offers **Close node.exe (PID 1234)…**, with that process's name and number. It asks first, then closes that process and the processes it created.
- **Quit** closes the icon and leaves the server running.

## Good to know

- **Windows**, 64-bit, tested on Windows 11. **macOS** (Apple Silicon and Intel) and **Linux** (x64) are **experimental**: they are built and their tests run on GitHub, but nobody has tried the icon on a real Mac or Linux desktop yet. Reports are welcome.
- **macOS:** the icon is in the menu bar, without a Dock icon. Click opens the server; right click or Control-click opens the menu. Notifications come from `osascript`, so macOS shows them as Script Editor's.
- **Linux:** the icon uses StatusNotifierItem, which KDE and most panels show. **GNOME needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/)**, shows no tooltip, and opens the menu with a left click. Messages need `notify-send`. Closing another process asks in a submenu instead of a dialog.
- **No SVG icons.** trayserve reads `.ico` and `.png` only.
- **Windows 11 hides new icons** behind the `^` arrow. Drag it next to the clock. Windows may hide it again after you update trayserve.
- **The program is not signed.** On macOS it is signed ad hoc only. If you download the `.exe` with a browser, Windows SmartScreen may warn you. An antivirus may flag it by mistake.
- The program runs from one copy per version shared by all your projects, so it never blocks an `npm install`: `%LOCALAPPDATA%\trayserve\<version>` on Windows, `~/Library/Application Support/trayserve/<version>` on macOS, `~/.local/share/trayserve/<version>` on Linux.
- The menu, the tooltip and the messages are in English.

**Update:** update the package, quit the icon and run `npx trayserve` again. If it shows when you sign in, the icon moves that entry to the new version by itself.

**Remove:**

1. Uncheck the start-at-login check in the menu, or run `npx trayserve --autostart off`, before you delete the project.
2. Stop the server if the icon started it, and quit the icon.
3. Take `trayserve &&` out of your `package.json` scripts.
4. Uninstall the package and delete `tray/`.
5. Delete the shared folder (see above) only if no other project uses trayserve: all of them share it.

## Build from source

Needs [rustup](https://rustup.rs), which installs the right Rust version by itself, the Visual Studio C++ build tools, and Node.js 18 or later.

```powershell
cargo test
powershell -ExecutionPolicy Bypass -File scripts\build.ps1    # dist\trayserve.exe and the npm package
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1    # tries the real program; an icon appears for a few seconds
```

The macOS and Linux programs cannot be built on Windows: the [build workflow](https://github.com/gvastethecreator/trayserve/blob/main/.github/workflows/build.yml) builds and tests them on every push, and `build.ps1` downloads the ones of the current commit into the npm package. To build one on a Mac or a Linux machine: `cargo build --release`.

The Windows build is reproducible: with the same Rust and Visual C++ versions, the SHA256 matches the one in [`template/get.ps1`](https://github.com/gvastethecreator/trayserve/blob/main/template/get.ps1).

## License

[MIT](https://github.com/gvastethecreator/trayserve/blob/main/LICENSE). See also the [third-party notices](https://github.com/gvastethecreator/trayserve/blob/main/THIRD-PARTY-NOTICES.md).
