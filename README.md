# trayserve

A tray icon for your project's local server. Its color shows how the server is doing, hovering shows a short text, and a click opens the server in the browser. Windows is stable; macOS and Linux are experimental (see [Good to know](#good-to-know)).

![The tray icon in its four states, responding, warning, failing and stopped, on a dark and a light taskbar](https://raw.githubusercontent.com/gvastethecreator/trayserve/main/docs/states.svg)

trayserve is one small program (420 KiB on Windows) with no runtime and no background service. Each project you add it to gets its own icon, and one icon can watch several servers, such as a front end and an API.

## Add it to a project

```sh
npm install -D trayserve                     # or: bun add -d trayserve
npx trayserve init http://localhost:3000     # creates tray/tray.toml
npx trayserve                                # shows the icon
```

`init` uses an icon your project already has (`favicon.ico`, `icon.png` and similar), or creates a neutral one if there is none. To choose the icon yourself, run `npx trayserve init http://localhost:3000 path/to/icon.png`. If `package.json` has a `dev` or `start` script, `init` also writes a `start` command, so the menu gets Start, Restart and Stop. `init` never overwrites a file. Commit the `tray/` folder.

To show the icon every time you work, chain it: `"dev": "trayserve && vite"`. Running `trayserve` twice is fine. Where there is no tray (CI, a container, SSH, GNOME without the extension), `trayserve` fails and `&&` stops `dev`, so use this chain only on machines with a desktop.

Scripts and coding agents can check `tray/tray.toml` without showing an icon: `npx trayserve --check`. Exit code 0 means the file is fine, 1 means it is not (the reason is printed), and 2 means its icon is already running.

To show the icon when you sign in, check **Show when Windows starts** in its menu (**Open at login** on macOS, **Show at login** on Linux), or run `npx trayserve --autostart on`. It is off by default. Turn it off before you delete or move the project.

### With a coding agent

Tell your agent: `Add trayserve to this project. Follow https://trayserve.gvaste.dev/llms.txt`. That page says how to find the server's address, write and check `tray.toml`, and what to ask you before it changes your scripts or your login items.

### Projects without npm

On macOS and Linux with Node.js, run `npx -y trayserve init http://localhost:3000` and `npx -y trayserve` in the project. No package is added.

On Windows without Node.js, copy [`template/`](https://github.com/gvastethecreator/trayserve/tree/main/template) to your project as `tray/`, set your address in `tray.toml`, and run:

```powershell
powershell -ExecutionPolicy Bypass -File tray\get.ps1
```

The script downloads the program once, checks its SHA256 and shows the icon. Add `-Autostart on` to show the icon when Windows starts. The script works on Windows only.

## Configuration

`tray/tray.toml` needs two lines:

```toml
url = "http://localhost:3000/"
icon = "icon.ico"
```

`icon` is an `.ico` or a `.png`, best if square, up to 8 MB and 2048 px a side. Every other key is optional. Edits apply at the next check, without closing the icon.

| Key         | Default                | What it does                                                                                                                                                   |
| ----------- | ---------------------- | -------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `health`    | `url`                  | Address to check. It must answer 2xx within 1.5 seconds                                                                                                        |
| `interval`  | `30`                   | Seconds between checks, 5 to 3600                                                                                                                              |
| `name`      | project folder         | Name in the tooltip and the menu                                                                                                                               |
| `id`        | host and port of `url` | One icon per `id`. Set it if two projects use the same port; close the icon after changing it                                                                  |
| `notify`    | `true`                 | System notifications when a server starts, stops, restarts, stops answering, answers again or changes its `status`. `false` turns them off; errors always show |
| `start`     | none                   | Command that starts the server, as a list: `["npm", "run", "dev"]`. Adds Start, Restart and Stop to the menu                                                   |
| `cwd`       | project folder         | Folder where `start` runs                                                                                                                                      |
| `autostart` | `false`                | With `true`, showing the icon also starts the server if it is not responding                                                                                   |

Only `http://localhost` and `http://127.0.0.1` addresses are accepted. Paths are relative to `tray.toml` and cannot be network paths. The file is a small subset of TOML: one `key = value` per line.

`start` runs code on your PC, like a `package.json` script. **Showing the icon of someone else's project can run their code**: with `autostart = true`, the icon runs `start` without asking, so read `tray.toml` first. `start` runs hidden, without a window. If your server opens the browser by itself, turn that off, or Stop may close that browser too.

### Change a port

Stop the server, then choose **Change port** in its menu. Enter 1 to 65535 using digits only. Saving updates `url`, `health` and the port in `start` together in `tray.toml`. If a check fails, the file stays as it was. The usual development script keeps its own defaults. Browser storage stays at the old address.

The menu offers the change when the URL and health port match and the start command has one matching `--port NUMBER` or `--port=NUMBER`. It also works without a start command. A separate health port is valid and needs a manual edit. If a single `--port` differs from the URL, the menu and `--check` warn you. On Linux, the port dialog uses Zenity.

For a simple `vite`, `vite dev` or `vite serve` script, `init` passes the port and requests strict port handling. With npm the generated command includes `--` before the flags.

### Keep ports distinct across projects

Run `npx trayserve --projects` to see the list location and each project's current ports. Create the optional `projects.txt` there in UTF-8. Add one absolute path to a local configuration file per line, without quotes. Blank lines and lines starting with `#` are ignored.

| System | List location |
| --- | --- |
| Windows | `%LOCALAPPDATA%\trayserve\projects.txt` |
| macOS | `~/Library/Application Support/trayserve/projects.txt` |
| Linux | `$XDG_DATA_HOME/trayserve/projects.txt` (default `~/.local/share/trayserve/projects.txt`) |

List each project once, including new ones after `init`. Trayserve reads these files again before saving, so a stopped project keeps its port. The list stays on this machine. Update or remove a path if the project moves or goes away. An unreadable entry prevents saving.

Run `npx trayserve --projects 3000` to check a reservation. It exits with code 1 and names the project if the port is listed. This checks the files only. **Change port** also checks for active listeners and ports the OS cannot use.

### Several servers

One icon can watch a front end and an API. Keep the project's keys (`icon`, `name`, `id`, `interval`, `notify`) at the top, and give each server a `[name]` section with its own `url` and, optionally, `health`, `start`, `cwd` and `autostart`:

```toml
icon = "icon.ico"

[web]
url = "http://localhost:5173/"
start = ["npm", "run", "dev:web"]

[api]
url = "http://localhost:3000/"
health = "http://localhost:3000/health"
start = ["npm", "run", "dev:api"]
```

The dot shows the worst state of the servers, and the tooltip has one line for each. The menu has an entry that opens each server, Start all, Restart all and Stop all, and a submenu per server with its own Start, Restart and Stop. A click on the icon opens the first server.

Keys at the top such as `url` and `start` make one more server, named after the project. An icon shows up to 6 servers, each on its own port.

## Say more than "responding"

Any 2xx answer is enough. With another code, the tooltip says which one, such as `answers HTTP 404`. If `health` also returns JSON, the icon uses these fields, all optional:

```json
{ "status": "warn", "text": "2 jobs waiting", "lines": ["Last backup: yesterday"] }
```

`status` is `ok`, `warn` or `fail`; any other value shows gray. The tooltip shows up to three lines. `text` and `lines` are cut at 60 characters each, and the whole tooltip at 127.

The dot is red when a server stops answering. It is gray when the server has never answered, unless you used Start and it failed or 60 seconds went by: then it is red. A server you stopped from the menu is gray.

## What Start, Stop and Restart do

- The menu shows the program name and process ID (PID) for each listener on the health port. If the name is unavailable, the PID still identifies the process.
- **Stop closes the server, whoever started it** (the icon, a terminal or another program). It ends the server this icon started, then whatever else listens on the server's port, each with the processes it created. Stop does not ask, so give each server its own port.
- The icon remembers the server it started, even if you close the icon and open it again.
- **Start never opens a second copy.** If something already uses the port, Start says which program, and Stop or Restart closes it.
- **Restart** is Stop, then Start.
- **Close trayserve** closes the icon and leaves the servers running.

## Why did it close?

Each icon writes one line for what happens to it in `trayserve.log`, in the shared folder: `%LOCALAPPDATA%\trayserve` on Windows, `~/Library/Application Support/trayserve` on macOS, `~/.local/share/trayserve` on Linux. All icons share the file, and each line has the date and time, the icon's process id and its `id`:

```text
2026-12-26 10:14:02 pid 5120 [127.0.0.1-3000] icon opened for shop, trayserve 0.1.3: from the command line or another program (parent node.exe, pid 884)
2026-12-26 10:14:09 pid 5120 [127.0.0.1-3000] Stop: ended the server this icon started (pid 9012): from the menu
```

It records: the icon opening (and the program that opened it), a second copy that left, a click that opens the server, Start, Stop and Restart with who asked (the menu, `autostart`, or a message from another program), a server that ended without this icon stopping it (with its exit code), the icon closing, Windows signing out or shutting down, and Explorer restarting.

What it cannot tell:

- **Which program** sent a message or ended a process: Windows does not say. Another program can also send the same messages as your click or your menu choice.
- **Who ended a server** that the icon did not stop: it may have ended by itself. The exit code is a hint.
- **Why an icon was killed.** It cannot write then, so the next opening says it ended without notice, with its last sign of life. The icon marks that every 5 minutes. A crash also leaves a `crashed at` line. On macOS and Linux, signing out looks like this too.

The file never holds commands, arguments or addresses. Past 64 KB it becomes `trayserve.old.log`, which replaces the one before.

## Good to know

- **Windows**, 64-bit, tested on Windows 11. **macOS** (Apple Silicon and Intel) and **Linux** (x64) are **experimental**: GitHub builds them and runs their tests, but nobody has tried the icon on a real Mac or Linux desktop yet. Reports are welcome.
- **macOS:** the icon is in the menu bar, without a Dock icon. A click opens the server; a right click or Control-click opens the menu. Notifications come from `osascript`, so macOS shows them as Script Editor's.
- **Linux:** the icon uses StatusNotifierItem, which KDE and most panels show. **GNOME needs the [AppIndicator extension](https://extensions.gnome.org/extension/615/appindicator-support/)**, shows no tooltip, and opens the menu with a left click. Messages need `notify-send`.
- **No SVG icons.** trayserve reads `.ico` and `.png` only.
- **Windows 11 hides new icons** behind the `^` arrow. Drag the icon next to the clock. Windows may hide it again after you update trayserve.
- **The program is not signed.** On macOS it is signed ad hoc only. If you download the `.exe` with a browser, Windows SmartScreen may warn you. An antivirus may flag it by mistake.
- All your projects share one copy of the program per version, so the copy never blocks an `npm install`. It lives in `%LOCALAPPDATA%\trayserve\<version>` on Windows, `~/Library/Application Support/trayserve/<version>` on macOS and `~/.local/share/trayserve/<version>` on Linux.
- The menu, the tooltip and the messages are in English.

**Update:** update the package, close the icon and run `npx trayserve` again. If the icon shows when you sign in, it moves that entry to the new version by itself.

**Remove:**

If this project is listed in `projects.txt`, remove its line before deleting the configuration. Run `trayserve --projects` to check the remaining entries.

1. Turn off showing the icon at sign-in, before you delete the project: uncheck its entry in the menu, or run `npx trayserve --autostart off`.
2. Stop the server, and close the icon.
3. Take `trayserve &&` out of your `package.json` scripts.
4. Uninstall the package and delete `tray/`.
5. Delete the shared folder (see above) only if no other project uses trayserve: all of them share it.

## Build from source

You need [rustup](https://rustup.rs) (it installs the right Rust version by itself), the Visual Studio C++ build tools and Node.js 18 or later.

```powershell
cargo test
powershell -ExecutionPolicy Bypass -File scripts\build.ps1    # dist\trayserve.exe and the npm package
powershell -ExecutionPolicy Bypass -File scripts\smoke.ps1    # tries the real program; an icon appears for a few seconds
```

Windows cannot build the macOS and Linux programs. The [build workflow](https://github.com/gvastethecreator/trayserve/blob/main/.github/workflows/build.yml) builds and tests them on every push to `main`, and `build.ps1` downloads those of the current commit into the npm package. On a Mac or a Linux machine, run `cargo build --release`.

The Windows build is reproducible: with the same Rust and Visual C++ versions, the SHA256 matches the one in [`template/get.ps1`](https://github.com/gvastethecreator/trayserve/blob/main/template/get.ps1).

## License

[MIT](https://github.com/gvastethecreator/trayserve/blob/main/LICENSE), except the landing page components in `site/src/bits/`, which are MIT + Commons Clause. See also the [third-party notices](https://github.com/gvastethecreator/trayserve/blob/main/THIRD-PARTY-NOTICES.md).
