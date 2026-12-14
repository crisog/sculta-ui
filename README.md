# Sculta Watch

Minimalist native macOS visualizer built with [Rune](https://github.com/anomalyco/rune) for monitoring parallel headless AI agents modeling 3D geometry in [Sculta](https://github.com/wrong-nebula/sculta).

## Features

- **Dynamic multi-agent Metal wall:** Opens empty and automatically scales from 1×1 to 5×2+ as agents come online, rendering each agent's live B-Rep scene in hardware-accelerated Metal 4× MSAA.
- **Direct tile controls & click to expand:** Hover any tile to scroll/pinch zoom, left-drag to orbit, or right-drag/`Shift`-drag to pan right inside the wall; clean-click any tile to expand it full-screen (`Esc` returns to the wall, `←`/`→` cycles agents, `F` re-frames).
- **Global visualization toggles:** Switch all live viewports simultaneously between **Shaded**, **CAD** (sharp feature edges), **Wire**, and **X-Ray** (`1`–`4`), plus **Grid** (`G`), **Orbit** (`R`), and **Replay** (for recorded `.jsonl` sessions).
- **Zero-config discovery:** Automatically creates and watches `~/.sculta/sessions` for `sculta-mcp --log` `.jsonl` journals and `.sculta` scripts.

## Usage

```bash
# Default: watches ~/.sculta/sessions
cargo run --release

# Custom sessions directory or specific files
cargo run --release -- --watch-dir /path/to/sessions
cargo run --release -- --mcp-log /tmp/agent-1.jsonl --mcp-log /tmp/agent-2.jsonl
```

Connect any headless agent running `sculta-mcp` by pointing `--log` (or `SCULTA_MCP_LOG`) into the watched directory:

```bash
sculta-mcp --log ~/.sculta/sessions/hinge-agent.jsonl
```

## License Note

`sculta-core` and `sculta-lang` are licensed under `GPL-3.0-or-later` and linked in-process for deterministic sub-millisecond replay; `rune` is `MIT`.
