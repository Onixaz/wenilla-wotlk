# Syncing upstream benilla

Upstream is [samwhosung/benilla](https://github.com/samwhosung/benilla). Since September 2026 it
takes issues and pull requests (`docs/CONTRIBUTING.md`, `docs/METHOD.md`) and moves `main` only by
squash-merged pull requests; it still never builds the wasm target, so a wasm-only fix is still
ours to carry. A small, wasm-neutral fix is now worth offering upstream instead of carrying. This fork tracks it: `main` is upstream's head plus
our carries, and the intent is to stay current while our own work keeps living alongside.

## The model

- `main` is the only long-lived branch. Upstream is merged **into** it as an ordinary merge
  commit; our carries (the browser port, the bridge, the realm service, the wasm-only fixes) are
  ordinary commits on it. Nothing is rebased onto upstream, and nothing waits on a side branch
  "until upstream fixes it": a fix we need ships from `main`, and if upstream later ships its
  own, the carry is dropped in the sync that brings it.
- A carry is anything that makes `git diff upstream/main main -- crates` non-empty outside our
  own crates. Keep every carry `#[cfg]`-gated or in a new file. The conflict cost of a sync is
  proportional to how many upstream lines our carries touch, so touch few.
- Upstream cannot fix a wasm-only problem for us, because it does not build wasm. Such fixes are
  permanent carries: the zone soundscape loading off the frame, the AudioContext resume on the
  pages, the mixer's per-target backend. Drop one only when upstream ships an equivalent — as the
  2026-09-07 sync did to half of one: decision 1920 gave upstream's owned device layer a cpal
  half, so Linux and Windows now run it and the backend split narrowed from macOS-vs-rest to
  native-vs-wasm32. Narrowing a carry onto upstream's new code is the goal; keeping the old shape
  because it still compiles is how a carry rots.

## Procedure

```bash
git fetch upstream                          # remote "upstream" = https://github.com/samwhosung/benilla
git log --oneline main..upstream/main       # what is new; empty means there is nothing to sync
git switch -c sync-upstream main
git merge upstream/main                     # a real merge; conflicts are expected in the carry files
```

Resolve each conflict by keeping our structure and taking upstream's logic inside it: the
`dispatch()` extraction in `net/io.rs` carries upstream's exact match arms; the mixer keeps the
per-target split and takes upstream's macOS arm as is. Then verify:

```bash
cargo check --workspace --all-targets
scripts/wasm-lint.sh          # clippy on wasm32: refuses std's clocks, sleep and spawn
scripts/web-build.sh          # then boot it in a WebGPU browser: login, world entry, sound, cross a zone line
```

**The browser boot is not optional, and it is not a formality.** `std::time::Instant::now`,
`SystemTime::now`, `std::thread::sleep` and `spawn` COMPILE on wasm32 and panic when called, so a
sync that adds them passes `cargo check --target wasm32` *and* the whole test suite and still dies
at boot with `RuntimeError: unreachable` and a blank canvas. Upstream does not build wasm, so every
sync tends to bring a fresh crop: the 2026-09-07 one brought seven, the 2026-11-11 one three (the
UI's `GetTime` clock among them, which would have aborted the first frame).

`scripts/wasm-lint.sh` catches those: clippy on wasm32 with `scripts/wasm-lint/clippy.toml`, where
Bevy's and `web-time`'s `Instant` are their own types, so only what the page runs is refused,
however it is spelled or wherever upstream moved it. It is the `wasm-clocks` gate of
`scripts/gates.sh`, and `check.yml` runs it on every pull request. Resolve a hit with
`bevy::platform::time::Instant` (`web_time::Instant` in a crate without Bevy) and
`web_time::SystemTime`; a `sleep` or `spawn` on the page path takes a `cfg(target_arch = "wasm32")`
twin. `Duration` is fine: it is arithmetic, not a clock. The lint does not replace the browser
boot, which catches every other way the page can break.

Open the pull request against `Arnesen/wenilla` (`gh pr create -R Arnesen/wenilla …`) with three
sections: *what comes in*, *conflicts and how each was resolved*, *verification*. PR #12 is the
model, PR #21 the one that added the sweep above. `check.yml` runs the wasm check and the realm
tests on it — neither of which can see a wasm time panic, which is the whole point.

**Merge it with a merge commit, not squash.** A squash turns the merge back into a single-parent
content copy, and git forgets that upstream was merged (see below). The pin bot then moves prod's
pin to the merge; wenilla-realm/docs/RELEASE.md takes it from there.

## Where the conflicts will be

The list is generated, not remembered:

```bash
git diff --name-only $(git merge-base main upstream/main) main -- crates | grep -v '^crates/wenilla'
```

A hunk that is only a clock swap takes upstream's side; `scripts/wasm-lint.sh` then names each
file that still needs the swap, one crate at a time.

The bridge presses a binding command from its own `webbridge/synth.rs`, over the `World` lent into
the call (`ui_script::safe_world`), so `bindings.rs` carries nothing of ours. A system of ours runs
in a slot of upstream's `game_loop.rs`, by set only: an order across slots, or a slot configured
outside that file, fails its tests. `web_writer_pump` runs outside the loop, ahead of it (`PreUpdate`)
and behind it (`Last`), because a UI load in flight holds the loop's network poll and the page has no
write thread to go on without it; the second run sends a command in the frame that issued it.

The recurring ones and the rule for each:

| file | our carry | resolution |
|---|---|---|
| `benilla-app/src/net/io.rs` | `dispatch()` extracted; native/wasm split around the spawn | keep the split, take upstream's arms |
| `benilla-app/src/net.rs` | `bevy::platform::time::Instant` (std's panics on wasm) | keep ours |
| `benilla-protocol/…/world/session.rs` | `recv_async().await` | keep ours, take upstream's new fields |
| `benilla-app/src/sound/mixer.rs`, `sound/mod.rs` | kira backend per target: upstream's `OutputBackend` natively, our `sound/web_backend.rs` (Web Audio over cpal 0.17) on wasm32 | keep the split; kira's own cpal backend is on cpal 0.18, which cannot share the lockfile (`alsa-sys`) |
| `benilla-app/src/sound/zone.rs`, `sound/web_load.rs` | soundscape loading off the frame on wasm: the music load, and the ambience bed's `OpeningBed` holding a `web_load::Pending` where native holds an IO-pool task | keep ours |
| `benilla-app/src/cvars/mod.rs`, `cvars/browser.rs` | the page's URL overrides (wasm-only), `local_state` reads | follow upstream's `REGISTERED` shape |
| `benilla-app/src/lib.rs`, `benilla-app/Cargo.toml` | plugin registration, wasm-only deps | keep ours plus upstream's additions |
| `benilla-app/src/ui_script/lifecycle.rs` | an 8 ms `EntryLoadSlice` on wasm32, `signal_ready_once` after the first glue screen, the texture-span seam | take upstream's load (it slices the entry itself since #2057), re-add the three |
| `benilla-app/src/ui_movie/player.rs`, `ui_script/lifecycle.rs` (`boot_screen`) | no movies in the browser: no movie host is seated on wasm32 and the page boots to `"login"` | take upstream's, re-add the two early returns and the `cfg` around the decode thread |
| `benilla-app/src/ui_script/glue_mgr.rs` | `join_only_realm`: the page joins a server's only realm without the realm wizard or list | take upstream's, re-add the call in the realm list news |
| `benilla-ui/src/script/{addon,saved,model}.rs` | `set_saved_file_reader`: an on-demand addon's saved variables read through `local_state::read` | take upstream's, re-add the reader |
| `benilla-world/src/boot.rs`, `log_ring.rs` | `events_only`: no tracing spans on the page, whose log layer writes a timeline entry for each and never clears them | take upstream's, re-add the wasm32 `custom_layer` |
| `benilla-world/src/idle_views.rs` (`lib.rs`, `world_plugins.rs`) | a camera gone inactive loses its bind groups; for every target, worth offering upstream | drop when upstream or Bevy does it |
| `benilla-world/src/mat_anim_table.rs`, `interact/pick.rs` | the table's used rows alone are uploaded; `world_aabb` from the axes, not eight corners; for every target, worth offering upstream | take upstream's, re-apply if absent |
| `benilla-app/src/entities/spell_fx/mod.rs` | `mod web_ahead`: the known spells' effect models loaded ahead, registered in `lib.rs`'s page block | take upstream's, re-add the line |
| `benilla-app/src/cursor.rs` | four small hooks into our `cursor_web.rs`: preload, `mode_key`, `icon`, and `other::drive` in the cursor drain | take upstream's, re-add the hooks |
| `benilla-app/src/ui_chat/{frames,feed}.rs` | `ChatWindows::{observe, routed, copy_to_observer}`, called after a line's raise | take upstream's, re-add the calls |
| `benilla-app/src/loading_screen.rs`, `pipe_warm/mod.rs` | the bar's share for files arriving; a smaller reveal slice on wasm32 | keep ours beside upstream's |
| `benilla-app/src/local_state.rs`, `ui_saved.rs`, `ui_script/addons.rs`, `login/mod.rs` | state files through `local_state::read*`/`write_atomic*` (localStorage on the page) | keep ours; a new `std::fs` read of a state file takes the `local_state` twin |
| `benilla-protocol/src/{auth,lib}.rs`, `world/{mod,reader,session,writer/mod}.rs`, `tests/auth.rs` | the awaited readers over `transport::Conn` | keep ours; upstream's edits there have been comment-only so far |
| `AGENTS.md`, `README.md`, `.gitignore` | the fork's map and front page | keep ours; upstream's own map is `docs/METHOD.md` and `docs/MAP.md` |

## Why a real merge matters

Git resolves a merge against the last common ancestor. PR #7 was a real merge: `c3d8c1a0` has
upstream `6356bc8` as a parent. PR #12's sync commit `a9180db7` was a single-parent content copy,
so git's merge base stayed at `6356bc8`, and the next `git merge upstream/main` would have
replayed those 23 commits and re-raised every conflict #12 resolved by hand. PR #18 repaired it
with an empty merge, `git merge -s ours upstream/main`: the tree unchanged, upstream's `a8c9bc37`
recorded as a parent. That is also the tool if it ever happens again.

## When upstream rewrites its history

Upstream publishes squashed snapshots, and may one day force-push a new root. Then
`git merge upstream/main` reports unrelated histories. Do not pass `--allow-unrelated-histories`;
with an empty base every file conflicts. Graft the new history onto the commit we last merged,
merge, then drop the graft. The merge commit still records upstream's real sha as its parent.

```bash
old=$(git rev-parse <the upstream sha the last sync merged>)   # second parent of the last sync merge
root=$(git rev-list --max-parents=0 upstream/main | head -1)   # the new snapshot's root commit
git replace --graft "$root" "$old"      # locally: the new root now descends from what we merged
git merge upstream/main                 # a normal three-way merge against $old
git replace -d "$root"                  # the graft was only for the merge computation
```

## Is upstream's fix already in?

`git merge-base --is-ancestor` answers only for real merges. For a file, compare the trees:
`git diff upstream/main main -- path/to/file`. Empty means identical; a diff consisting only of
our `#[cfg]` blocks means current, plus our carry.
