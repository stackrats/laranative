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
