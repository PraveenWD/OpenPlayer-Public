# Movie Details Share layout reference

Measure the Movie Details **Share** popover in CSS pixels with the default display size, after the opening animation settles. Its position follows the Share icon in the details rail; do not fix it to an absolute screen Y coordinate.

| Viewport | Popover | Poster | Actions |
| --- | --- | --- | --- |
| 1585 × 992 | 430 × 367 px (27.1% × 37.0% of the screen) | 380 × 183 px | Equal, 52 px high, 12 px gap |
| 1280 × 720 | About 347 × 267 px (27.1% × 37.1% of the screen) | About 307 × 148 px | Equal, 44 px high, 10 px gap |

Allow about 2 px for CSS rounding. At 960 × 540 and 854 × 480, keep the popover and controls on screen rather than forcing its reference footprint. The close button and both actions must retain at least a 44 px target. Keep the poster near 2.08:1, with no visible runtime overlay in this opener.

Check at least two different movies via **Movie Details → Share**. The poster and title must follow the selected movie; the two actions must remain equal and usable and must still open **Local Server** and **Watch Party**, respectively. Check that the close control and focus return work and that opening the popover alone does not start a share. The Watch Party dialog opened from a movie Share popover uses exactly the same outer frame; only its options area scrolls, and Host or Cancel stays pinned. Home Share, general Watch Party, and Local Share keep their separate layouts.
