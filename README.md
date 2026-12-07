# QuotaRing

[English](README.md) · [Français](README.fr.md)

**See how much of your AI quota you have left, right from your system tray** (Windows, macOS, Linux).
A ring icon shows your worst percentage, one card per account, several accounts per AI.

> Independent project, not affiliated with Anthropic, Google, OpenAI or any other provider.
> Everything stays on your computer: no server, no account, no telemetry.

## What is supported

| AI | What you see | How |
|---|---|---|
| **Claude Code** (subscription) | Tokens over 5 h / today / 7 days | Local session logs of each account (reliable) |
| | 5 h and 7 day limits in % | *Experimental, off by default*: undocumented Anthropic endpoint |
| **Gemini (Antigravity CLI)** and any tool able to write a file | Limits in %, reset time | JSON quota file (see [docs/quota-file.md](docs/quota-file.md)) |
| Anthropic API, OpenAI, OpenRouter… | — | Planned |

### Using only Claude Desktop?

Token counts work out of the box (Claude Desktop writes the same local logs). The 5 h / 7 day **limits in %** need the
Claude Code command line tool (`claude`), logged in once: QuotaRing asks it to renew the login when it expires,
it never touches your token itself. Without it you still get the token counts, just no percentages.

## Add an account

Click **+ Add an account**:

- **Claude Code**: the app finds existing login folders. For a new account it creates a folder and opens
  a terminal where you type `/login` (the app never sees your password).
- **Quota file**: point to a JSON file that another tool keeps up to date.

Double-click an account name to rename it, change its colour or remove it.

## Develop

Requirements: [Rust](https://rustup.rs), Node.js and the [Tauri prerequisites](https://tauri.app/start/prerequisites/).

```sh
npm install
npm run dev      # run the app
npm run build    # build the installer
```

Each AI is a module in `src-tauri/src/providers/`: adding an AI = one file plus one line in `providers/mod.rs`.

## Known limits

- Linux: on GNOME the tray icon needs the "AppIndicator" extension.
- macOS: Claude Code stores its login in the Keychain, so live limits are not read yet (tokens only).
- Installers are not signed: Windows (SmartScreen) and macOS (Gatekeeper) warn on first launch.

## License

[MIT](LICENSE)
