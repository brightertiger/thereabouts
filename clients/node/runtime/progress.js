// Install progress on standard error: one redrawn line per transfer on a terminal, one
// line per phase elsewhere. The wording and the retry policy come from Rust.
import { wasm } from "./wasm.js";
const core = await wasm(),
  { redraw_ms: REDRAW_MS } = JSON.parse(core.transport());
export function describe(event, fields) {
  return core.lifecycleText(JSON.stringify({ event, ...fields }));
}
export class Progress {
  #io;
  #quiet;
  #live = null;
  // Without a host (library calls) nothing is reported.
  constructor(io = null, quiet = false) {
    this.#io = io;
    this.#quiet = quiet || !io;
  }
  #write(text) {
    try {
      this.#io?.stderr(text);
    } catch {
      // A closed standard error never fails an install.
    }
  }
  say(event, fields) {
    if (!this.#quiet) this.warn(event, fields);
  }
  // A line that --quiet keeps.
  warn(event, fields) {
    this.end();
    this.#write(describe(event, fields) + "\n");
  }
  async pause(milliseconds) {
    if (this.#io?.pause) return this.#io.pause(milliseconds);
    return new Promise((resolve) => setTimeout(resolve, milliseconds));
  }
  begin(name, offset, total) {
    if (this.#quiet) return;
    if (!this.#io.stderrTTY) {
      this.say("download", { name, total, offset });
      return;
    }
    this.#live = {
      name,
      offset,
      total,
      started: Date.now(),
      drawn: 0,
      width: 0,
    };
    this.advance(offset);
  }
  advance(done) {
    const live = this.#live,
      now = Date.now();
    if (!live || (done < live.total && now - live.drawn < REDRAW_MS)) return;
    const text = describe("transfer", {
      name: live.name,
      done,
      total: live.total,
      per_second: Math.floor(
        ((done - live.offset) * 1000) / Math.max(1, now - live.started),
      ),
    }).slice(0, (this.#io.columns || 80) - 1);
    // Spaces cover a longer previous line; no control sequence beyond a return.
    this.#write("\r" + text.padEnd(live.width));
    live.width = text.length;
    live.drawn = now;
  }
  end() {
    if (!this.#live) return;
    this.#live = null;
    this.#write("\n");
  }
}
