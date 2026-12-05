# App icon

Musa's icon is liquid metal from [Paper Shaders](https://shaders.paper.design/liquid-metal), set in an
Icon Composer document so macOS 26 draws it with Liquid Glass in the default, dark, clear and tinted
appearances.

- `playground/` is the tuning page, published at https://claude.ai/artifact/KwFeySWXiZU9GjpPf8Ai6w.
  It saves tweaks per variation and the sign-off in the artifact's database (`drafts/<id>`,
  `signoff/current`).
- `playground/iconkit.js` holds the glyphs, presets, renderer and the `icon.json` writer. The page and
  the build both use it, so the icon that ships is the one that was signed off.
- `signoff.json` is the chosen config. Copy it from `signoff/current` when the sign-off changes.
- `build.mjs` renders `signoff.json` in headless Chrome into `Musa.icon/` (`icon.json` plus the metal
  layer at 1024 px) and flat `Musa-light.png` and `Musa-dark.png` for sharing.
- `scripts/bundle` compiles `Musa.icon` with `actool` into `Assets.car` and `Musa.icns`.

```sh
node design/icon/build.mjs design/icon/signoff.json   # needs Chrome and cdn.jsdelivr.net
scripts/install
```

The metal is a still frame: `metal.frame` picks the moment of the flow. The shader library is pinned to
`@paper-design/shaders@0.0.82` in `iconkit.js`.
