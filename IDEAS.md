# Ideas

Plans not yet started, with what we learned about them.

## Sprite animation

Crawl's tiles are static: a monster is one frame, sometimes with a few variants, so animating
means inventing motion, and the hard part is keeping the frames identical except for the motion
(frames drawn one by one drift and flicker).

1. Procedural motion for every sprite, in the renderer: an idle bob, breathing (a slight squash
   and stretch), a sway, a lunge on attack, a hit flash, wings fluttering by bending the quad.
   Free and perfectly consistent; most pixel art roguelikes get their life from this. Start here.
2. Sprite sheets for a chosen set (the player doll, common monsters, flames, clouds and other
   effects), drawn by a LoRA the way the 2x sprites were made: an image model keeps a character
   consistent far better within one picture than across pictures, so it draws a whole 2x2 or 4x1
   idle or walk cycle in one 512 px image (128 px cells, room for 64 px frames). Pay an image model
   (Gemini) for a few dozen good sheets from our sprites, add CC0 animated pixel art sheets, and
   train a FLUX.2 klein 4B LoRA (static sprite in, sheet out) on the RTX 3070 for the rest.

Not worth it for characters: drawing each frame from the previous one (drift adds up), and
image-to-video models (smooth, but not pixel art: they need downscaling, the sprite's palette
and cleanup, and they flicker; maybe for spell effects and fire). Cutting sprites into parts with
a skeleton is the most control and the most work for every sprite.
