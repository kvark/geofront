# Geofront — design north star

**Evangelion-inspired mecha tactical city defence** — Tokyo-3 dusk street
battles, underground Geofront base, pilot sync / loyalty / stress. Original
game; not a licensed remake or episode retelling.

Canonical pitch notes: [`eva.md`](https://github.com/kvark/ideas/blob/master/game/eva.md).

## Pillars

- **One detailed city** — surface block you fund and may destroy; underground
  Geofront facilities (hangar, research, shield) under it.
- **Few-unit close-up mech combat** — *Into the Breach* / MechCommander energy:
  limb/zonal damage, facing, telegraph → strike, readable hero mechs on an 8×8
  street grid.
- **Pilots as systems** — sync with the machine, interpersonal loyalty, stress /
  disobedience risk. Characters are the drama; mechs are the tools.
- **XCOM-like base loop** — real time outside, paused in base; protection level
  funds the program.
- **Native + web parity** — lavapipe / Vulkan and WASM WebGL2 share the same
  combat and lighting story (Blade raster; shadows on).

## Look (locked)

**Tokyo-3 twilight street battle**, not noon sandbox or generic sci-fi grey.

| Cue | Intent |
| --- | --- |
| Sky | Hot sodium horizon band → purple haze shelf → deep indigo zenith |
| City | Dense / tall skyscraper canyon framing the 8×8; lit windows at night |
| Street | Dark asphalt so lights + sky pop; warm sodium pools + cool neon accents |
| Mechs | Heroic readability: team tints, cool rim / fresnel, impact flash — not grain silhouettes |
| Angels | Distinct magenta/crimson strike language + debug-line presence; AT Field cyan cage / shatter remnant + charge pips (Mass + player) |
| Camera | Low ¾ anime combat framing; surface overview as canyon establishing shot |
| Atmosphere | Soft depth haze toward dusk; contact shadows without blacking skinned mechs |
| HUD | NERV-style tactical panel (orange / amber hierarchy). Camera and debug help sit behind **H** or **F1**. |

Reference fantasy: Evangelion / Tokyo-3 city battle stills. Art budget is Kenney
road/space kits (CC0) plus procedural skyline, mechs and Angels — aim for *anime-adjacent screenshots*, not
film stills.

### Shader overlay

Stock Blade WGSL comes from `blade_render::shader_dir()` (no full-tree vendor).
The only game override is `assets/shaders/raster.wgsl` (Tokyo-3 twilight sky,
cool rim, painted panel seams, regular office-window bands, deterministic
local-light sum, dusk grade). Native materializes stock + overlay under
`asset-cache/shaders/`; WASM embeds the same merge via `build.rs` +
`include_dir!`. Details: [assets/README.md](../assets/README.md).

## Mechanics (locked direction)

| Layer | Direction |
| --- | --- |
| Combat | Turn-based on grid: move points then one action; facing; limb targeting; sequential enemy phase |
| Aliens | Splinter kite + Mass pressure; Mass AT Field absorbs first hits (no end-turn recharge); player mechs get one AT Field that recharges on End Turn; Angel FX until real art; high-sync core telegraph + core-strike bonus |
| City | Destructible / living city ahead; collateral already affects protection % |
| Base | Underground hangar is a stage today; facility sandbox is the roadmap |
| Pilots | Sync / loyalty / stress on HUD with procedural portrait plaques; AT Field shatter spikes stress / dips sync; high sync buffs damage, reads Angel cores, and core-strikes for bonus damage; stress / refuse / steady / sparse core-sight dialog beats + disobedience |

## Non-goals

- Remaking Evangelion episodes, units, or UI frame-for-frame.
- Disabling directional shadows to “fix” lavapipe (keep Blade skinned-receiver path).
- Massive proprietary art packs; prefer small CC0 kits + procedural / tint / light tricks.
- Wasm-only presentation paths that diverge from native lavapipe playtests.

## Presentation checklist (playtest)

When judging a build under lavapipe:

1. Does the mid-battle shot read as **dusk canyon** (warm key, cool fill, sky glow)?
2. Do **sodium / neon** pools and lit office bands sell night city without grain?
3. Are player mechs **readable heroes** with team color, not grey or grain silhouettes?
4. Do Angels read vs mechs (silhouette/FX, AT Field cyan cage / shatter remnant + charge pips on Mass + players, glanceable sync % / bar, high-sync core flash / crack) without new meshes?
5. Does `GEOFRONT_AUTOPLAY=1` still reach **VICTORY**?
6. Does the side panel read as a **NERV tactical HUD**, with help behind H / F1?
