# Changelog

## 0.1.1

- The menu can close a process this icon did not start that is using the port, such as a server you opened in a terminal. It names the process and asks first. Stop still closes only the server this icon started.
- "Show when Windows starts" in the menu turns the start-with-Windows entry on and off. Off by default.
- After an update, the icon points its start-with-Windows entry at the new version by itself.
- Start, Restart and Stop are grayed out when they would do nothing.
- The menu, the tooltip and the messages are in English only. The Spanish texts are gone.

## 0.1.0

First release.

- Tray icon with a status dot, a tooltip of up to three lines, and a click that opens the server.
- The project icon can be an `.ico` or a `.png`, sharp at every display scale.
- Edits to `tray.toml` apply without closing the icon, and errors name the line and the fix.
- Start, Restart and Stop from the menu when `start` is set. Stop only closes the server this icon started, and the icon remembers it after you close and open it again.
- Start with Windows, per project.
- Menu, tooltip and messages in English, or in Spanish when Windows is in Spanish.
- npm package with the program inside (`trayserve init` finds the icon and the dev command), and `template/get.ps1` for projects without npm.
