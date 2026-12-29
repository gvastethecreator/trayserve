# Changelog

## Unreleased

- `trayserve --projects` lists every readable project even if another is missing or invalid. It reports the affected paths and duplicate ports on stderr and still exits 1. Opening the tray icon warns about unreadable entries. Port changes still require a complete list.

## 0.1.5

- Change an idle server's port from the menu. Trayserve updates the address, health check and matching start argument together. The menu shows the name and PID of each listener on the health port.
- List local configuration files in `projects.txt` to reserve ports even when a server is stopped. Run `trayserve --projects` to see the list and current assignments.
- Port values must be digits from 1 to 65535. The menu and `--check` warn about a mismatched `--port`. A separate health port remains valid.
- `init` passes the port and strict port option to `vite dev` and `vite serve` just as it does to `vite`. The Linux port dialog uses Zenity.

## 0.1.4

- The same program as 0.1.3, published again. Nothing changes in how it works.

## 0.1.3

- New: `trayserve.log` writes down when each icon opens and closes, every Start, Stop and Restart and who asked for it, and a server that ends without the icon stopping it, with its exit code. An icon that was killed says so the next time it opens. See "Why did it close?" in the README.

## 0.1.2

- Start, Restart and Stop always act on the server you picked. Before, if you moved, added or removed a `[name]` section in `tray.toml` and used the menu before the next check, they could act on another one.
- Windows: Stop and Restart wait until the server's process is really gone, not only on its way out.
- Linux: the menu is up to date each time it opens, so a server you just started in a terminal can be stopped at once.

## 0.1.1

The first full release. npm also has 0.1.0, an early build for Windows only.

- A tray icon for each project's local servers. Windows is stable. macOS (menu bar) and Linux (StatusNotifierItem; GNOME needs the AppIndicator extension) are experimental: built and tested on GitHub, not yet tried on a real desktop.
- The dot shows the server's state: green when it answers 2xx, orange or red when its JSON `status` says so, red when it stops answering or Start fails, gray while it starts, after Stop or for an unknown `status`. The tooltip says why, with the server's `text` and `lines` or the HTTP code it answered.
- One icon can watch several servers. A `[name]` section in `tray.toml` adds a server with its own `url`, `health`, `start`, `cwd` and `autostart`, up to 6. The dot shows the worst state and the tooltip has a line per server.
- A click opens the server. The menu has Start, Restart and Stop. With several servers it also has Start all, Restart all, Stop all and a submenu per server.
- Stop closes the server, whoever started it: the one the icon started, then whatever else listens on its port, each with the processes it created. Start never opens a second copy. The icon remembers the server it started after you close and reopen it.
- Notifications when a server starts, stops, restarts, stops answering, answers again or changes its `status`. `notify = false` turns them off; errors always show.
- "Show when Windows starts" (macOS: "Open at login", Linux: "Show at login") in the menu, or `trayserve --autostart on|off`. Off by default. After an update, the entry follows the new version.
- `trayserve init <url> [icon]` writes `tray/tray.toml` with the project's own `.ico` or square `.png`, or a neutral icon, and a `start` command from the `dev` or `start` script.
- `trayserve --check [tray.toml]` checks the config, the icon and the `start` program without showing anything. Exit code 0 means fine, 1 means it is not (with the reason), 2 means its icon is already running.
- Edits to `tray.toml` and the icon apply at the next check. The icon checks every 2 seconds while a server starts, and during the first minute until a server first answers.
- Icons are `.ico` or `.png` (no SVG), up to 8 MB and 2048 px a side.
- One program per version, shared by all projects, so it never blocks `npm install`. The npm package carries Windows x64, macOS (Apple Silicon and Intel) and Linux x64. Projects without npm on Windows use `template/get.ps1`, which checks the SHA256 of a reproducible build.
- A guide for coding agents at `llms.txt`.
