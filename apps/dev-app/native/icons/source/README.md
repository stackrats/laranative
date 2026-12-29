# LaraNative Dev's icon

LaraNative's mark, from `docs/images/laranative-mark.svg`: a white L with a camera's lens, on an
orange tile. The SVGs are the sources; the PNGs are them rendered at 1024 px (headless Chrome,
transparent background):

```sh
google-chrome --headless=new --hide-scrollbars --default-background-color=00000000 \
    --window-size=1024,1024 --screenshot=icon.png icon.svg
```

`cargo tauri icon icons/source/icons.json`, from `apps/dev-app/native`, makes every platform's icons
from them: Android's adaptive icon from the background, foreground and monochrome layers (its mask
takes the outer third, so the foreground's glyph is smaller), iOS's and the desktop's from
`icon.png`.

`cargo tauri icon` writes iOS's as RGBA. App Store Connect turns down an icon with an alpha channel, so
they're saved again as RGB, with the same pixels.

**New apps' stand-in icon**, in `crates/laranative-engine/templates/native/icons`, is the same mark on a
near-black tile (`#1b1b18`), so an app that hasn't its own icon yet isn't taken for LaraNative Dev.
